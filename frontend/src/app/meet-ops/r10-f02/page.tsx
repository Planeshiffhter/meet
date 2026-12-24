'use client';

import React from 'react';
import { MeetFeatureOpsClient } from '@/components/MeetFeatureOpsClient';

const DEFAULT_CREATE_PAYLOAD: Record<string, unknown> = {
                "vad_threshold": 0.5,
                "max_speakers": 4,
                "frame_energies": [0.1, 0.8, 0.9, 0.2, 0.75],
                "queue_depth": 12
            };

const DEFAULT_PATCH_PAYLOAD: Record<string, unknown> = {
                "vad_threshold": 0.4,
                "max_speakers": 2,
                "frame_energies": [0.6, 0.7],
                "queue_depth": 150
            };

export default function F02OpsPage() {
  return (
    <MeetFeatureOpsClient
      featureId="R10-F02"
      title="Silero Vad Speaker Diarization"
      endpoint="/api/v2/meet/silero-vad-speaker-diarization"
      aliasEndpoint="/api/v2/meet/r10-f02"
      defaultCreatePayload={DEFAULT_CREATE_PAYLOAD}
      defaultPatchPayload={DEFAULT_PATCH_PAYLOAD}
    />
  );
}
