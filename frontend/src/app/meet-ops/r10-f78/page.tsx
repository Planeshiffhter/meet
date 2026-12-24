'use client';

import React from 'react';
import { MeetFeatureOpsClient } from '@/components/MeetFeatureOpsClient';

const DEFAULT_CREATE_PAYLOAD: Record<string, unknown> = {
                "local_hardware_probe": true,
                "gpu_vram_gb": 12.0,
                "npu_tops": 0.0,
                "system_ram_gb": 32.0,
                "thermal_throttled": false,
                "calibration_duration_ms": 1400
            };

const DEFAULT_PATCH_PAYLOAD: Record<string, unknown> = {
                "local_hardware_probe": true,
                "gpu_vram_gb": 12.0,
                "npu_tops": 0.0,
                "system_ram_gb": 32.0,
                "thermal_throttled": true,
                "calibration_duration_ms": 1100
            };

export default function F78OpsPage() {
  return (
    <MeetFeatureOpsClient
      featureId="R10-F78"
      title="Self Calibrating Hardware Asr Auto Tuner"
      endpoint="/api/v2/meet/self-calibrating-hardware-asr-auto-tuner"
      aliasEndpoint="/api/v2/meet/r10-f78"
      defaultCreatePayload={DEFAULT_CREATE_PAYLOAD}
      defaultPatchPayload={DEFAULT_PATCH_PAYLOAD}
    />
  );
}
