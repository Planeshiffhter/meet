use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;

const REQUIRED_ROUTES: [&str; 5] = ["/meetings", "/live", "/templates", "/sync", "/settings"];
const MAX_ONBOARDING_SECS: u32 = 120;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct F38Input {
    pub enabled_routes: Vec<String>,
    pub wcag_level: String,
    pub onboarding_secs: u32,
    pub zero_sonora_dependency: bool,
    pub sso_providers: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct F38WebAppState {
    pub route_count: usize,
    pub wcag_compliant: bool,
    pub onboarding_sla_met: bool,
    pub web_manifest_digest_sha256: String,
    pub execution_mode: String,
    pub state_checksum: String,
}

pub fn evaluate_f38_standalone_web(
    input: &F38Input,
    degraded: bool,
) -> Result<F38WebAppState, String> {
    if !input.zero_sonora_dependency {
        return Err("zero_sonora_dependency must be true for standalone web mode".to_string());
    }

    let routes: BTreeSet<&str> = input
        .enabled_routes
        .iter()
        .map(|route| route.trim())
        .filter(|route| !route.is_empty())
        .collect();

    for required in REQUIRED_ROUTES {
        if !routes.contains(required) {
            return Err(format!("missing required standalone route: {}", required));
        }
    }

    let wcag_level = input.wcag_level.trim().to_ascii_uppercase();
    if wcag_level != "AA" && wcag_level != "AAA" {
        return Err(format!(
            "unsupported wcag_level '{}': expected AA or AAA",
            input.wcag_level
        ));
    }

    let sso_providers: BTreeSet<&str> = input
        .sso_providers
        .iter()
        .map(|provider| provider.trim())
        .filter(|provider| !provider.is_empty())
        .collect();

    if sso_providers.is_empty() {
        return Err("sso_providers must contain at least one provider".to_string());
    }

    let route_count = routes.len();
    let wcag_compliant = true;
    let onboarding_sla_met = !degraded && input.onboarding_secs <= MAX_ONBOARDING_SECS;
    let execution_mode = if degraded {
        "ses2_static_core_routes_only"
    } else {
        "l1_standalone_saas_web"
    }
    .to_string();

    let mut manifest_hasher = Sha256::new();
    manifest_hasher.update(b"f38_web_manifest:v1|");
    for route in &routes {
        manifest_hasher.update(b"route=");
        manifest_hasher.update(route.as_bytes());
        manifest_hasher.update(b"|");
    }
    manifest_hasher.update(b"wcag=");
    manifest_hasher.update(wcag_level.as_bytes());
    manifest_hasher.update(b"|zero_sonora=true|");
    for provider in &sso_providers {
        manifest_hasher.update(b"sso=");
        manifest_hasher.update(provider.as_bytes());
        manifest_hasher.update(b"|");
    }
    let web_manifest_digest_sha256 = hex::encode(manifest_hasher.finalize());

    let mut state_hasher = Sha256::new();
    state_hasher.update(b"f38_state:v1|");
    state_hasher.update(route_count.to_string().as_bytes());
    state_hasher.update(b"|");
    state_hasher.update(wcag_compliant.to_string().as_bytes());
    state_hasher.update(b"|");
    state_hasher.update(onboarding_sla_met.to_string().as_bytes());
    state_hasher.update(b"|");
    state_hasher.update(web_manifest_digest_sha256.as_bytes());
    state_hasher.update(b"|");
    state_hasher.update(execution_mode.as_bytes());
    let state_checksum = hex::encode(state_hasher.finalize());

    Ok(F38WebAppState {
        route_count,
        wcag_compliant,
        onboarding_sla_met,
        web_manifest_digest_sha256,
        execution_mode,
        state_checksum,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn valid_input() -> F38Input {
        F38Input {
            enabled_routes: vec![
                "/meetings".to_string(),
                "/live".to_string(),
                "/templates".to_string(),
                "/sync".to_string(),
                "/settings".to_string(),
            ],
            wcag_level: "aa".to_string(),
            onboarding_secs: 90,
            zero_sonora_dependency: true,
            sso_providers: vec!["oidc".to_string(), "saml".to_string()],
        }
    }

    #[test]
    fn valid_standalone_l1_saas_web_manifest_passes() {
        let state = evaluate_f38_standalone_web(&valid_input(), false)
            .expect("valid standalone web manifest should succeed");

        assert_eq!(state.route_count, 5);
        assert!(state.wcag_compliant);
        assert!(state.onboarding_sla_met);
        assert_eq!(state.execution_mode, "l1_standalone_saas_web");
        assert_eq!(state.web_manifest_digest_sha256.len(), 64);
        assert_eq!(state.state_checksum.len(), 64);
    }

    #[test]
    fn missing_required_route_or_sonora_dependency_rejected() {
        let mut missing_route = valid_input();
        missing_route.enabled_routes.pop();
        let route_err = evaluate_f38_standalone_web(&missing_route, false)
            .expect_err("missing required route must be rejected");
        assert!(route_err.contains("/settings"));

        let mut with_sonora = valid_input();
        with_sonora.zero_sonora_dependency = false;
        let sonora_err = evaluate_f38_standalone_web(&with_sonora, false)
            .expect_err("zero_sonora_dependency == false must be rejected");
        assert!(sonora_err.contains("zero_sonora_dependency"));
    }

    #[test]
    fn degraded_mode_falls_back_to_static_core_routes() {
        let state = evaluate_f38_standalone_web(&valid_input(), true)
            .expect("degraded mode should return static core routes state");

        assert_eq!(state.route_count, 5);
        assert!(state.wcag_compliant);
        assert!(!state.onboarding_sla_met);
        assert_eq!(state.execution_mode, "ses2_static_core_routes_only");
        assert_eq!(state.web_manifest_digest_sha256.len(), 64);
        assert_eq!(state.state_checksum.len(), 64);
    }
}
