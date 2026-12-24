'use client';

import React from 'react';
import { MeetFeatureOpsClient } from '@/components/MeetFeatureOpsClient';

const DEFAULT_CREATE_PAYLOAD: Record<string, unknown> = {
                "partner_org_id": "org-partner-99",
                "offered_capabilities": ["transcript:share", "summary:share"],
                "requested_capabilities": ["summary:share", "action_items:sync"],
                "handshake_ms": 22
            };

const DEFAULT_PATCH_PAYLOAD: Record<string, unknown> = {
                "partner_org_id": "org-partner-99",
                "offered_capabilities": ["summary:share", "action_items:sync"],
                "requested_capabilities": ["summary:share", "action_items:sync"],
                "handshake_ms": 19
            };

export default function F37OpsPage() {
  return (
    <MeetFeatureOpsClient
      featureId="R10-F37"
      title="Cross Org Federated Sharing Data Marketplace"
      endpoint="/api/v2/meet/cross-org-federated-sharing-data-marketplace"
      aliasEndpoint="/api/v2/meet/r10-f37"
      defaultCreatePayload={DEFAULT_CREATE_PAYLOAD}
      defaultPatchPayload={DEFAULT_PATCH_PAYLOAD}
    />
  );
}
