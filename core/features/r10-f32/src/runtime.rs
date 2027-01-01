//! Pure local hook execution. Only the host may issue a grant.
//! No WASI, host handles, shared memory or network imports are available.
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;
use wasmi::{Config, Engine, Linker, Module, Store, StoreLimits, StoreLimitsBuilder};

pub struct HookGrant {
    pub tenant: String,
    pub plugin: String,
    pub approved_sha256: String,
    pub expires: Instant,
    pub revoked: AtomicBool,
}

impl HookGrant {
    fn active(&self) -> Result<(), &'static str> {
        if self.revoked.load(Ordering::Acquire) || Instant::now() >= self.expires {
            return Err("inactive grant");
        }
        Ok(())
    }

    /// Run on the host's blocking pool. Only a scalar argument and result cross the boundary.
    pub fn execute(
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
            plugin: "summary".into(),
            approved_sha256: meet_feature_common::sha256_hex(bytes),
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
}
