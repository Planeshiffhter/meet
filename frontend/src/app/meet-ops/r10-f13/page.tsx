'use client';

import React from 'react';
import { MeetFeatureOpsClient } from '@/components/MeetFeatureOpsClient';

const DEFAULT_CREATE_PAYLOAD: Record<string, unknown> = {
                "workflow_id": "wf-n8n-01",
                "target_webhook_url": "https://n8n.meet.example/webhook/transcript",
                "event_type": "com.sonora.r10.transcript.ready",
                "partition_key": "tenant-alpha:mtg-55",
                "attempt_number": 1
            };

const DEFAULT_PATCH_PAYLOAD: Record<string, unknown> = {
                "workflow_id": "wf-n8n-01",
                "target_webhook_url": "https://n8n.meet.example/webhook/transcript",
                "event_type": "com.sonora.r10.transcript.ready",
                "partition_key": "tenant-alpha:mtg-55",
                "attempt_number": 2
            };

export default function F13OpsPage() {
  return (
    <MeetFeatureOpsClient
      featureId="R10-F13"
      title="R03 Cloudevents Durable Workflow Bridge"
      endpoint="/api/v2/meet/r03-cloudevents-durable-workflow-bridge"
      aliasEndpoint="/api/v2/meet/r10-f13"
      defaultCreatePayload={DEFAULT_CREATE_PAYLOAD}
      defaultPatchPayload={DEFAULT_PATCH_PAYLOAD}
    />
  );
}
