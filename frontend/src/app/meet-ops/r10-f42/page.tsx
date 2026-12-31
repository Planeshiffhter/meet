'use client';

import React from 'react';
import { MeetFeatureOpsClient } from '@/components/MeetFeatureOpsClient';

const DEFAULT_CREATE_PAYLOAD: Record<string, unknown> = {
                "speaker_label": "Alice Rivera",
                "consent_opt_in": true,
                "embedding_vector": [0.12, -0.34, 0.56, 0.78, -0.11, 0.22, 0.33, -0.44],
                "der_percent": 4.2
            };

const DEFAULT_PATCH_PAYLOAD: Record<string, unknown> = {
                "speaker_label": "Alice Rivera",
                "consent_opt_in": true,
                "embedding_vector": [0.15, -0.31, 0.52, 0.79, -0.10, 0.25, 0.31, -0.42],
                "der_percent": 3.8
            };

export default function F42OpsPage() {
  return (
    <MeetFeatureOpsClient
      featureId="R10-F42"
      title="Enrolled Voiceprint Cross Meeting Diarization"
      endpoint="/api/v2/meet/enrolled-voiceprint-cross-meeting-diarization"
      aliasEndpoint="/api/v2/meet/r10-f42"
      defaultCreatePayload={DEFAULT_CREATE_PAYLOAD}
      defaultPatchPayload={DEFAULT_PATCH_PAYLOAD}
    />
  );
}
