//! Feature R10-F33: Full i18n, RTL & Regional Compliance Pack.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

const MAX_GZIP_BUNDLE_BYTES: u32 = 15_360;
const SUPPORTED_REGIONS: [&str; 5] = ["GDPR", "CCPA", "DPDP", "LGPD", "APPI"];
const RTL_PREFIXES: [&str; 4] = ["ar", "he", "fa", "ur"];
const MODE_PRIMARY: &str = "icu_compile_time_bundle";
const MODE_DEGRADED: &str = "ses2_en_us_core_fallback";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct F33Input {
    pub locale: String,
    pub region_compliance: String,
    pub gzip_bundle_bytes: u32,
    pub icu_overrides: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct F33I18nState {
    pub locale: String,
    pub text_direction: String,
    pub region_compliance: String,
    pub bundle_sla_met: bool,
    pub override_count: usize,
    pub execution_mode: String,
    pub state_checksum: String,
}

pub fn evaluate_f33_i18n_pack(input: &F33Input, degraded: bool) -> Result<F33I18nState, String> {
    if input.locale.is_empty()
        || !input
            .locale
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
    {
        return Err(
            "invalid locale: must be non-empty and contain only ASCII alphanumeric characters or '-'"
                .to_string(),
        );
    }

    let region_compliance = input.region_compliance.to_ascii_uppercase();
    if !SUPPORTED_REGIONS.contains(&region_compliance.as_str()) {
        return Err(format!(
            "unsupported region_compliance '{}': expected one of {}",
            input.region_compliance,
            SUPPORTED_REGIONS.join(", ")
        ));
    }

    if input.gzip_bundle_bytes == 0 {
        return Err("invalid gzip_bundle_bytes: must be greater than 0".to_string());
    }

    let lower_locale = input.locale.to_ascii_lowercase();
    let text_direction = if RTL_PREFIXES
        .iter()
        .any(|prefix| lower_locale.starts_with(prefix))
    {
        "rtl"
    } else {
        "ltr"
    };

    let bundle_sla_met = !degraded && input.gzip_bundle_bytes <= MAX_GZIP_BUNDLE_BYTES;
    let execution_mode = if degraded {
        MODE_DEGRADED
    } else {
        MODE_PRIMARY
    };

    let mut hasher = Sha256::new();
    hasher.update(input.locale.as_bytes());
    hasher.update(b"\x00");
    hasher.update(text_direction.as_bytes());
    hasher.update(b"\x00");
    hasher.update(region_compliance.as_bytes());
    hasher.update(b"\x00");
    hasher.update(input.gzip_bundle_bytes.to_le_bytes());
    hasher.update(b"\x00");
    hasher.update(execution_mode.as_bytes());
    for (key, value) in &input.icu_overrides {
        hasher.update(b"\x00");
        hasher.update(key.as_bytes());
        hasher.update(b"\x1f");
        hasher.update(value.as_bytes());
    }
    let state_checksum = hex::encode(hasher.finalize());

    Ok(F33I18nState {
        locale: input.locale.clone(),
        text_direction: text_direction.to_string(),
        region_compliance,
        bundle_sla_met,
        override_count: input.icu_overrides.len(),
        execution_mode: execution_mode.to_string(),
        state_checksum,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arabic_locale_resolves_rtl_with_sla_met() {
        let mut overrides = BTreeMap::new();
        overrides.insert("greeting".to_string(), "مرحبا".to_string());
        overrides.insert("app.name".to_string(), "Meet".to_string());

        let input = F33Input {
            locale: "ar-SA".to_string(),
            region_compliance: "dpdp".to_string(),
            gzip_bundle_bytes: 15_360,
            icu_overrides: overrides,
        };

        let state = evaluate_f33_i18n_pack(&input, false).expect("valid ar-SA input");
        assert_eq!(state.locale, "ar-SA");
        assert_eq!(state.text_direction, "rtl");
        assert_eq!(state.region_compliance, "DPDP");
        assert!(state.bundle_sla_met);
        assert_eq!(state.override_count, 2);
        assert_eq!(state.execution_mode, "icu_compile_time_bundle");
        assert_eq!(state.state_checksum.len(), 64);

        let gdpr_input = F33Input {
            region_compliance: "GDPR".to_string(),
            ..input
        };
        let gdpr_state =
            evaluate_f33_i18n_pack(&gdpr_input, false).expect("valid GDPR ar-SA input");
        assert_eq!(gdpr_state.text_direction, "rtl");
        assert_eq!(gdpr_state.region_compliance, "GDPR");
        assert!(gdpr_state.bundle_sla_met);
    }

    #[test]
    fn unsupported_compliance_regime_is_rejected() {
        let input = F33Input {
            locale: "en-US".to_string(),
            region_compliance: "UNKNOWN".to_string(),
            gzip_bundle_bytes: 8_192,
            icu_overrides: BTreeMap::new(),
        };

        let err = evaluate_f33_i18n_pack(&input, false)
            .expect_err("unsupported compliance regime must fail");
        assert!(err.contains("unsupported region_compliance"));
    }

    #[test]
    fn degraded_mode_uses_core_fallback() {
        let input = F33Input {
            locale: "fr-FR".to_string(),
            region_compliance: "gdpr".to_string(),
            gzip_bundle_bytes: 10_240,
            icu_overrides: BTreeMap::new(),
        };

        let state = evaluate_f33_i18n_pack(&input, true).expect("degraded mode should succeed");
        assert_eq!(state.text_direction, "ltr");
        assert_eq!(state.region_compliance, "GDPR");
        assert!(!state.bundle_sla_met);
        assert_eq!(state.execution_mode, "ses2_en_us_core_fallback");
        assert_eq!(state.state_checksum.len(), 64);
    }
}
