'use client';

import React from 'react';
import { MeetFeatureOpsClient } from '@/components/MeetFeatureOpsClient';

const DEFAULT_CREATE_PAYLOAD: Record<string, unknown> = {
                "dual_channel_lock": true,
                "word_count": 300,
                "speaking_duration_secs": 120.0,
                "pause_count": 6,
                "interruption_count": 2,
                "filler_word_count": 4,
                "extraction_latency_ms": 2.2,
                "wpm_error_margin": 1.4
            };

const DEFAULT_PATCH_PAYLOAD: Record<string, unknown> = {
                "dual_channel_lock": true,
                "word_count": 360,
                "speaking_duration_secs": 120.0,
                "pause_count": 5,
                "interruption_count": 1,
                "filler_word_count": 3,
                "extraction_latency_ms": 1.9,
                "wpm_error_margin": 1.1
            };

export default function F76OpsPage() {
  return (
    <MeetFeatureOpsClient
      featureId="R10-F76"
      title="Interruption Pace Filler Cadence Telemetry"
      endpoint="/api/v2/meet/interruption-pace-filler-cadence-telemetry"
      aliasEndpoint="/api/v2/meet/r10-f76"
      defaultCreatePayload={DEFAULT_CREATE_PAYLOAD}
      defaultPatchPayload={DEFAULT_PATCH_PAYLOAD}
    />
  );
}
