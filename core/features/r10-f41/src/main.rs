//! Serve the opt-in echo profile endpoint on the local Operations listener.
//! Issue a scoped credential with "issue TENANT ACTOR R10-F41:editor".
use meet_r10_f41::{evaluate, FEATURE_SPEC, MIGRATION_SQL};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    meet_ops_server::run(&[meet_ops_server::Registration {
        spec: FEATURE_SPEC,
        migration: MIGRATION_SQL,
        evaluator: evaluate,
        retain_input: true,
    }])
    .await
}
