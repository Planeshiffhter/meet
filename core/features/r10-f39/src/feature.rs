#![allow(dead_code)]
use crate::resilience::sha256_hex;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// Feature R10-F39 — Standalone Desktop Application
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct F39Input {
    pub os_platform: String,
    pub audio_capture_backend: String,
    pub keychain_provider: String,
    pub offline_whisper_ready: bool,
    pub sqlcipher_enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct F39DesktopState {
    pub os_platform: String,
    pub audio_capture_backend: String,
    pub keychain_provider: String,
    pub native_offline_verified: bool,
    pub native_node_digest_sha256: String,
    pub execution_mode: String,
    pub state_checksum: String,
}

pub fn evaluate_f39_standalone_desktop(
    input: &F39Input,
    degraded: bool,
) -> Result<F39DesktopState, String> {
    let os = input.os_platform.trim().to_ascii_lowercase();
    let backend = input.audio_capture_backend.trim().to_ascii_lowercase();
    let keychain = input.keychain_provider.trim().to_ascii_lowercase();

    let expected_pair = match os.as_str() {
        "macos" => ("screencapturekit", "keychain"),
        "windows" => ("wasapi_loopback", "credential_manager"),
        "linux" => ("pipewire", "libsecret"),
        _ => return Err(format!("unsupported desktop os_platform '{os}'")),
    };

    if backend != expected_pair.0 {
        return Err(format!(
            "os '{os}' requires native audio backend '{}', got '{backend}'",
            expected_pair.0
        ));
    }
    if keychain != expected_pair.1 {
        return Err(format!(
            "os '{os}' requires native keychain '{}', got '{keychain}'",
            expected_pair.1
        ));
    }
    if !input.offline_whisper_ready || !input.sqlcipher_enabled {
        return Err(
            "standalone desktop requires offline_whisper_ready=true and sqlcipher_enabled=true"
                .to_string(),
        );
    }

    let execution_mode = if degraded {
        "ses2_local_offline_capture_only".to_string()
    } else {
        "tauri2_native_offline_first_sync".to_string()
    };
    let native_node_digest_sha256 =
        sha256_hex(format!("f39|{os}|{backend}|{keychain}|{execution_mode}").as_bytes());
    let state_checksum =
        sha256_hex(format!("f39_state|{native_node_digest_sha256}|true").as_bytes());

    Ok(F39DesktopState {
        os_platform: os,
        audio_capture_backend: backend,
        keychain_provider: keychain,
        native_offline_verified: true,
        native_node_digest_sha256,
        execution_mode,
        state_checksum,
    })
}

/// Feature R10-F40 — Final Platform Integration (P4: Sonora Voice Cloud Wave 1)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct F40Input {
    pub participating_repos: Vec<String>,
    pub cloudevents_spec: String,
    pub standalone_independence_verified: bool,
    pub pipeline_stages: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct F40PlatformState {
    pub participating_repos: Vec<String>,
    pub stage_count: usize,
    pub standalone_independence_verified: bool,
    pub integration_contract_sha256: String,
    pub execution_mode: String,
    pub state_checksum: String,
}

const REQUIRED_REPOS: &[&str] = &["R02", "R10", "R27"];

pub fn evaluate_f40_platform_integration(
    input: &F40Input,
    degraded: bool,
) -> Result<F40PlatformState, String> {
    if input.cloudevents_spec.trim() != "1.0" {
        return Err("cloudevents_spec must be '1.0'".to_string());
    }
    if !input.standalone_independence_verified {
        return Err("standalone_independence_verified must be true".to_string());
    }
    if input.pipeline_stages.is_empty() {
        return Err("pipeline_stages must be non-empty".to_string());
    }

    let repo_set: BTreeSet<String> = input
        .participating_repos
        .iter()
        .map(|r| r.trim().to_ascii_uppercase())
        .collect();
    for req in REQUIRED_REPOS {
        if !repo_set.contains(*req) {
            return Err(format!("missing required participating repository '{req}'"));
        }
    }

    let participating_repos: Vec<String> = repo_set.into_iter().collect();
    let stage_count = if degraded {
        1
    } else {
        input.pipeline_stages.len()
    };
    let execution_mode = if degraded {
        "ses2_standalone_r10_decoupled".to_string()
    } else {
        "p4_sonora_voice_cloud_wave1_integrated".to_string()
    };

    let integration_contract_sha256 = sha256_hex(
        format!(
            "f40|{}|{}|{}",
            participating_repos.join(","),
            input.pipeline_stages.join("->"),
            execution_mode
        )
        .as_bytes(),
    );
    let state_checksum =
        sha256_hex(format!("f40_state|{integration_contract_sha256}|{stage_count}").as_bytes());

    Ok(F40PlatformState {
        participating_repos,
        stage_count,
        standalone_independence_verified: true,
        integration_contract_sha256,
        execution_mode,
        state_checksum,
    })
}
