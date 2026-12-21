//! Feature R10-F26: R25 Branded Email Edge & Inbound Reply Pipe.

use hmac::{Hmac, Mac};
use meet_auth_guard::SigningSecret;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

type HmacSha256 = Hmac<Sha256>;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct F26Input {
    pub from_address: String,
    pub to_addresses: Vec<String>,
    pub subject: String,
    pub reply_thread_id: String,
    pub mta_sts_enforce: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct F26EmailState {
    pub from_address: String,
    pub recipient_count: usize,
    pub reply_thread_id: String,
    pub dkim_hmac_sha256: String,
    pub message_digest_sha256: String,
    pub execution_mode: String,
    pub state_checksum: String,
}

fn is_valid_email(address: &str) -> bool {
    let trimmed = address.trim();
    !trimmed.is_empty() && trimmed.contains('@') && trimmed.contains('.')
}

pub fn evaluate_f26_email_edge(
    input: &F26Input,
    tenant_id: &str,
    signing_secret: &SigningSecret,
    degraded: bool,
) -> Result<F26EmailState, String> {
    if !is_valid_email(&input.from_address) {
        return Err("from_address must contain '@' and '.'".to_string());
    }
    if input.to_addresses.is_empty() {
        return Err("to_addresses must be non-empty".to_string());
    }
    for recipient in &input.to_addresses {
        if !is_valid_email(recipient) {
            return Err("every recipient in to_addresses must contain '@' and '.'".to_string());
        }
    }
    if input.subject.trim().is_empty() {
        return Err("subject must be non-empty".to_string());
    }
    if input.reply_thread_id.trim().is_empty() {
        return Err("reply_thread_id must be non-empty".to_string());
    }

    let mut sorted_recipients = input.to_addresses.clone();
    sorted_recipients.sort();

    let mut digest_hasher = Sha256::new();
    digest_hasher.update(tenant_id.as_bytes());
    digest_hasher.update(b"|");
    digest_hasher.update(input.from_address.as_bytes());
    digest_hasher.update(b"|");
    for (idx, recipient) in sorted_recipients.iter().enumerate() {
        if idx > 0 {
            digest_hasher.update(b",");
        }
        digest_hasher.update(recipient.as_bytes());
    }
    digest_hasher.update(b"|");
    digest_hasher.update(input.subject.as_bytes());
    digest_hasher.update(b"|");
    digest_hasher.update(input.reply_thread_id.as_bytes());
    let message_digest_sha256 = hex::encode(digest_hasher.finalize());

    let mut mac = HmacSha256::new_from_slice(signing_secret.as_bytes())
        .map_err(|err| format!("failed to initialize HMAC-SHA256: {err}"))?;
    let dkim_payload = format!(
        "{tenant_id}|{message_digest_sha256}|{}",
        input.mta_sts_enforce
    );
    mac.update(dkim_payload.as_bytes());
    let dkim_hmac_sha256 = hex::encode(mac.finalize().into_bytes());

    let execution_mode = if degraded {
        "ses2_local_outbox_queue"
    } else if input.mta_sts_enforce {
        "r25_dkim_mta_sts_strict_relay"
    } else {
        "r25_dkim_relay"
    }
    .to_string();

    let recipient_count = sorted_recipients.len();
    let checksum_input = format!(
        "{tenant_id}|{}|{recipient_count}|{}|{dkim_hmac_sha256}|{message_digest_sha256}|{execution_mode}",
        input.from_address, input.reply_thread_id
    );
    let mut checksum_hasher = Sha256::new();
    checksum_hasher.update(checksum_input.as_bytes());
    let state_checksum = hex::encode(checksum_hasher.finalize());

    Ok(F26EmailState {
        from_address: input.from_address.clone(),
        recipient_count,
        reply_thread_id: input.reply_thread_id.clone(),
        dkim_hmac_sha256,
        message_digest_sha256,
        execution_mode,
        state_checksum,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_signing_secret() -> SigningSecret {
        SigningSecret::new("k9f3b8d1e4a7c2f5098b3e6a1d4c7f20a5b8e1c4d7f0a3b6")
            .expect("valid test signing secret")
    }

    #[test]
    fn valid_signed_dkim_mta_sts_dispatch() {
        let secret = test_signing_secret();
        let input_a = F26Input {
            from_address: "noreply@meet.example.com".to_string(),
            to_addresses: vec![
                "bob@example.org".to_string(),
                "alice@example.org".to_string(),
            ],
            subject: "Quarterly Review Invite".to_string(),
            reply_thread_id: "thr-2026-001".to_string(),
            mta_sts_enforce: true,
        };
        let input_b = F26Input {
            to_addresses: vec![
                "alice@example.org".to_string(),
                "bob@example.org".to_string(),
            ],
            ..input_a.clone()
        };

        let state_a = evaluate_f26_email_edge(&input_a, "tenant-alpha", &secret, false)
            .expect("valid dispatch should succeed");
        let state_b = evaluate_f26_email_edge(&input_b, "tenant-alpha", &secret, false)
            .expect("valid reordered dispatch should succeed");

        assert_eq!(state_a.from_address, "noreply@meet.example.com");
        assert_eq!(state_a.recipient_count, 2);
        assert_eq!(state_a.reply_thread_id, "thr-2026-001");
        assert_eq!(state_a.execution_mode, "r25_dkim_mta_sts_strict_relay");
        assert_eq!(state_a.message_digest_sha256.len(), 64);
        assert_eq!(state_a.dkim_hmac_sha256.len(), 64);
        assert_eq!(state_a.state_checksum.len(), 64);
        assert_eq!(state_a, state_b);

        let non_strict = F26Input {
            mta_sts_enforce: false,
            ..input_a
        };
        let state_non_strict = evaluate_f26_email_edge(&non_strict, "tenant-alpha", &secret, false)
            .expect("non-strict dispatch should succeed");
        assert_eq!(state_non_strict.execution_mode, "r25_dkim_relay");
        assert_ne!(state_non_strict.dkim_hmac_sha256, state_a.dkim_hmac_sha256);
    }

    #[test]
    fn invalid_email_and_empty_recipients_rejected() {
        let secret = test_signing_secret();

        let bad_from = F26Input {
            from_address: "invalid-address".to_string(),
            to_addresses: vec!["alice@example.org".to_string()],
            subject: "Hello".to_string(),
            reply_thread_id: "thr-1".to_string(),
            mta_sts_enforce: true,
        };
        assert!(evaluate_f26_email_edge(&bad_from, "tenant-alpha", &secret, false).is_err());

        let empty_to = F26Input {
            from_address: "noreply@meet.example.com".to_string(),
            to_addresses: vec![],
            subject: "Hello".to_string(),
            reply_thread_id: "thr-1".to_string(),
            mta_sts_enforce: true,
        };
        assert!(evaluate_f26_email_edge(&empty_to, "tenant-alpha", &secret, false).is_err());

        let bad_recipient = F26Input {
            from_address: "noreply@meet.example.com".to_string(),
            to_addresses: vec![
                "alice@example.org".to_string(),
                "missing-dot@localhost".to_string(),
            ],
            subject: "Hello".to_string(),
            reply_thread_id: "thr-1".to_string(),
            mta_sts_enforce: true,
        };
        assert!(evaluate_f26_email_edge(&bad_recipient, "tenant-alpha", &secret, false).is_err());

        let empty_subject = F26Input {
            from_address: "noreply@meet.example.com".to_string(),
            to_addresses: vec!["alice@example.org".to_string()],
            subject: "   ".to_string(),
            reply_thread_id: "thr-1".to_string(),
            mta_sts_enforce: false,
        };
        assert!(evaluate_f26_email_edge(&empty_subject, "tenant-alpha", &secret, false).is_err());

        let empty_thread = F26Input {
            from_address: "noreply@meet.example.com".to_string(),
            to_addresses: vec!["alice@example.org".to_string()],
            subject: "Hello".to_string(),
            reply_thread_id: String::new(),
            mta_sts_enforce: false,
        };
        assert!(evaluate_f26_email_edge(&empty_thread, "tenant-alpha", &secret, false).is_err());
    }

    #[test]
    fn degraded_local_outbox_fallback() {
        let secret = test_signing_secret();
        let input = F26Input {
            from_address: "noreply@meet.example.com".to_string(),
            to_addresses: vec!["alice@example.org".to_string()],
            subject: "Follow-up Notes".to_string(),
            reply_thread_id: "thr-2026-degraded".to_string(),
            mta_sts_enforce: true,
        };

        let normal = evaluate_f26_email_edge(&input, "tenant-beta", &secret, false)
            .expect("normal dispatch should succeed");
        let degraded = evaluate_f26_email_edge(&input, "tenant-beta", &secret, true)
            .expect("degraded dispatch should fall back to local outbox");

        assert_eq!(degraded.execution_mode, "ses2_local_outbox_queue");
        assert_eq!(degraded.message_digest_sha256, normal.message_digest_sha256);
        assert_eq!(degraded.dkim_hmac_sha256, normal.dkim_hmac_sha256);
        assert_ne!(degraded.state_checksum, normal.state_checksum);
    }
}
