'use client';

import React from 'react';
import { MeetFeatureOpsClient } from '@/components/MeetFeatureOpsClient';

const DEFAULT_CREATE_PAYLOAD: Record<string, unknown> = {
                "relation_hierarchy_edges": [["owner", "editor"], ["editor", "viewer"]],
                "tuples": [
                    {"subject": "user:alice", "relation": "owner", "object": "tenant-alpha:meeting-1"}
                ],
                "check_subject": "user:alice",
                "check_relation": "viewer",
                "check_object": "tenant-alpha:meeting-1"
            };

const DEFAULT_PATCH_PAYLOAD: Record<string, unknown> = {
                "relation_hierarchy_edges": [["owner", "editor"], ["editor", "viewer"]],
                "tuples": [
                    {"subject": "user:alice", "relation": "editor", "object": "tenant-alpha:meeting-1"}
                ],
                "check_subject": "user:alice",
                "check_relation": "editor",
                "check_object": "tenant-alpha:meeting-1"
            };

export default function F09OpsPage() {
  return (
    <MeetFeatureOpsClient
      featureId="R10-F09"
      title="R22 Authzed Rebac Tenant Isolation"
      endpoint="/api/v2/meet/r22-authzed-rebac-tenant-isolation"
      aliasEndpoint="/api/v2/meet/r10-f09"
      defaultCreatePayload={DEFAULT_CREATE_PAYLOAD}
      defaultPatchPayload={DEFAULT_PATCH_PAYLOAD}
    />
  );
}
