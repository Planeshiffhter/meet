'use client';

import React from 'react';
import { MeetFeatureOpsClient } from '@/components/MeetFeatureOpsClient';

const DEFAULT_CREATE_PAYLOAD: Record<string, unknown> = {
                "eot_latency_ms": 54,
                "prosody_score": 0.86,
                "semantic_completion_prob": 0.92,
                "hesitation_threshold": 0.75
            };

const DEFAULT_PATCH_PAYLOAD: Record<string, unknown> = {
                "eot_latency_ms": 49,
                "prosody_score": 0.55,
                "semantic_completion_prob": 0.62,
                "hesitation_threshold": 0.75
            };

export default function F43OpsPage() {
  return (
    <MeetFeatureOpsClient
      featureId="R10-F43"
      title="Sub 80Ms Semantic Turn Completion Vad"
      endpoint="/api/v2/meet/sub-80ms-semantic-turn-completion-vad"
      aliasEndpoint="/api/v2/meet/r10-f43"
      defaultCreatePayload={DEFAULT_CREATE_PAYLOAD}
      defaultPatchPayload={DEFAULT_PATCH_PAYLOAD}
    />
  );
}
