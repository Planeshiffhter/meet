'use client';

import React from 'react';
import { MeetFeatureOpsClient } from '@/components/MeetFeatureOpsClient';

const DEFAULT_CREATE_PAYLOAD: Record<string, unknown> = {
                "transcript_text": "Contact alice@corp.io with SSN 123-45-6789 and card 4111-2222-3333-4444",
                "sliding_window_secs": 3,
                "on_device_only": true,
                "recall_pct": 99.6
            };

const DEFAULT_PATCH_PAYLOAD: Record<string, unknown> = {
                "transcript_text": "Follow up with bob@corp.io regarding account 987-65-4321",
                "sliding_window_secs": 3,
                "on_device_only": true,
                "recall_pct": 99.8
            };

export default function F47OpsPage() {
  return (
    <MeetFeatureOpsClient
      featureId="R10-F47"
      title="Zero Cloud On Device Pii Audio Text Redactor"
      endpoint="/api/v2/meet/zero-cloud-on-device-pii-audio-text-redactor"
      aliasEndpoint="/api/v2/meet/r10-f47"
      defaultCreatePayload={DEFAULT_CREATE_PAYLOAD}
      defaultPatchPayload={DEFAULT_PATCH_PAYLOAD}
    />
  );
}
