'use client';

import React from 'react';
import { MeetFeatureOpsClient } from '@/components/MeetFeatureOpsClient';

const DEFAULT_CREATE_PAYLOAD: Record<string, unknown> = {
                "from_address": "notes@acme.example",
                "to_addresses": ["ceo@acme.example", "vp@acme.example"],
                "subject": "Q4 Board Recap",
                "reply_thread_id": "thr-board-001",
                "mta_sts_enforce": true
            };

const DEFAULT_PATCH_PAYLOAD: Record<string, unknown> = {
                "from_address": "notes@acme.example",
                "to_addresses": ["ceo@acme.example"],
                "subject": "Q4 Board Recap (Follow-up)",
                "reply_thread_id": "thr-board-001",
                "mta_sts_enforce": true
            };

export default function F26OpsPage() {
  return (
    <MeetFeatureOpsClient
      featureId="R10-F26"
      title="R25 Branded Email Edge Inbound Reply Pipe"
      endpoint="/api/v2/meet/r25-branded-email-edge-inbound-reply-pipe"
      aliasEndpoint="/api/v2/meet/r10-f26"
      defaultCreatePayload={DEFAULT_CREATE_PAYLOAD}
      defaultPatchPayload={DEFAULT_PATCH_PAYLOAD}
    />
  );
}
