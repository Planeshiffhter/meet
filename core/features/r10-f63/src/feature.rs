use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FieldDiff {
    pub field_name: String,
    pub old_value: String,
    pub new_value: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct F63Input {
    pub target_system: String,
    pub human_confirmed: bool,
    pub field_accuracy_pct: f64,
    pub field_diffs: Vec<FieldDiff>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct F63CrmSyncState {
    pub target_system: String,
    pub writeback_status: String,
    pub diff_count: usize,
    pub accuracy_sla_met: bool,
    pub diff_preview_digest_sha256: String,
    pub execution_mode: String,
    pub state_checksum: String,
}

fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hex::encode(hasher.finalize())
}

fn compute_diff_preview_digest(diffs: &[FieldDiff]) -> String {
    let mut canonical: Vec<(&str, &str, &str)> = diffs
        .iter()
        .map(|d| {
            (
                d.field_name.as_str(),
                d.old_value.as_str(),
                d.new_value.as_str(),
            )
        })
        .collect();
    canonical.sort_unstable();

    let mut payload = String::new();
    for (field_name, old_value, new_value) in canonical {
        payload.push_str(&format!(
            "{}:{}\n{}:{}\n{}:{}\n",
            field_name.len(),
            field_name,
            old_value.len(),
            old_value,
            new_value.len(),
            new_value
        ));
    }

    sha256_hex(payload.as_bytes())
}

pub fn evaluate_f63_crm_sync(input: &F63Input, degraded: bool) -> Result<F63CrmSyncState, String> {
    let target_system = input.target_system.trim().to_ascii_lowercase();
    if !matches!(
        target_system.as_str(),
        "salesforce" | "hubspot" | "jira" | "linear"
    ) {
        return Err(format!(
            "unsupported target_system '{}'; expected one of salesforce, hubspot, jira, linear",
            input.target_system
        ));
    }

    if !(input.field_accuracy_pct.is_finite() && (0.0..=100.0).contains(&input.field_accuracy_pct))
    {
        return Err("field_accuracy_pct must be finite and within 0.0..=100.0".to_string());
    }

    if input.field_diffs.is_empty() {
        return Err("field_diffs must be non-empty".to_string());
    }

    if input
        .field_diffs
        .iter()
        .any(|diff| diff.field_name.trim().is_empty())
    {
        return Err("every FieldDiff must have a non-empty field_name".to_string());
    }

    let writeback_status = if degraded {
        "degraded_preview_only"
    } else if input.human_confirmed {
        "ready_to_sync"
    } else {
        "awaiting_human_confirmation"
    }
    .to_string();

    let diff_count = input.field_diffs.len();
    let accuracy_sla_met = !degraded && input.field_accuracy_pct >= 90.0;
    let diff_preview_digest_sha256 = compute_diff_preview_digest(&input.field_diffs);

    let execution_mode = if degraded {
        "ses2_diff_preview_card_only"
    } else {
        "meddpicc_schema_webhook_sync"
    }
    .to_string();

    let checksum_payload = format!(
        "target_system={target_system}|writeback_status={writeback_status}|diff_count={diff_count}|accuracy_sla_met={accuracy_sla_met}|diff_preview_digest_sha256={diff_preview_digest_sha256}|execution_mode={execution_mode}"
    );
    let state_checksum = sha256_hex(checksum_payload.as_bytes());

    Ok(F63CrmSyncState {
        target_system,
        writeback_status,
        diff_count,
        accuracy_sla_met,
        diff_preview_digest_sha256,
        execution_mode,
        state_checksum,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_diffs() -> Vec<FieldDiff> {
        vec![
            FieldDiff {
                field_name: "economic_buyer".to_string(),
                old_value: "TBD".to_string(),
                new_value: "VP Engineering".to_string(),
            },
            FieldDiff {
                field_name: "next_step".to_string(),
                old_value: "Discovery".to_string(),
                new_value: "Security review".to_string(),
            },
        ]
    }

    #[test]
    fn human_confirmed_high_accuracy_is_ready_to_sync() {
        let input = F63Input {
            target_system: "Salesforce".to_string(),
            human_confirmed: true,
            field_accuracy_pct: 94.5,
            field_diffs: sample_diffs(),
        };

        let state = evaluate_f63_crm_sync(&input, false).expect("valid input should succeed");
        assert_eq!(state.target_system, "salesforce");
        assert_eq!(state.writeback_status, "ready_to_sync");
        assert_eq!(state.diff_count, 2);
        assert!(state.accuracy_sla_met);
        assert_eq!(state.execution_mode, "meddpicc_schema_webhook_sync");
        assert_eq!(state.diff_preview_digest_sha256.len(), 64);
        assert_eq!(state.state_checksum.len(), 64);
    }

    #[test]
    fn unconfirmed_stays_awaiting_human_confirmation() {
        let input = F63Input {
            target_system: "jira".to_string(),
            human_confirmed: false,
            field_accuracy_pct: 92.0,
            field_diffs: sample_diffs(),
        };

        let state = evaluate_f63_crm_sync(&input, false).expect("valid input should succeed");
        assert_eq!(state.target_system, "jira");
        assert_eq!(state.writeback_status, "awaiting_human_confirmation");
        assert!(state.accuracy_sla_met);
        assert_eq!(state.execution_mode, "meddpicc_schema_webhook_sync");
    }

    #[test]
    fn invalid_target_system_is_rejected() {
        let input = F63Input {
            target_system: "notion".to_string(),
            human_confirmed: true,
            field_accuracy_pct: 95.0,
            field_diffs: sample_diffs(),
        };

        let err = evaluate_f63_crm_sync(&input, false).expect_err("invalid target should fail");
        assert!(err.contains("unsupported target_system"));
    }
}
