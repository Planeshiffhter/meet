//! Run the vault on a dedicated database. Issue one key per device with
//! `issue TENANT ACTOR R10-F18:editor:ROOM` and revoke it with `revoke KEY_ID`.
use meet_r10_f18::{evaluate, FEATURE_SPEC, MIGRATION_SQL};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    meet_ops_server::run(&[meet_ops_server::Registration {
        spec: FEATURE_SPEC,
        migration: MIGRATION_SQL,
        evaluator: evaluate,
        retain_input: false,
    }])
    .await
}
