#![allow(dead_code)]
use crate::resilience::sha256_hex;
use hmac::{Hmac, Mac};
use meet_auth_guard::SigningSecret;
use serde::{Deserialize, Serialize};
use sha2::Sha256;

/// Feature R10-F19 — Zero-Friction Importer & Interactive Templates
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct F19Input {
    pub import_source: String,
    pub template_id: String,
    pub imported_meeting_count: u32,
    pub completed_steps: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct F19OnboardingState {
    pub import_source: String,
    pub template_id: String,
    pub stage: String,
    pub completion_percent: u8,
    pub execution_mode: String,
    pub state_checksum: String,
}

const F19_ALLOWED_SOURCES: &[&str] = &[
    "zoom",
    "google_meet",
    "teams",
    "otter",
    "fireflies",
    "markdown",
];

pub fn evaluate_f19_onboarding(
    input: &F19Input,
    degraded: bool,
) -> Result<F19OnboardingState, String> {
    let source = input.import_source.trim().to_ascii_lowercase();
    if !F19_ALLOWED_SOURCES.contains(&source.as_str()) {
        return Err(format!("unsupported import_source '{source}'"));
    }
    if input.template_id.trim().is_empty() {
        return Err("template_id must be non-empty".to_string());
    }

    let required_steps = [
        "connect_source",
        "import_transcripts",
        "bind_template",
        "verify_search",
    ];
    let matched = required_steps
        .iter()
        .filter(|req| input.completed_steps.iter().any(|s| s.trim() == **req))
        .count();
    let completion_percent = ((matched * 100) / required_steps.len()) as u8;

    let stage = match completion_percent {
        100 => "completed",
        50..=99 => "template_applied",
        1..=49 => "imported",
        _ => "pending",
    }
    .to_string();

    let execution_mode = if degraded {
        "ses2_offline_markdown_template_fallback".to_string()
    } else {
        "zero_friction_progressive_onboarding".to_string()
    };

    let state_checksum = sha256_hex(
        format!(
            "f19|{}|{}|{}|{}|{}|{}",
            source,
            input.template_id,
            input.imported_meeting_count,
            stage,
            completion_percent,
            execution_mode
        )
        .as_bytes(),
    );

    Ok(F19OnboardingState {
        import_source: source,
        template_id: input.template_id.clone(),
        stage,
        completion_percent,
        execution_mode,
        state_checksum,
    })
}

/// Feature R10-F20 — Stripe/Usage Metering & Self-Serve Billing
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct F20Input {
    pub plan_tier: String,
    pub billing_window_id: String,
    pub audio_minutes_used: u64,
    pub ai_tokens_used: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct F20BillingState {
    pub plan_tier: String,
    pub billing_window_id: String,
    pub included_audio_minutes: u64,
    pub remaining_audio_minutes: u64,
    pub overage_cents: u64,
    pub entitlement_active: bool,
    pub metering_signature_hmac_sha256: String,
    pub execution_mode: String,
    pub state_checksum: String,
}

pub fn evaluate_f20_billing(
    input: &F20Input,
    tenant_id: &str,
    signing_secret: &SigningSecret,
    degraded: bool,
) -> Result<F20BillingState, String> {
    let tier = input.plan_tier.trim().to_ascii_lowercase();
    let (included_minutes, overage_cents_per_min): (u64, u64) = match tier.as_str() {
        "free" => (300, 0),
        "pro" => (3_000, 2),
        "team" => (15_000, 1),
        "enterprise" => (100_000, 1),
        _ => return Err(format!("unsupported plan_tier '{tier}'")),
    };
    if input.billing_window_id.trim().is_empty() {
        return Err("billing_window_id must be non-empty".to_string());
    }

    let remaining_audio_minutes = included_minutes.saturating_sub(input.audio_minutes_used);
    let overage_minutes = input.audio_minutes_used.saturating_sub(included_minutes);
    let overage_cents = overage_minutes.saturating_mul(overage_cents_per_min);

    // Free tier hard-caps when minutes exhausted (unless degraded grace-period fallback is active)
    let entitlement_active = if tier == "free" && overage_minutes > 0 {
        degraded
    } else {
        true
    };

    let execution_mode = if degraded {
        "ses2_cached_entitlement_grace_fallback".to_string()
    } else {
        "stripe_windowed_usage_metering".to_string()
    };

    let mut mac = Hmac::<Sha256>::new_from_slice(signing_secret.as_bytes())
        .map_err(|_| "failed to initialize HMAC-SHA256".to_string())?;
    mac.update(
        format!(
            "{tenant_id}|{tier}|{}|{}|{}|{}",
            input.billing_window_id, input.audio_minutes_used, input.ai_tokens_used, overage_cents
        )
        .as_bytes(),
    );
    let metering_signature_hmac_sha256 = hex::encode(mac.finalize().into_bytes());

    let state_checksum = sha256_hex(
        format!(
            "f20|{}|{}|{}|{}|{}",
            tier, input.billing_window_id, overage_cents, entitlement_active, execution_mode
        )
        .as_bytes(),
    );

    Ok(F20BillingState {
        plan_tier: tier,
        billing_window_id: input.billing_window_id.clone(),
        included_audio_minutes: included_minutes,
        remaining_audio_minutes,
        overage_cents,
        entitlement_active,
        metering_signature_hmac_sha256,
        execution_mode,
        state_checksum,
    })
}
