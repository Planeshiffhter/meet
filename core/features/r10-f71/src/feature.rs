use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct F71Input {
    pub e2ee_sync_packets: bool,
    pub chunked_resumable_audio: bool,
    pub local_lamport_clock: u64,
    pub remote_lamport_clock: u64,
    pub delta_ops_count: u32,
    pub merge_latency_ms: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct F71CrdtSyncState {
    pub merged_lamport_clock: u64,
    pub conflict_free: bool,
    pub merge_sla_met: bool,
    pub delta_ops_applied: u32,
    pub execution_mode: String,
    pub state_checksum: String,
}

pub fn evaluate_f71_crdt_sync(
    input: &F71Input,
    degraded: bool,
) -> Result<F71CrdtSyncState, String> {
    if !input.e2ee_sync_packets {
        return Err("fail closed: R08 E2EE sync packet invariant violated".to_string());
    }
    if !input.chunked_resumable_audio {
        return Err("chunked resumable audio guard violated".to_string());
    }
    if input.delta_ops_count < 1 {
        return Err("delta_ops_count must be at least 1".to_string());
    }

    let merged_lamport_clock = input
        .local_lamport_clock
        .max(input.remote_lamport_clock)
        .saturating_add(1);
    let conflict_free = true;
    let merge_sla_met = !degraded && input.merge_latency_ms < 200;
    let delta_ops_applied = input.delta_ops_count;
    let execution_mode = if degraded {
        "ses2_local_sqlite_wal_queue_only"
    } else {
        "r11_crdt_e2ee_delta_sync"
    }
    .to_string();

    let mut hasher = Sha256::new();
    let payload = format!(
        "{merged_lamport_clock}|{conflict_free}|{merge_sla_met}|{delta_ops_applied}|{execution_mode}"
    );
    hasher.update(payload.as_bytes());
    let state_checksum = hex::encode(hasher.finalize());

    Ok(F71CrdtSyncState {
        merged_lamport_clock,
        conflict_free,
        merge_sla_met,
        delta_ops_applied,
        execution_mode,
        state_checksum,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sub_200ms_e2ee_merge_advances_lamport_clock_and_meets_sla() {
        let input = F71Input {
            e2ee_sync_packets: true,
            chunked_resumable_audio: true,
            local_lamport_clock: 41,
            remote_lamport_clock: 58,
            delta_ops_count: 12,
            merge_latency_ms: 145,
        };

        let state = evaluate_f71_crdt_sync(&input, false).expect("valid CRDT sync input");
        assert_eq!(state.merged_lamport_clock, 59);
        assert!(state.conflict_free);
        assert!(state.merge_sla_met);
        assert_eq!(state.delta_ops_applied, 12);
        assert_eq!(state.execution_mode, "r11_crdt_e2ee_delta_sync");
        assert_eq!(state.state_checksum.len(), 64);
    }

    #[test]
    fn rejects_missing_e2ee_sync_packets() {
        let input = F71Input {
            e2ee_sync_packets: false,
            chunked_resumable_audio: true,
            local_lamport_clock: 10,
            remote_lamport_clock: 12,
            delta_ops_count: 5,
            merge_latency_ms: 50,
        };

        assert!(evaluate_f71_crdt_sync(&input, false).is_err());
    }

    #[test]
    fn rejects_missing_chunked_resumable_audio() {
        let input = F71Input {
            e2ee_sync_packets: true,
            chunked_resumable_audio: false,
            local_lamport_clock: 10,
            remote_lamport_clock: 12,
            delta_ops_count: 5,
            merge_latency_ms: 50,
        };

        assert!(evaluate_f71_crdt_sync(&input, false).is_err());
    }
}
