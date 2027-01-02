//! Pure local hook execution. Only the host may issue a grant.
//! No WASI, host handles, shared memory or network imports are available.
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;
use wasmi::{Config, Engine, Linker, Module, Store, StoreLimits, StoreLimitsBuilder};

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Approval {
    schema: String,
    tenant: String,
    plugin_id: String,
    wasm_sha256: String,
    capabilities: [String; 1],
    not_before: i64,
    expires_at: i64,
}

/// Constructed only from an operator-approved manifest. The verification key
/// comes from host configuration, never from the plugin or its manifest.
pub struct HookGrant {
    tenant: String,
    plugin: String,
    approved_sha256: String,
    capability: String,
    expires: Instant,
    expires_at: i64,
    revoked: AtomicBool,
}

impl HookGrant {
    pub fn from_signed_manifest(
        public_key: &[u8],
        manifest: &[u8],
        signature: &[u8],
    ) -> Result<Self, &'static str> {
        if manifest.is_empty() || manifest.len() > 8192 {
            return Err("invalid approval length");
        }
        ring::signature::UnparsedPublicKey::new(&ring::signature::ED25519, public_key)
            .verify(manifest, signature)
            .map_err(|_| "untrusted approval")?;
        let grant: Approval = serde_json::from_slice(manifest).map_err(|_| "invalid approval")?;
        let [capability] = grant.capabilities;
        let now = chrono::Utc::now().timestamp();
        let valid_name = |name: &str| {
            !name.is_empty()
                && name.len() <= 128
                && name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
        };
        if grant.schema != "meet.scalar-hook.v1"
            || !valid_name(&grant.tenant)
            || !valid_name(&grant.plugin_id)
            || grant.wasm_sha256.len() != 64
            || !grant.wasm_sha256.bytes().all(|b| b.is_ascii_hexdigit())
            || !matches!(capability.as_str(), "summary:read" | "transcript:read")
            || grant.not_before > now
            || grant.expires_at <= now
            || grant.expires_at.saturating_sub(grant.not_before) > 86400
        {
            return Err("invalid grant scope or lifetime");
        }
        let expires =
            Instant::now() + std::time::Duration::from_secs((grant.expires_at - now) as u64);
        Ok(Self {
            tenant: grant.tenant,
            plugin: grant.plugin_id,
            approved_sha256: grant.wasm_sha256,
            capability,
            expires,
            expires_at: grant.expires_at,
            revoked: AtomicBool::new(false),
        })
    }
    pub fn revoke(&self) {
        self.revoked.store(true, Ordering::Release);
    }

    fn active(&self) -> Result<(), &'static str> {
        if self.revoked.load(Ordering::Acquire)
            || Instant::now() >= self.expires
            || chrono::Utc::now().timestamp() >= self.expires_at
        {
            return Err("inactive grant");
        }
        Ok(())
    }

    /// Run on the host's blocking pool. Only a scalar argument and result cross the boundary.
    pub fn execute_for(
        &self,
        tenant: &str,
        plugin: &str,
        capability: &str,
        bytes: &[u8],
        argument: i32,
    ) -> Result<i32, &'static str> {
        if self.capability != capability {
            return Err("wrong grant capability");
        }
        self.execute(tenant, plugin, bytes, argument)
    }

    fn execute(
        &self,
        tenant: &str,
        plugin: &str,
        bytes: &[u8],
        argument: i32,
    ) -> Result<i32, &'static str> {
        self.active()?;
        if tenant.trim().is_empty()
            || plugin.trim().is_empty()
            || tenant != self.tenant
            || plugin != self.plugin
        {
            return Err("wrong grant scope");
        }
        if bytes.is_empty()
            || bytes.len() > 1024 * 1024
            || meet_feature_common::sha256_hex(bytes) != self.approved_sha256
        {
            return Err("unapproved module");
        }
        let mut config = Config::default();
        config.consume_fuel(true);
        let engine = Engine::new(&config);
        let module = Module::new(&engine, bytes).map_err(|_| "invalid WebAssembly")?;
        if module.imports().next().is_some() {
            return Err("host imports are denied");
        }
        let limits = StoreLimitsBuilder::new()
            .memory_size(4 * 1024 * 1024)
            .memories(1)
            .tables(1)
            .table_elements(1024)
            .instances(1)
            .trap_on_grow_failure(true)
            .build();
        let mut store = Store::new(&engine, limits);
        store.limiter(|limits| limits);
        store.set_fuel(250_000).map_err(|_| "fuel unavailable")?;
        let instance = Linker::<StoreLimits>::new(&engine)
            .instantiate(&mut store, &module)
            .map_err(|_| "resource limit or invalid instance")?
            .ensure_no_start(&mut store)
            .map_err(|_| "start functions are denied")?;
        let hook = instance
            .get_typed_func::<i32, i32>(&store, "meet_hook")
            .map_err(|_| "invalid hook ABI")?;
        self.active()?;
        let value = hook
            .call(&mut store, argument)
            .map_err(|_| "hook trapped or exceeded budget")?;
        self.publish(value)
    }

    // A revoked or expired result may not cross the host boundary even if
    // the interpreter completed before the host resumed the invocation.
    fn publish(&self, value: i32) -> Result<i32, &'static str> {
        self.active()?;
        Ok(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const IDENTITY:&[u8]=b"\0asm\x01\0\0\0\x01\x06\x01\x60\x01\x7f\x01\x7f\x03\x02\x01\0\x07\x0d\x01\x09meet_hook\0\0\x0a\x06\x01\x04\0\x20\0\x0b";
    fn grant(bytes: &[u8]) -> HookGrant {
        HookGrant {
            tenant: "alpha".into(),
            capability: "summary:read".into(),
            plugin: "summary".into(),
            approved_sha256: meet_feature_common::sha256_hex(bytes),
            expires_at: chrono::Utc::now().timestamp() + 5,
            expires: Instant::now() + std::time::Duration::from_secs(5),
            revoked: AtomicBool::new(false),
        }
    }
    #[test]
    fn enforces_grant_and_executes_real_module() {
        let g = grant(IDENTITY);
        assert_eq!(g.execute("alpha", "summary", IDENTITY, 42), Ok(42));
        assert!(g.execute("beta", "summary", IDENTITY, 1).is_err());
        assert!(g.execute("alpha", "other", IDENTITY, 1).is_err());
        assert!(g.execute("alpha", "summary", &IDENTITY[1..], 1).is_err());
        g.revoked.store(true, Ordering::Release);
        assert!(g.execute("alpha", "summary", IDENTITY, 1).is_err());
        let expired = HookGrant {
            expires: Instant::now(),
            ..grant(IDENTITY)
        };
        assert!(expired.execute("alpha", "summary", IDENTITY, 1).is_err());
    }
    #[test]
    fn denies_host_imports_and_oversized_memory() {
        let imported = b"\0asm\x01\0\0\0\x02\x08\x01\x01x\x01y\x03\x7f\0";
        assert_eq!(
            grant(imported).execute("alpha", "summary", imported, 1),
            Err("host imports are denied")
        );
        let large = b"\0asm\x01\0\0\0\x05\x03\x01\0\x41";
        assert_eq!(
            grant(large).execute("alpha", "summary", large, 1),
            Err("resource limit or invalid instance")
        );
    }

    #[test]
    fn signed_approval_binds_capability_lifetime_module_and_tenant() {
        use ring::signature::{Ed25519KeyPair, KeyPair};
        let doc = Ed25519KeyPair::generate_pkcs8(&ring::rand::SystemRandom::new()).unwrap();
        let key = Ed25519KeyPair::from_pkcs8(doc.as_ref()).unwrap();
        let now = chrono::Utc::now().timestamp();
        let mut manifest = serde_json::json!({"schema":"meet.scalar-hook.v1","tenant":"alpha","plugin_id":"summary",
            "wasm_sha256":meet_feature_common::sha256_hex(IDENTITY),"capabilities":["summary:read"],"not_before":now-3,"expires_at":now+60});
        let signed = |value: &serde_json::Value| {
            let raw = serde_json::to_vec(value).unwrap();
            HookGrant::from_signed_manifest(
                key.public_key().as_ref(),
                &raw,
                key.sign(&raw).as_ref(),
            )
        };
        let valid = signed(&manifest).unwrap();
        assert_eq!(
            valid.execute_for("alpha", "summary", "summary:read", IDENTITY, 23),
            Ok(23)
        );
        assert!(valid
            .execute_for("alpha", "summary", "transcript:read", IDENTITY, 23)
            .is_err());
        assert!(valid
            .execute_for("beta", "summary", "summary:read", IDENTITY, 23)
            .is_err());
        let sig = key.sign(&serde_json::to_vec(&manifest).unwrap());
        manifest["tenant"] = serde_json::json!("beta");
        assert!(HookGrant::from_signed_manifest(
            key.public_key().as_ref(),
            &serde_json::to_vec(&manifest).unwrap(),
            sig.as_ref()
        )
        .is_err());
        for (field, value) in [
            ("expires_at", serde_json::json!(now - 1)),
            ("not_before", serde_json::json!(now + 30)),
            ("expires_at", serde_json::json!(i64::MAX)),
            ("capabilities", serde_json::json!(["webhook:emit"])),
            (
                "capabilities",
                serde_json::json!(["summary:read", "transcript:read"]),
            ),
            ("imports", serde_json::json!(true)),
        ] {
            let mut changed = manifest.clone();
            changed[field] = value;
            assert!(signed(&changed).is_err());
        }
        valid.revoke();
        assert_eq!(valid.publish(23), Err("inactive grant"));
        assert!(valid
            .execute_for("alpha", "summary", "summary:read", IDENTITY, 23)
            .is_err());
    }

    #[test]
    fn infinite_guest_loop_exhausts_fuel_without_blocking_next_call() {
        let mut module = IDENTITY[..IDENTITY.len() - 8].to_vec();
        // Body is (loop (br 0)) unreachable. No host calls or wall-clock timing.
        module.extend_from_slice(&[10, 10, 1, 8, 0, 3, 64, 12, 0, 11, 0, 11]);
        assert_eq!(
            grant(&module).execute("alpha", "summary", &module, 1),
            Err("hook trapped or exceeded budget")
        );
        assert_eq!(
            grant(IDENTITY).execute("alpha", "summary", IDENTITY, 31),
            Ok(31)
        );
    }
}
