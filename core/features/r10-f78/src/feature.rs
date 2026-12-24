use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct F78Input {
    pub local_hardware_probe: bool,
    pub gpu_vram_gb: f64,
    pub npu_tops: f64,
    pub system_ram_gb: f64,
    pub thermal_throttled: bool,
    pub calibration_duration_ms: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct F78HwAutotunerState {
    pub selected_model: String,
    pub quantization: String,
    pub accelerator_backend: String,
    pub thermal_downshifted: bool,
    pub calibration_sla_met: bool,
    pub execution_mode: String,
    pub state_checksum: String,
}

pub fn evaluate_f78_hw_autotuner(
    input: &F78Input,
    degraded: bool,
) -> Result<F78HwAutotunerState, String> {
    if !input.local_hardware_probe {
        return Err("local_hardware_probe invariant required for hardware autotuning".to_string());
    }

    if !input.gpu_vram_gb.is_finite() || input.gpu_vram_gb < 0.0 {
        return Err("gpu_vram_gb must be finite and non-negative".to_string());
    }

    if !input.npu_tops.is_finite() || input.npu_tops < 0.0 {
        return Err("npu_tops must be finite and non-negative".to_string());
    }

    if !input.system_ram_gb.is_finite() || input.system_ram_gb < 0.0 {
        return Err("system_ram_gb must be finite and non-negative".to_string());
    }

    if input.system_ram_gb < 2.0 {
        return Err("system_ram_gb must be at least 2.0 GB".to_string());
    }

    let (selected_model, quantization, accelerator_backend, thermal_downshifted) =
        if degraded || input.thermal_throttled {
            (
                "moonshine-tiny",
                "int4",
                "cpu_throttled",
                input.thermal_throttled,
            )
        } else if input.gpu_vram_gb >= 8.0 {
            ("whisper-large-v3-turbo", "fp16", "gpu", false)
        } else if input.npu_tops >= 20.0 {
            ("parakeet-tdt-0.6b-v2", "int8", "npu", false)
        } else if input.system_ram_gb >= 8.0 {
            ("moonshine-base", "int8", "cpu", false)
        } else {
            ("moonshine-tiny", "int4", "cpu", false)
        };

    let calibration_sla_met = !degraded && input.calibration_duration_ms < 3000;

    let execution_mode = if degraded {
        "safe_cpu_fallback_autotuner"
    } else if input.thermal_throttled {
        "thermal_downshift_autotuner"
    } else {
        "startup_microbench_autotuner"
    }
    .to_string();

    let canonical = format!(
        "f78|probe={}|vram={:.4}|npu={:.4}|ram={:.4}|throttled={}|cal_ms={}|degraded={}|model={}|quant={}|backend={}|downshifted={}|sla={}|mode={}",
        input.local_hardware_probe,
        input.gpu_vram_gb,
        input.npu_tops,
        input.system_ram_gb,
        input.thermal_throttled,
        input.calibration_duration_ms,
        degraded,
        selected_model,
        quantization,
        accelerator_backend,
        thermal_downshifted,
        calibration_sla_met,
        execution_mode
    );

    let mut hasher = Sha256::new();
    hasher.update(canonical.as_bytes());
    let state_checksum = hex::encode(hasher.finalize());

    Ok(F78HwAutotunerState {
        selected_model: selected_model.to_string(),
        quantization: quantization.to_string(),
        accelerator_backend: accelerator_backend.to_string(),
        thermal_downshifted,
        calibration_sla_met,
        execution_mode,
        state_checksum,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gpu_8gb_plus_selection_within_sla() {
        let input = F78Input {
            local_hardware_probe: true,
            gpu_vram_gb: 8.0,
            npu_tops: 0.0,
            system_ram_gb: 16.0,
            thermal_throttled: false,
            calibration_duration_ms: 1450,
        };

        let state = evaluate_f78_hw_autotuner(&input, false).expect("valid gpu input");
        assert_eq!(state.selected_model, "whisper-large-v3-turbo");
        assert_eq!(state.quantization, "fp16");
        assert_eq!(state.accelerator_backend, "gpu");
        assert!(!state.thermal_downshifted);
        assert!(state.calibration_sla_met);
        assert_eq!(state.execution_mode, "startup_microbench_autotuner");
        assert_eq!(state.state_checksum.len(), 64);

        let state_repeat = evaluate_f78_hw_autotuner(&input, false).expect("deterministic repeat");
        assert_eq!(state, state_repeat);
    }

    #[test]
    fn npu_selection_when_gpu_insufficient() {
        let input = F78Input {
            local_hardware_probe: true,
            gpu_vram_gb: 4.0,
            npu_tops: 20.0,
            system_ram_gb: 16.0,
            thermal_throttled: false,
            calibration_duration_ms: 2999,
        };

        let state = evaluate_f78_hw_autotuner(&input, false).expect("valid npu input");
        assert_eq!(state.selected_model, "parakeet-tdt-0.6b-v2");
        assert_eq!(state.quantization, "int8");
        assert_eq!(state.accelerator_backend, "npu");
        assert!(!state.thermal_downshifted);
        assert!(state.calibration_sla_met);
        assert_eq!(state.execution_mode, "startup_microbench_autotuner");
    }

    #[test]
    fn thermal_throttle_dynamic_downshift() {
        let input = F78Input {
            local_hardware_probe: true,
            gpu_vram_gb: 24.0,
            npu_tops: 45.0,
            system_ram_gb: 64.0,
            thermal_throttled: true,
            calibration_duration_ms: 1200,
        };

        let state = evaluate_f78_hw_autotuner(&input, false).expect("valid throttled input");
        assert_eq!(state.selected_model, "moonshine-tiny");
        assert_eq!(state.quantization, "int4");
        assert_eq!(state.accelerator_backend, "cpu_throttled");
        assert!(state.thermal_downshifted);
        assert!(state.calibration_sla_met);
        assert_eq!(state.execution_mode, "thermal_downshift_autotuner");
    }

    #[test]
    fn fail_closed_missing_local_hardware_probe() {
        let input = F78Input {
            local_hardware_probe: false,
            gpu_vram_gb: 12.0,
            npu_tops: 30.0,
            system_ram_gb: 32.0,
            thermal_throttled: false,
            calibration_duration_ms: 500,
        };

        let err = evaluate_f78_hw_autotuner(&input, false).expect_err("must fail closed");
        assert!(err.contains("local_hardware_probe"));
    }

    #[test]
    fn cpu_tiers_and_degraded_and_sla_boundary() {
        let cpu_base_input = F78Input {
            local_hardware_probe: true,
            gpu_vram_gb: 2.0,
            npu_tops: 10.0,
            system_ram_gb: 8.0,
            thermal_throttled: false,
            calibration_duration_ms: 3000,
        };
        let base_state =
            evaluate_f78_hw_autotuner(&cpu_base_input, false).expect("valid cpu base input");
        assert_eq!(base_state.selected_model, "moonshine-base");
        assert_eq!(base_state.quantization, "int8");
        assert_eq!(base_state.accelerator_backend, "cpu");
        assert!(!base_state.calibration_sla_met);

        let cpu_tiny_input = F78Input {
            system_ram_gb: 4.0,
            calibration_duration_ms: 800,
            ..cpu_base_input.clone()
        };
        let tiny_state =
            evaluate_f78_hw_autotuner(&cpu_tiny_input, false).expect("valid cpu tiny input");
        assert_eq!(tiny_state.selected_model, "moonshine-tiny");
        assert_eq!(tiny_state.quantization, "int4");
        assert_eq!(tiny_state.accelerator_backend, "cpu");
        assert!(tiny_state.calibration_sla_met);

        let degraded_state =
            evaluate_f78_hw_autotuner(&cpu_base_input, true).expect("valid degraded input");
        assert_eq!(degraded_state.selected_model, "moonshine-tiny");
        assert_eq!(degraded_state.quantization, "int4");
        assert_eq!(degraded_state.accelerator_backend, "cpu_throttled");
        assert!(!degraded_state.thermal_downshifted);
        assert!(!degraded_state.calibration_sla_met);
        assert_eq!(degraded_state.execution_mode, "safe_cpu_fallback_autotuner");
    }

    #[test]
    fn fail_closed_invalid_numeric_inputs() {
        let base = F78Input {
            local_hardware_probe: true,
            gpu_vram_gb: 4.0,
            npu_tops: 0.0,
            system_ram_gb: 8.0,
            thermal_throttled: false,
            calibration_duration_ms: 1000,
        };

        assert!(evaluate_f78_hw_autotuner(
            &F78Input {
                gpu_vram_gb: f64::NAN,
                ..base.clone()
            },
            false
        )
        .is_err());

        assert!(evaluate_f78_hw_autotuner(
            &F78Input {
                npu_tops: -1.0,
                ..base.clone()
            },
            false
        )
        .is_err());

        assert!(evaluate_f78_hw_autotuner(
            &F78Input {
                system_ram_gb: f64::INFINITY,
                ..base.clone()
            },
            false
        )
        .is_err());

        assert!(evaluate_f78_hw_autotuner(
            &F78Input {
                system_ram_gb: 1.9,
                ..base
            },
            false
        )
        .is_err());
    }
}
