'use client';

import React from 'react';
import { MeetFeatureOpsClient } from '@/components/MeetFeatureOpsClient';

const DEFAULT_CREATE_PAYLOAD: Record<string, unknown> = {
                "provider": "linear",
                "target_url": "https://api.linear.app/graphql",
                "external_project_key": "MEET-42",
                "requested_capabilities": ["issue:create", "crm:note"],
                "summary_markdown": "- Ship Batch 2"
            };

const DEFAULT_PATCH_PAYLOAD: Record<string, unknown> = {
                "provider": "jira",
                "target_url": "https://acme.atlassian.net/rest/api/3/issue",
                "external_project_key": "MEET-43",
                "requested_capabilities": ["issue:update"],
                "summary_markdown": "- Updated Batch 2"
            };

export default function F08OpsPage() {
  return (
    <MeetFeatureOpsClient
      featureId="R10-F08"
      title="One Click Crm Issue Sync Hooks"
      endpoint="/api/v2/meet/one-click-crm-issue-sync-hooks"
      aliasEndpoint="/api/v2/meet/r10-f08"
      defaultCreatePayload={DEFAULT_CREATE_PAYLOAD}
      defaultPatchPayload={DEFAULT_PATCH_PAYLOAD}
    />
  );
}
