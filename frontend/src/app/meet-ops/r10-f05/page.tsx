'use client';

import React from 'react';
import { MeetFeatureOpsClient } from '@/components/MeetFeatureOpsClient';

const DEFAULT_CREATE_PAYLOAD: Record<string, unknown> = {
                "policy_edges": [["extract", "classify"], ["classify", "sign"]],
                "action_items": [{
                    "title": "Finalize Q4 budget",
                    "owner_role": "finance_lead",
                    "due_iso": "2026-12-30",
                    "sensitive_note": "Board confidential"
                }],
                "require_owner_role": true
            };

const DEFAULT_PATCH_PAYLOAD: Record<string, unknown> = {
                "policy_edges": [["extract", "sign"]],
                "action_items": [{
                    "title": "Finalize Q4 budget v2",
                    "owner_role": "finance_lead",
                    "due_iso": "2026-12-31",
                    "sensitive_note": "Updated note"
                }],
                "require_owner_role": true
            };

export default function F05OpsPage() {
  return (
    <MeetFeatureOpsClient
      featureId="R10-F05"
      title="Real Time Live Action Item Extraction"
      endpoint="/api/v2/meet/real-time-live-action-item-extraction"
      aliasEndpoint="/api/v2/meet/r10-f05"
      defaultCreatePayload={DEFAULT_CREATE_PAYLOAD}
      defaultPatchPayload={DEFAULT_PATCH_PAYLOAD}
    />
  );
}
