'use client';

import React from 'react';
import { MeetFeatureOpsClient } from '@/components/MeetFeatureOpsClient';

const DEFAULT_CREATE_PAYLOAD: Record<string, unknown> = {
                "capture_backend": "coreaudio",
                "sample_rate_hz": 48000,
                "channels": 2,
                "pipeline_edges": [["mic", "mixer"], ["mixer", "encoder"]],
                "fallback_on_pool_degrade": true
            };

const DEFAULT_PATCH_PAYLOAD: Record<string, unknown> = {
                "capture_backend": "pipewire",
                "sample_rate_hz": 16000,
                "channels": 1,
                "pipeline_edges": [["mic", "encoder"]],
                "fallback_on_pool_degrade": true
            };

export default function F01OpsPage() {
  return (
    <MeetFeatureOpsClient
      featureId="R10-F01"
      title="Zero Bot System Mic Audio Capture"
      endpoint="/api/v2/meet/zero-bot-system-mic-audio-capture"
      aliasEndpoint="/api/v2/meet/r10-f01"
      defaultCreatePayload={DEFAULT_CREATE_PAYLOAD}
      defaultPatchPayload={DEFAULT_PATCH_PAYLOAD}
    />
  );
}
