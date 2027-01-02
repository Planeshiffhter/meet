use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct F27Input {
    pub idp_protocol: String,
    pub scim_group: String,
    pub mapped_role: String,
    pub member_ids: Vec<String>,
    pub prev_audit_hash: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct F27ScimAuditState {
    pub idp_protocol: String,
    pub rebac_tuples: Vec<String>,
    pub immutable_audit_hash_sha256: String,
    pub execution_mode: String,
    pub state_checksum: String,
}

pub fn evaluate_f27_sso_scim(
    input: &F27Input,
    tenant_id: &str,
    degraded: bool,
) -> Result<F27ScimAuditState, String> {
    let idp_protocol = input.idp_protocol.trim().to_ascii_lowercase();
    if idp_protocol != "saml2" && idp_protocol != "oidc" {
        return Err(format!("unsupported idp_protocol: {}", input.idp_protocol));
    }

    let tenant_id = tenant_id.trim();
    if tenant_id.is_empty() {
        return Err("tenant_id must not be empty".to_string());
    }

    let scim_group = input.scim_group.trim();
    if scim_group.is_empty() {
        return Err("scim_group must not be empty".to_string());
    }

    let mapped_role = input.mapped_role.trim();
    if mapped_role.is_empty() {
        return Err("mapped_role must not be empty".to_string());
    }

    if input.member_ids.is_empty() {
        return Err("member_ids must not be empty".to_string());
    }

    let prev_audit_hash = input.prev_audit_hash.trim();
    if prev_audit_hash.len() != 64 || !prev_audit_hash.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("prev_audit_hash must be a 64-character hex string".to_string());
    }

    let mut tuple_set = BTreeSet::new();
    for member in &input.member_ids {
        let m = member.trim();
        if !m.is_empty() {
            tuple_set.insert(format!("tenant:{tenant_id}#{mapped_role}@user:{m}"));
        }
    }

    if tuple_set.is_empty() {
        return Err("member_ids must contain at least one non-empty member".to_string());
    }

    let rebac_tuples: Vec<String> = tuple_set.into_iter().collect();

    let mut audit_hasher = Sha256::new();
    audit_hasher.update(prev_audit_hash.to_ascii_lowercase().as_bytes());
    audit_hasher.update(b"\0");
    audit_hasher.update(idp_protocol.as_bytes());
    audit_hasher.update(b"\0");
    audit_hasher.update(scim_group.as_bytes());
    for tuple in &rebac_tuples {
        audit_hasher.update(b"\0");
        audit_hasher.update(tuple.as_bytes());
    }
    let immutable_audit_hash_sha256 = hex::encode(audit_hasher.finalize());

    let execution_mode = if degraded {
        "ses2_cached_tuple_readonly"
    } else {
        "r22_atomic_scim_rebac_sync"
    }
    .to_string();

    let mut state_hasher = Sha256::new();
    state_hasher.update(idp_protocol.as_bytes());
    state_hasher.update(b"\0");
    state_hasher.update(execution_mode.as_bytes());
    state_hasher.update(b"\0");
    state_hasher.update(immutable_audit_hash_sha256.as_bytes());
    for tuple in &rebac_tuples {
        state_hasher.update(b"\0");
        state_hasher.update(tuple.as_bytes());
    }
    let state_checksum = hex::encode(state_hasher.finalize());

    Ok(F27ScimAuditState {
        idp_protocol,
        rebac_tuples,
        immutable_audit_hash_sha256,
        execution_mode,
        state_checksum,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const GENESIS_HASH: &str = "0000000000000000000000000000000000000000000000000000000000000000";

    #[test]
    fn valid_saml_and_oidc_scim_mapping_and_audit_chain() {
        let saml_input = F27Input {
            idp_protocol: "SAML2".to_string(),
            scim_group: "grp-admins".to_string(),
            mapped_role: "admin".to_string(),
            member_ids: vec![
                "u-carol".to_string(),
                "u-alice".to_string(),
                "u-carol".to_string(),
                "   ".to_string(),
                "u-bob".to_string(),
            ],
            prev_audit_hash: GENESIS_HASH.to_string(),
        };

        let saml_state =
            evaluate_f27_sso_scim(&saml_input, "acme", false).expect("saml2 evaluation failed");

        assert_eq!(saml_state.idp_protocol, "saml2");
        assert_eq!(
            saml_state.rebac_tuples,
            vec![
                "tenant:acme#admin@user:u-alice".to_string(),
                "tenant:acme#admin@user:u-bob".to_string(),
                "tenant:acme#admin@user:u-carol".to_string(),
            ]
        );
        assert_eq!(saml_state.execution_mode, "r22_atomic_scim_rebac_sync");
        assert_eq!(saml_state.immutable_audit_hash_sha256.len(), 64);
        assert_eq!(saml_state.state_checksum.len(), 64);

        let oidc_input = F27Input {
            idp_protocol: "OIDC".to_string(),
            scim_group: "grp-editors".to_string(),
            mapped_role: "editor".to_string(),
            member_ids: vec!["u-dave".to_string()],
            prev_audit_hash: saml_state.immutable_audit_hash_sha256.clone(),
        };

        let oidc_state =
            evaluate_f27_sso_scim(&oidc_input, "acme", false).expect("oidc evaluation failed");

        assert_eq!(oidc_state.idp_protocol, "oidc");
        assert_ne!(
            oidc_state.immutable_audit_hash_sha256,
            saml_state.immutable_audit_hash_sha256
        );
    }

    #[test]
    fn rejects_unsupported_idp_and_invalid_prev_hash() {
        let bad_protocol = F27Input {
            idp_protocol: "ldap".to_string(),
            scim_group: "grp-users".to_string(),
            mapped_role: "viewer".to_string(),
            member_ids: vec!["u-1".to_string()],
            prev_audit_hash: GENESIS_HASH.to_string(),
        };
        assert!(evaluate_f27_sso_scim(&bad_protocol, "acme", false).is_err());

        let short_hash = F27Input {
            idp_protocol: "oidc".to_string(),
            scim_group: "grp-users".to_string(),
            mapped_role: "viewer".to_string(),
            member_ids: vec!["u-1".to_string()],
            prev_audit_hash: "abcd".to_string(),
        };
        assert!(evaluate_f27_sso_scim(&short_hash, "acme", false).is_err());

        let non_hex_hash = F27Input {
            idp_protocol: "saml2".to_string(),
            scim_group: "grp-users".to_string(),
            mapped_role: "viewer".to_string(),
            member_ids: vec!["u-1".to_string()],
            prev_audit_hash: "z".repeat(64),
        };
        assert!(evaluate_f27_sso_scim(&non_hex_hash, "acme", false).is_err());
    }

    #[test]
    fn degraded_mode_uses_cached_tuple_readonly_fallback() {
        let input = F27Input {
            idp_protocol: "oidc".to_string(),
            scim_group: "grp-secops".to_string(),
            mapped_role: "auditor".to_string(),
            member_ids: vec!["u-sec-1".to_string()],
            prev_audit_hash: GENESIS_HASH.to_string(),
        };

        let normal = evaluate_f27_sso_scim(&input, "acme", false).expect("normal eval failed");
        let degraded = evaluate_f27_sso_scim(&input, "acme", true).expect("degraded eval failed");

        assert_eq!(normal.execution_mode, "r22_atomic_scim_rebac_sync");
        assert_eq!(degraded.execution_mode, "ses2_cached_tuple_readonly");
        assert_eq!(
            normal.immutable_audit_hash_sha256,
            degraded.immutable_audit_hash_sha256
        );
        assert_ne!(normal.state_checksum, degraded.state_checksum);
    }
}
