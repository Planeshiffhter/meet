'use client';

import React from 'react';
import { MeetFeatureOpsClient } from '@/components/MeetFeatureOpsClient';

const DEFAULT_CREATE_PAYLOAD: Record<string, unknown> = {
                "target_system": "salesforce",
                "human_confirmed": true,
                "field_accuracy_pct": 94.5,
                "field_diffs": [
                    { "field_name": "Next_Step__c", "old_value": "Discovery", "new_value": "Security Review" }
                ]
            };

const DEFAULT_PATCH_PAYLOAD: Record<string, unknown> = {
                "target_system": "jira",
                "human_confirmed": false,
                "field_accuracy_pct": 92.0,
                "field_diffs": [
                    { "field_name": "priority", "old_value": "P2", "new_value": "P1" }
                ]
            };

export default function F63OpsPage() {
  return (
    <MeetFeatureOpsClient
      featureId="R10-F63"
      title="Automated Crm Jira Structured Field Sync"
      endpoint="/api/v2/meet/automated-crm-jira-structured-field-sync"
      aliasEndpoint="/api/v2/meet/r10-f63"
      defaultCreatePayload={DEFAULT_CREATE_PAYLOAD}
      defaultPatchPayload={DEFAULT_PATCH_PAYLOAD}
    />
  );
}
