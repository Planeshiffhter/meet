'use client';

import React from 'react';
import { MeetFeatureOpsClient } from '@/components/MeetFeatureOpsClient';

const DEFAULT_CREATE_PAYLOAD: Record<string, unknown> = {
                "source_text": "Ship the v2 release on Friday with Alice.",
                "spans": [{"start_byte": 0, "end_byte": 19, "label": "milestone", "raw_score": 0.9}],
                "webhook_url": "https://hooks.meet.example/v1/callback"
            };

const DEFAULT_PATCH_PAYLOAD: Record<string, unknown> = {
                "source_text": "Updated milestone on Monday.",
                "spans": [{"start_byte": 0, "end_byte": 17, "label": "milestone", "raw_score": 0.8}],
                "webhook_url": "https://hooks.meet.example/v1/callback"
            };

export default function F04OpsPage() {
  return (
    <MeetFeatureOpsClient
      featureId="R10-F04"
      title="Embedded Meetily Audio Core Crate"
      endpoint="/api/v2/meet/embedded-meetily-audio-core-crate"
      aliasEndpoint="/api/v2/meet/r10-f04"
      defaultCreatePayload={DEFAULT_CREATE_PAYLOAD}
      defaultPatchPayload={DEFAULT_PATCH_PAYLOAD}
    />
  );
}
