//! Feature R10-F36 — Active-Active Multi-Region Geo-Replication.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;

const ALLOWED_REGIONS: &[&str] = &[
    "us-east-1",
    "us-west-2",
    "eu-central-1",
    "eu-west-1",
    "ap-south-1",
    "ap-northeast-1",
];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct F36Input {
    pub home_region: String,
    pub replica_regions: Vec<String>,
    pub edge_ttfb_ms: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct F36GeoState {
    pub home_region: String,
    pub active_regions: Vec<String>,
    pub ttfb_sla_met: bool,
    pub routing_table_digest_sha256: String,
    pub execution_mode: String,
    pub state_checksum: String,
}

fn is_allowed_region(region: &str) -> bool {
    ALLOWED_REGIONS.contains(&region)
}

fn sha256_hex(payload: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(payload.as_bytes());
    hex::encode(hasher.finalize())
}

pub fn evaluate_f36_geo_replication(
    input: &F36Input,
    tenant_id: &str,
    degraded: bool,
) -> Result<F36GeoState, String> {
    if !is_allowed_region(&input.home_region) {
        return Err(format!("invalid home_region: {}", input.home_region));
    }

    if input.replica_regions.is_empty() {
        return Err("replica_regions must not be empty".to_string());
    }

    for replica in &input.replica_regions {
        if !is_allowed_region(replica) {
            return Err(format!("invalid replica_region: {replica}"));
        }
        if replica == &input.home_region {
            return Err(format!(
                "replica_region must not equal home_region: {replica}"
            ));
        }
    }

    let active_regions: Vec<String> = if degraded {
        vec![input.home_region.clone()]
    } else {
        let mut set = BTreeSet::new();
        set.insert(input.home_region.clone());
        for replica in &input.replica_regions {
            set.insert(replica.clone());
        }
        set.into_iter().collect()
    };

    let ttfb_sla_met = !degraded && input.edge_ttfb_ms < 80;
    let execution_mode = if degraded {
        "ses2_home_region_single_primary".to_string()
    } else {
        "active_active_geodns_mesh".to_string()
    };

    let routing_payload = format!(
        "tenant={tenant_id}|home={}|active={}|mode={execution_mode}",
        input.home_region,
        active_regions.join(",")
    );
    let routing_table_digest_sha256 = sha256_hex(&routing_payload);

    let state_payload = format!(
        "tenant={tenant_id}|home={}|active={}|ttfb_ms={}|sla_met={ttfb_sla_met}|mode={execution_mode}|routing={routing_table_digest_sha256}",
        input.home_region,
        active_regions.join(","),
        input.edge_ttfb_ms
    );
    let state_checksum = sha256_hex(&state_payload);

    Ok(F36GeoState {
        home_region: input.home_region.clone(),
        active_regions,
        ttfb_sla_met,
        routing_table_digest_sha256,
        execution_mode,
        state_checksum,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn active_active_mesh_meets_ttfb_sla() {
        let input = F36Input {
            home_region: "us-east-1".to_string(),
            replica_regions: vec![
                "eu-central-1".to_string(),
                "ap-south-1".to_string(),
                "eu-central-1".to_string(),
            ],
            edge_ttfb_ms: 42,
        };

        let state = evaluate_f36_geo_replication(&input, "tenant-alpha", false)
            .expect("valid input should succeed");

        assert_eq!(state.home_region, "us-east-1");
        assert_eq!(
            state.active_regions,
            vec!["ap-south-1", "eu-central-1", "us-east-1"]
        );
        assert!(state.ttfb_sla_met);
        assert_eq!(state.execution_mode, "active_active_geodns_mesh");
        assert_eq!(state.routing_table_digest_sha256.len(), 64);
        assert_eq!(state.state_checksum.len(), 64);
    }

    #[test]
    fn rejects_invalid_region_or_duplicate_home_replica() {
        let bad_home = F36Input {
            home_region: "mars-west-1".to_string(),
            replica_regions: vec!["eu-west-1".to_string()],
            edge_ttfb_ms: 30,
        };
        assert!(evaluate_f36_geo_replication(&bad_home, "tenant-beta", false).is_err());

        let bad_replica = F36Input {
            home_region: "us-east-1".to_string(),
            replica_regions: vec!["unknown-1".to_string()],
            edge_ttfb_ms: 30,
        };
        assert!(evaluate_f36_geo_replication(&bad_replica, "tenant-beta", false).is_err());

        let empty_replicas = F36Input {
            home_region: "us-east-1".to_string(),
            replica_regions: Vec::new(),
            edge_ttfb_ms: 30,
        };
        assert!(evaluate_f36_geo_replication(&empty_replicas, "tenant-beta", false).is_err());

        let home_as_replica = F36Input {
            home_region: "ap-northeast-1".to_string(),
            replica_regions: vec!["us-west-2".to_string(), "ap-northeast-1".to_string()],
            edge_ttfb_ms: 30,
        };
        assert!(evaluate_f36_geo_replication(&home_as_replica, "tenant-beta", false).is_err());
    }

    #[test]
    fn degraded_mode_falls_back_to_home_region_single_primary() {
        let input = F36Input {
            home_region: "eu-west-1".to_string(),
            replica_regions: vec!["us-west-2".to_string(), "ap-south-1".to_string()],
            edge_ttfb_ms: 25,
        };

        let state = evaluate_f36_geo_replication(&input, "tenant-gamma", true)
            .expect("degraded fallback should succeed");

        assert_eq!(state.home_region, "eu-west-1");
        assert_eq!(state.active_regions, vec!["eu-west-1"]);
        assert!(!state.ttfb_sla_met);
        assert_eq!(state.execution_mode, "ses2_home_region_single_primary");
        assert_eq!(state.routing_table_digest_sha256.len(), 64);
        assert_eq!(state.state_checksum.len(), 64);
    }
}
