use chrono::{Duration, Utc};
use hmac::{Hmac, Mac};
use meet_auth_guard::SigningSecret;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

type HmacSha256 = Hmac<Sha256>;

const MIN_EMBED_TTL_SECONDS: u32 = 60;
const MAX_EMBED_TTL_SECONDS: u32 = 900;
const MODE_SHORT_LIVED_EMBED: &str = "r37_short_lived_embed_token";
const MODE_STATIC_SNAPSHOT_ONLY: &str = "ses2_static_snapshot_only";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct F23Input {
    pub dashboard_id: String,
    pub allowed_widgets: Vec<String>,
    pub ttl_seconds: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct F23EmbedState {
    pub dashboard_id: String,
    pub allowed_widgets: Vec<String>,
    pub expires_at: String,
    pub embed_token_hmac_sha256: String,
    pub execution_mode: String,
    pub state_checksum: String,
}

#[derive(Serialize)]
struct EmbedTokenHeader<'a> {
    alg: &'a str,
    typ: &'a str,
    enc: &'a str,
}

#[derive(Serialize)]
struct EmbedTokenClaims<'a> {
    tenant_id: &'a str,
    dashboard_id: &'a str,
    allowed_widgets: &'a [String],
    expires_at: &'a str,
}

fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hex::encode(hasher.finalize())
}

pub fn evaluate_f23_embed(
    input: &F23Input,
    tenant_id: &str,
    signing_secret: &SigningSecret,
    degraded: bool,
) -> Result<F23EmbedState, String> {
    let dashboard_id = input.dashboard_id.trim();
    if dashboard_id.is_empty() {
        return Err("dashboard_id must not be empty".to_string());
    }

    if input.allowed_widgets.is_empty() {
        return Err("allowed_widgets must not be empty".to_string());
    }

    if !(MIN_EMBED_TTL_SECONDS..=MAX_EMBED_TTL_SECONDS).contains(&input.ttl_seconds) {
        return Err(format!(
            "ttl_seconds must be within {MIN_EMBED_TTL_SECONDS}..={MAX_EMBED_TTL_SECONDS}, got {}",
            input.ttl_seconds
        ));
    }

    let expires_at = (Utc::now() + Duration::seconds(i64::from(input.ttl_seconds))).to_rfc3339();

    let header = EmbedTokenHeader {
        alg: "HS256",
        typ: "MEET-BI-EMBED",
        enc: "hex",
    };
    let header_json = serde_json::to_vec(&header)
        .map_err(|err| format!("failed to serialize embed token header: {err}"))?;
    let header_hex = hex::encode(header_json);

    let claims = EmbedTokenClaims {
        tenant_id,
        dashboard_id,
        allowed_widgets: &input.allowed_widgets,
        expires_at: &expires_at,
    };
    let claims_json = serde_json::to_vec(&claims)
        .map_err(|err| format!("failed to serialize embed token claims: {err}"))?;
    let claims_hex = hex::encode(claims_json);

    let signing_input = format!("{header_hex}.{claims_hex}");
    let mut mac = HmacSha256::new_from_slice(signing_secret.as_bytes())
        .map_err(|_| "failed to initialize HMAC-SHA256 key".to_string())?;
    mac.update(signing_input.as_bytes());
    let signature_hex = hex::encode(mac.finalize().into_bytes());

    let embed_token_hmac_sha256 = format!("{signing_input}.{signature_hex}");
    let execution_mode = if degraded {
        MODE_STATIC_SNAPSHOT_ONLY.to_string()
    } else {
        MODE_SHORT_LIVED_EMBED.to_string()
    };

    let checksum_material = format!(
        "{tenant_id}|{dashboard_id}|{}|{expires_at}|{embed_token_hmac_sha256}|{execution_mode}",
        input.allowed_widgets.join(",")
    );
    let state_checksum = sha256_hex(checksum_material.as_bytes());

    Ok(F23EmbedState {
        dashboard_id: dashboard_id.to_string(),
        allowed_widgets: input.allowed_widgets.clone(),
        expires_at,
        embed_token_hmac_sha256,
        execution_mode,
        state_checksum,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_signing_secret() -> SigningSecret {
        SigningSecret::new("k9f2a8b4c7d1e3f5a0b2c4d6e8f0a1b3c5d7e9f1a3b5c7d9")
            .expect("valid test signing secret")
    }

    #[test]
    fn mints_valid_signed_embed_token() {
        let secret = test_signing_secret();
        let input = F23Input {
            dashboard_id: "exec-q4-kpi".to_string(),
            allowed_widgets: vec!["arr_trend".to_string(), "churn_cohort".to_string()],
            ttl_seconds: 300,
        };

        let state =
            evaluate_f23_embed(&input, "tenant-alpha", &secret, false).expect("valid embed state");

        assert_eq!(state.dashboard_id, "exec-q4-kpi");
        assert_eq!(state.allowed_widgets, input.allowed_widgets);
        assert_eq!(state.execution_mode, MODE_SHORT_LIVED_EMBED);
        assert_eq!(state.state_checksum.len(), 64);

        let parts: Vec<&str> = state.embed_token_hmac_sha256.split('.').collect();
        assert_eq!(parts.len(), 3);

        let signing_input = format!("{}.{}", parts[0], parts[1]);
        let mut verifier =
            HmacSha256::new_from_slice(secret.as_bytes()).expect("hmac verifier init");
        verifier.update(signing_input.as_bytes());
        let expected_sig = hex::encode(verifier.finalize().into_bytes());
        assert_eq!(parts[2], expected_sig);

        let claims_bytes = hex::decode(parts[1]).expect("hex claims decode");
        let claims: serde_json::Value =
            serde_json::from_slice(&claims_bytes).expect("claims json decode");
        assert_eq!(claims["tenant_id"], "tenant-alpha");
        assert_eq!(claims["dashboard_id"], "exec-q4-kpi");
        assert_eq!(claims["expires_at"], state.expires_at);
        assert_eq!(
            claims["allowed_widgets"],
            serde_json::json!(["arr_trend", "churn_cohort"])
        );
    }

    #[test]
    fn rejects_invalid_ttl_and_empty_widgets() {
        let secret = test_signing_secret();

        let ttl_too_low = F23Input {
            dashboard_id: "exec-q4-kpi".to_string(),
            allowed_widgets: vec!["arr_trend".to_string()],
            ttl_seconds: 59,
        };
        assert!(evaluate_f23_embed(&ttl_too_low, "tenant-alpha", &secret, false).is_err());

        let ttl_too_high = F23Input {
            dashboard_id: "exec-q4-kpi".to_string(),
            allowed_widgets: vec!["arr_trend".to_string()],
            ttl_seconds: 901,
        };
        assert!(evaluate_f23_embed(&ttl_too_high, "tenant-alpha", &secret, false).is_err());

        let empty_widgets = F23Input {
            dashboard_id: "exec-q4-kpi".to_string(),
            allowed_widgets: Vec::new(),
            ttl_seconds: 300,
        };
        assert!(evaluate_f23_embed(&empty_widgets, "tenant-alpha", &secret, false).is_err());

        let empty_dashboard = F23Input {
            dashboard_id: "   ".to_string(),
            allowed_widgets: vec!["arr_trend".to_string()],
            ttl_seconds: 300,
        };
        assert!(evaluate_f23_embed(&empty_dashboard, "tenant-alpha", &secret, false).is_err());
    }

    #[test]
    fn degraded_mode_uses_static_snapshot_fallback() {
        let secret = test_signing_secret();
        let input = F23Input {
            dashboard_id: "board-summary".to_string(),
            allowed_widgets: vec!["nrr".to_string()],
            ttl_seconds: 60,
        };

        let state =
            evaluate_f23_embed(&input, "tenant-beta", &secret, true).expect("degraded embed state");

        assert_eq!(state.execution_mode, MODE_STATIC_SNAPSHOT_ONLY);
        assert_eq!(state.embed_token_hmac_sha256.split('.').count(), 3);
        assert_eq!(state.state_checksum.len(), 64);
    }
}
