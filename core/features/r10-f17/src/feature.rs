use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct F17Input {
    pub table_name: String,
    pub partition_year: u16,
    pub partition_month: u8,
    pub shard_count: u16,
    pub retention_days: u16,
    pub backup_bucket_uri: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct F17PartitionState {
    pub partition_id: String,
    pub shard_index: u16,
    pub retention_days: u16,
    pub backup_target: String,
    pub backup_manifest_sha256: String,
    pub execution_mode: String,
    pub state_checksum: String,
}

pub fn evaluate_f17_partition(
    input: &F17Input,
    tenant_id: &str,
    degraded: bool,
) -> Result<F17PartitionState, String> {
    if input.table_name.is_empty()
        || !input
            .table_name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_')
    {
        return Err(
            "table_name must be non-empty and contain only ASCII alphanumeric or underscore characters"
                .to_string(),
        );
    }

    if !(2020..=2100).contains(&input.partition_year) {
        return Err("partition_year must be in 2020..=2100".to_string());
    }

    if !(1..=12).contains(&input.partition_month) {
        return Err("partition_month must be in 1..=12".to_string());
    }

    if !(1..=256).contains(&input.shard_count) {
        return Err("shard_count must be in 1..=256".to_string());
    }

    if !(7..=3650).contains(&input.retention_days) {
        return Err("retention_days must be in 7..=3650".to_string());
    }

    if !input.backup_bucket_uri.starts_with("s3://")
        && !input.backup_bucket_uri.starts_with("gs://")
    {
        return Err("backup_bucket_uri must start with s3:// or gs://".to_string());
    }

    let mut tenant_hasher = Sha256::new();
    tenant_hasher.update(tenant_id.as_bytes());
    let tenant_digest = tenant_hasher.finalize();
    let shard_seed = u16::from_be_bytes([tenant_digest[0], tenant_digest[1]]);
    let shard_index = shard_seed % input.shard_count;

    let partition_id = format!(
        "{}_p_{:04}_{:02}_s{:03}",
        input.table_name, input.partition_year, input.partition_month, shard_index
    );

    let backup_target = if degraded {
        "local_sqlite_wal_checkpoint".to_string()
    } else {
        input.backup_bucket_uri.clone()
    };

    let mut manifest_hasher = Sha256::new();
    manifest_hasher.update(tenant_id.as_bytes());
    manifest_hasher.update(b"|");
    manifest_hasher.update(partition_id.as_bytes());
    manifest_hasher.update(b"|");
    manifest_hasher.update(input.retention_days.to_be_bytes());
    manifest_hasher.update(b"|");
    manifest_hasher.update(backup_target.as_bytes());
    let backup_manifest_sha256 = hex::encode(manifest_hasher.finalize());

    let execution_mode = if degraded {
        "ses2_local_wal_backup_fallback".to_string()
    } else {
        "tenant_hash_time_partition_backup".to_string()
    };

    let mut state_hasher = Sha256::new();
    state_hasher.update(partition_id.as_bytes());
    state_hasher.update(b"|");
    state_hasher.update(shard_index.to_be_bytes());
    state_hasher.update(b"|");
    state_hasher.update(input.retention_days.to_be_bytes());
    state_hasher.update(b"|");
    state_hasher.update(backup_target.as_bytes());
    state_hasher.update(b"|");
    state_hasher.update(backup_manifest_sha256.as_bytes());
    state_hasher.update(b"|");
    state_hasher.update(execution_mode.as_bytes());
    let state_checksum = hex::encode(state_hasher.finalize());

    Ok(F17PartitionState {
        partition_id,
        shard_index,
        retention_days: input.retention_days,
        backup_target,
        backup_manifest_sha256,
        execution_mode,
        state_checksum,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_input() -> F17Input {
        F17Input {
            table_name: "meeting_events".to_string(),
            partition_year: 2026,
            partition_month: 12,
            shard_count: 16,
            retention_days: 90,
            backup_bucket_uri: "s3://meet-backups/prod".to_string(),
        }
    }

    #[test]
    fn deterministic_partition_shard_and_manifest() {
        let input = sample_input();
        let first = evaluate_f17_partition(&input, "tenant-alpha", false).expect("valid input");
        let second = evaluate_f17_partition(&input, "tenant-alpha", false).expect("valid input");

        assert_eq!(first, second);
        assert!(first.shard_index < input.shard_count);
        assert_eq!(
            first.partition_id,
            format!("meeting_events_p_2026_12_s{:03}", first.shard_index)
        );
        assert_eq!(first.backup_target, "s3://meet-backups/prod");
        assert_eq!(first.execution_mode, "tenant_hash_time_partition_backup");
        assert_eq!(first.backup_manifest_sha256.len(), 64);
        assert_eq!(first.state_checksum.len(), 64);
    }

    #[test]
    fn invalid_month_uri_and_retention_rejected() {
        let mut bad_month = sample_input();
        bad_month.partition_month = 13;
        assert!(evaluate_f17_partition(&bad_month, "tenant-alpha", false).is_err());

        let mut bad_uri = sample_input();
        bad_uri.backup_bucket_uri = "https://example.com/backups".to_string();
        assert!(evaluate_f17_partition(&bad_uri, "tenant-alpha", false).is_err());

        let mut bad_retention = sample_input();
        bad_retention.retention_days = 3;
        assert!(evaluate_f17_partition(&bad_retention, "tenant-alpha", false).is_err());
    }

    #[test]
    fn degraded_mode_wal_fallback() {
        let input = sample_input();
        let normal = evaluate_f17_partition(&input, "tenant-beta", false).expect("normal mode");
        let degraded = evaluate_f17_partition(&input, "tenant-beta", true).expect("degraded mode");

        assert_eq!(degraded.partition_id, normal.partition_id);
        assert_eq!(degraded.shard_index, normal.shard_index);
        assert_eq!(degraded.backup_target, "local_sqlite_wal_checkpoint");
        assert_eq!(degraded.execution_mode, "ses2_local_wal_backup_fallback");
        assert_ne!(
            degraded.backup_manifest_sha256,
            normal.backup_manifest_sha256
        );
        assert_ne!(degraded.state_checksum, normal.state_checksum);
    }
}
