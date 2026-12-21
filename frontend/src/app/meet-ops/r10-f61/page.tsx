'use client';

import React from 'react';
import { MeetFeatureOpsClient } from '@/components/MeetFeatureOpsClient';

const DEFAULT_CREATE_PAYLOAD: Record<string, unknown> = {
                "accent_region": "en-IN",
                "zero_user_audio_training": true,
                "baseline_wer_pct": 18.0,
                "adapted_wer_pct": 10.8,
                "hot_loaded_ram": true
            };

const DEFAULT_PATCH_PAYLOAD: Record<string, unknown> = {
                "accent_region": "en-NG",
                "zero_user_audio_training": true,
                "baseline_wer_pct": 20.0,
                "adapted_wer_pct": 12.0,
                "hot_loaded_ram": true
            };

export default function F61OpsPage() {
  return (
    <MeetFeatureOpsClient
      featureId="R10-F61"
      title="Accent Robust Low Resource Lora Adapters"
      endpoint="/api/v2/meet/accent-robust-low-resource-lora-adapters"
      aliasEndpoint="/api/v2/meet/r10-f61"
      defaultCreatePayload={DEFAULT_CREATE_PAYLOAD}
      defaultPatchPayload={DEFAULT_PATCH_PAYLOAD}
    />
  );
}
