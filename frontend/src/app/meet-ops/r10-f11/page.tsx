'use client';

import React from 'react';
import { MeetFeatureOpsClient } from '@/components/MeetFeatureOpsClient';

const DEFAULT_CREATE_PAYLOAD: Record<string, unknown> = {
                "service_name": "meet-audio-core",
                "latency_threshold_ms": 200,
                "cost_anomaly_usd": 0.5,
                "head_sample_rate": 0.25,
                "spans": [
                    {"span_id": "sp-err", "latency_ms": 50, "is_error": true, "cost_usd": 0.01},
                    {"span_id": "sp-slow", "latency_ms": 350, "is_error": false, "cost_usd": 0.02},
                    {"span_id": "sp-ok", "latency_ms": 20, "is_error": false, "cost_usd": 0.005}
                ]
            };

const DEFAULT_PATCH_PAYLOAD: Record<string, unknown> = {
                "service_name": "meet-audio-core",
                "latency_threshold_ms": 150,
                "cost_anomaly_usd": 0.4,
                "head_sample_rate": 0.5,
                "spans": [
                    {"span_id": "sp-ok", "latency_ms": 25, "is_error": false, "cost_usd": 0.01}
                ]
            };

export default function F11OpsPage() {
  return (
    <MeetFeatureOpsClient
      featureId="R10-F11"
      title="R07 Telemetry Error Usage Metering Hook"
      endpoint="/api/v2/meet/r07-telemetry-error-usage-metering-hook"
      aliasEndpoint="/api/v2/meet/r10-f11"
      defaultCreatePayload={DEFAULT_CREATE_PAYLOAD}
      defaultPatchPayload={DEFAULT_PATCH_PAYLOAD}
    />
  );
}
