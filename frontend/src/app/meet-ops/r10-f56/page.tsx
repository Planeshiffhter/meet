'use client';

import React from 'react';
import { MeetFeatureOpsClient } from '@/components/MeetFeatureOpsClient';

const DEFAULT_CREATE_PAYLOAD: Record<string, unknown> = {
                "rep_talk_ratio_pct": 42.5,
                "cue_latency_ms": 680,
                "cards_emitted_last_min": 0,
                "private_local_hud": true,
                "detected_objection": "pricing"
            };

const DEFAULT_PATCH_PAYLOAD: Record<string, unknown> = {
                "rep_talk_ratio_pct": 45.0,
                "cue_latency_ms": 720,
                "cards_emitted_last_min": 1,
                "private_local_hud": true,
                "detected_objection": "pricing"
            };

export default function F56OpsPage() {
  return (
    <MeetFeatureOpsClient
      featureId="R10-F56"
      title="Live Objection Talk Ratio Coaching Hud"
      endpoint="/api/v2/meet/live-objection-talk-ratio-coaching-hud"
      aliasEndpoint="/api/v2/meet/r10-f56"
      defaultCreatePayload={DEFAULT_CREATE_PAYLOAD}
      defaultPatchPayload={DEFAULT_PATCH_PAYLOAD}
    />
  );
}
