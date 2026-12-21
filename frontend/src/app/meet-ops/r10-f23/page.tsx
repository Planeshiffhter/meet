'use client';

import React from 'react';
import { MeetFeatureOpsClient } from '@/components/MeetFeatureOpsClient';

const DEFAULT_CREATE_PAYLOAD: Record<string, unknown> = {
                "dashboard_id": "exec-q4-kpi",
                "allowed_widgets": ["talk_ratio", "action_items"],
                "ttl_seconds": 300
            };

const DEFAULT_PATCH_PAYLOAD: Record<string, unknown> = {
                "dashboard_id": "exec-q4-kpi",
                "allowed_widgets": ["talk_ratio", "action_items", "sentiment"],
                "ttl_seconds": 600
            };

export default function F23OpsPage() {
  return (
    <MeetFeatureOpsClient
      featureId="R10-F23"
      title="R37 Embedded Analytics Executive Dashboards"
      endpoint="/api/v2/meet/r37-embedded-analytics-executive-dashboards"
      aliasEndpoint="/api/v2/meet/r10-f23"
      defaultCreatePayload={DEFAULT_CREATE_PAYLOAD}
      defaultPatchPayload={DEFAULT_PATCH_PAYLOAD}
    />
  );
}
