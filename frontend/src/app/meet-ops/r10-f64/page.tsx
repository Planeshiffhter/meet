'use client';

import React from 'react';
import { MeetFeatureOpsClient } from '@/components/MeetFeatureOpsClient';

const DEFAULT_CREATE_PAYLOAD: Record<string, unknown> = {
                "local_inference": true,
                "f1_score_pct": 91.2,
                "detected_events": [
                    { "cue_class": "laughter", "timestamp_ms": 4200, "confidence": 0.93 },
                    { "cue_class": "sigh", "timestamp_ms": 9800, "confidence": 0.61 }
                ]
            };

const DEFAULT_PATCH_PAYLOAD: Record<string, unknown> = {
                "local_inference": true,
                "f1_score_pct": 92.0,
                "detected_events": [
                    { "cue_class": "applause", "timestamp_ms": 15200, "confidence": 0.89 }
                ]
            };

export default function F64OpsPage() {
  return (
    <MeetFeatureOpsClient
      featureId="R10-F64"
      title="Non Speech Acoustic Event Tagging"
      endpoint="/api/v2/meet/non-speech-acoustic-event-tagging"
      aliasEndpoint="/api/v2/meet/r10-f64"
      defaultCreatePayload={DEFAULT_CREATE_PAYLOAD}
      defaultPatchPayload={DEFAULT_PATCH_PAYLOAD}
    />
  );
}
