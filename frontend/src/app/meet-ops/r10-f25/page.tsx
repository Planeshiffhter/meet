'use client';

import React from 'react';
import { MeetFeatureOpsClient } from '@/components/MeetFeatureOpsClient';

const DEFAULT_CREATE_PAYLOAD: Record<string, unknown> = {
                "flag_key": "live_diarization_v2",
                "subject_id": "user-42",
                "rollout_percentage": 100,
                "kill_switch": false
            };

const DEFAULT_PATCH_PAYLOAD: Record<string, unknown> = {
                "flag_key": "live_diarization_v2",
                "subject_id": "user-42",
                "rollout_percentage": 100,
                "kill_switch": true
            };

export default function F25OpsPage() {
  return (
    <MeetFeatureOpsClient
      featureId="R10-F25"
      title="R16 Feature Flags Controlled Rollout Sdk"
      endpoint="/api/v2/meet/r16-feature-flags-controlled-rollout-sdk"
      aliasEndpoint="/api/v2/meet/r10-f25"
      defaultCreatePayload={DEFAULT_CREATE_PAYLOAD}
      defaultPatchPayload={DEFAULT_PATCH_PAYLOAD}
    />
  );
}
