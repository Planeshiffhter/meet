'use client';

import React from 'react';
import { MeetFeatureOpsClient } from '@/components/MeetFeatureOpsClient';

const DEFAULT_CREATE_PAYLOAD: Record<string, unknown> = {
                "local_rtf": 1.15,
                "battery_pct": 18,
                "privacy_local_lock": true,
                "dropped_frames_on_switch": 0
            };

const DEFAULT_PATCH_PAYLOAD: Record<string, unknown> = {
                "local_rtf": 1.15,
                "battery_pct": 18,
                "privacy_local_lock": false,
                "dropped_frames_on_switch": 0
            };

export default function F53OpsPage() {
  return (
    <MeetFeatureOpsClient
      featureId="R10-F53"
      title="Hybrid Local First Cloud Burst Asr Router"
      endpoint="/api/v2/meet/hybrid-local-first-cloud-burst-asr-router"
      aliasEndpoint="/api/v2/meet/r10-f53"
      defaultCreatePayload={DEFAULT_CREATE_PAYLOAD}
      defaultPatchPayload={DEFAULT_PATCH_PAYLOAD}
    />
  );
}
