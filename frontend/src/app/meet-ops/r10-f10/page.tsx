'use client';

import React from 'react';
import { MeetFeatureOpsClient } from '@/components/MeetFeatureOpsClient';

const DEFAULT_CREATE_PAYLOAD: Record<string, unknown> = {
                "prompt_text": "Summarize call for alice@example.com with SSN 123-45-6789",
                "max_cost_per_1k_usd": 0.05,
                "max_latency_ms": 500,
                "strict_dlp_block": false,
                "candidates": [
                    {"model_id": "cloud_sonnet", "cost_per_1k_usd": 0.02, "p99_latency_ms": 300, "quality_score": 0.95, "local_only": false},
                    {"model_id": "local_llama", "cost_per_1k_usd": 0.0, "p99_latency_ms": 180, "quality_score": 0.85, "local_only": true}
                ]
            };

const DEFAULT_PATCH_PAYLOAD: Record<string, unknown> = {
                "prompt_text": "Summarize clean release notes",
                "max_cost_per_1k_usd": 0.05,
                "max_latency_ms": 500,
                "strict_dlp_block": false,
                "candidates": [
                    {"model_id": "cloud_sonnet", "cost_per_1k_usd": 0.02, "p99_latency_ms": 300, "quality_score": 0.95, "local_only": false},
                    {"model_id": "local_llama", "cost_per_1k_usd": 0.0, "p99_latency_ms": 180, "quality_score": 0.85, "local_only": true}
                ]
            };

export default function F10OpsPage() {
  return (
    <MeetFeatureOpsClient
      featureId="R10-F10"
      title="R38 Unified Ai Router Dlp Guardrails"
      endpoint="/api/v2/meet/r38-unified-ai-router-dlp-guardrails"
      aliasEndpoint="/api/v2/meet/r10-f10"
      defaultCreatePayload={DEFAULT_CREATE_PAYLOAD}
      defaultPatchPayload={DEFAULT_PATCH_PAYLOAD}
    />
  );
}
