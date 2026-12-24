use hmac::{Hmac, Mac};
use meet_auth_guard::SigningSecret;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

type HmacSha256 = Hmac<Sha256>;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct F13Input {
    pub workflow_id: String,
    pub target_webhook_url: String,
    pub event_type: String,
    pub partition_key: String,
    #[serde(default)]
    pub attempt_number: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct F13BridgeState {
    pub workflow_id: String,
    pub event_type: String,
    pub partition_key: String,
    pub outbox_status: String,
    pub next_retry_backoff_ms: u64,
    pub dispatch_signature_hmac_sha256: String,
    pub execution_mode: String,
    pub state_checksum: String,
}

pub fn evaluate_f13_bridge(
    input: &F13Input,
    tenant_id: &str,
    signing_secret: &SigningSecret,
    degraded: bool,
) -> Result<F13BridgeState, String> {
    if input.workflow_id.trim().is_empty() {
        return Err("workflow_id must be non-empty".to_string());
    }
    if input.event_type.trim().is_empty() {
        return Err("event_type must be non-empty".to_string());
    }
    if input.partition_key.trim().is_empty() {
        return Err("partition_key must be non-empty".to_string());
    }
    if !input.target_webhook_url.starts_with("https://")
        || input.target_webhook_url.chars().any(char::is_whitespace)
    {
        return Err(
            "target_webhook_url must start with https:// and contain no whitespace".to_string(),
        );
    }
    if !input.event_type.starts_with("com.sonora.") && !input.event_type.starts_with("com.meet.") {
        return Err("event_type must start with com.sonora. or com.meet.".to_string());
    }

    let next_retry_backoff_ms =
        (500u64.saturating_mul(1u64 << input.attempt_number.min(6))).min(60_000);

    let outbox_status = if degraded {
        "buffered_local_outbox"
    } else {
        "enqueued_for_dispatch"
    }
    .to_string();

    let signing_payload = format!(
        "{tenant_id}|{}|{}|{}",
        input.workflow_id, input.event_type, input.partition_key
    );
    let mut mac = HmacSha256::new_from_slice(signing_secret.as_bytes())
        .map_err(|_| "invalid HMAC signing key".to_string())?;
    mac.update(signing_payload.as_bytes());
    let dispatch_signature_hmac_sha256 = hex::encode(mac.finalize().into_bytes());

    let execution_mode = if degraded {
        "ses2_local_outbox_buffer"
    } else {
        "r03_cloudevents_durable_bridge"
    }
    .to_string();

    let checksum_payload = format!(
        "{}|{}|{}|{}|{}|{}|{}",
        input.workflow_id,
        input.event_type,
        input.partition_key,
        outbox_status,
        next_retry_backoff_ms,
        dispatch_signature_hmac_sha256,
        execution_mode
    );
    let mut hasher = Sha256::new();
    hasher.update(checksum_payload.as_bytes());
    let state_checksum = hex::encode(hasher.finalize());

    Ok(F13BridgeState {
        workflow_id: input.workflow_id.clone(),
        event_type: input.event_type.clone(),
        partition_key: input.partition_key.clone(),
        outbox_status,
        next_retry_backoff_ms,
        dispatch_signature_hmac_sha256,
        execution_mode,
        state_checksum,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_secret() -> SigningSecret {
        SigningSecret::new("k9f2a8b4c7d1e3f5a0b2c4d6e8f0a1b3c5d7e9f1a3b5c7d9")
            .expect("valid signing secret")
    }

    #[test]
    fn valid_outbox_enqueue_and_hmac_signature() {
        let input = F13Input {
            workflow_id: "wf-101".to_string(),
            target_webhook_url: "https://hooks.example.com/cloudevents".to_string(),
            event_type: "com.meet.recording.completed".to_string(),
            partition_key: "room-42".to_string(),
            attempt_number: 2,
        };
        let secret = test_secret();
        let state = evaluate_f13_bridge(&input, "tenant-alpha", &secret, false)
            .expect("bridge evaluation should succeed");

        assert_eq!(state.outbox_status, "enqueued_for_dispatch");
        assert_eq!(state.execution_mode, "r03_cloudevents_durable_bridge");
        assert_eq!(state.next_retry_backoff_ms, 2000);
        assert_eq!(state.dispatch_signature_hmac_sha256.len(), 64);
        assert_eq!(state.state_checksum.len(), 64);

        let mut expected_mac =
            HmacSha256::new_from_slice(secret.as_bytes()).expect("hmac key init");
        expected_mac.update(b"tenant-alpha|wf-101|com.meet.recording.completed|room-42");
        assert_eq!(
            state.dispatch_signature_hmac_sha256,
            hex::encode(expected_mac.finalize().into_bytes())
        );
    }

    #[test]
    fn rejects_non_https_and_invalid_event_prefix() {
        let secret = test_secret();

        let non_https = F13Input {
            workflow_id: "wf-102".to_string(),
            target_webhook_url: "http://hooks.example.com/cloudevents".to_string(),
            event_type: "com.sonora.transcript.ready".to_string(),
            partition_key: "room-43".to_string(),
            attempt_number: 0,
        };
        assert!(evaluate_f13_bridge(&non_https, "tenant-alpha", &secret, false).is_err());

        let whitespace_url = F13Input {
            workflow_id: "wf-103".to_string(),
            target_webhook_url: "https://hooks.example.com/cloud events".to_string(),
            event_type: "com.sonora.transcript.ready".to_string(),
            partition_key: "room-43".to_string(),
            attempt_number: 0,
        };
        assert!(evaluate_f13_bridge(&whitespace_url, "tenant-alpha", &secret, false).is_err());

        let invalid_prefix = F13Input {
            workflow_id: "wf-104".to_string(),
            target_webhook_url: "https://hooks.example.com/cloudevents".to_string(),
            event_type: "org.other.event".to_string(),
            partition_key: "room-44".to_string(),
            attempt_number: 0,
        };
        assert!(evaluate_f13_bridge(&invalid_prefix, "tenant-alpha", &secret, false).is_err());
    }

    #[test]
    fn degraded_mode_buffers_locally() {
        let input = F13Input {
            workflow_id: "wf-105".to_string(),
            target_webhook_url: "https://hooks.example.com/cloudevents".to_string(),
            event_type: "com.sonora.workflow.retry".to_string(),
            partition_key: "room-45".to_string(),
            attempt_number: 10,
        };
        let secret = test_secret();
        let state = evaluate_f13_bridge(&input, "tenant-beta", &secret, true)
            .expect("degraded evaluation should succeed");

        assert_eq!(state.outbox_status, "buffered_local_outbox");
        assert_eq!(state.execution_mode, "ses2_local_outbox_buffer");
        assert_eq!(state.next_retry_backoff_ms, 32_000);
        assert_eq!(state.dispatch_signature_hmac_sha256.len(), 64);
        assert_eq!(state.state_checksum.len(), 64);
    }
}
