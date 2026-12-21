'use client';

import React from 'react';
import { MeetFeatureOpsClient } from '@/components/MeetFeatureOpsClient';

const DEFAULT_CREATE_PAYLOAD: Record<string, unknown> = {
                "sample_rate_hz": 48000,
                "erle_db": 31.5,
                "frame_latency_ms": 6.2,
                "clock_drift_ppm": 25,
                "double_talk_guard_enabled": true
            };

const DEFAULT_PATCH_PAYLOAD: Record<string, unknown> = {
                "sample_rate_hz": 16000,
                "erle_db": 29.8,
                "frame_latency_ms": 5.5,
                "clock_drift_ppm": -10,
                "double_talk_guard_enabled": true
            };

export default function F41OpsPage() {
  return (
    <MeetFeatureOpsClient
      featureId="R10-F41"
      title="Neural Full Duplex Aec Double Talk Guard"
      endpoint="/api/v2/meet/neural-full-duplex-aec-double-talk-guard"
      aliasEndpoint="/api/v2/meet/r10-f41"
      defaultCreatePayload={DEFAULT_CREATE_PAYLOAD}
      defaultPatchPayload={DEFAULT_PATCH_PAYLOAD}
    />
  );
}
