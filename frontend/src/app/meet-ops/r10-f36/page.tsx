'use client';

import React from 'react';
import { MeetFeatureOpsClient } from '@/components/MeetFeatureOpsClient';

const DEFAULT_CREATE_PAYLOAD: Record<string, unknown> = {
                "home_region": "us-east-1",
                "replica_regions": ["eu-central-1", "ap-south-1"],
                "edge_ttfb_ms": 48
            };

const DEFAULT_PATCH_PAYLOAD: Record<string, unknown> = {
                "home_region": "us-east-1",
                "replica_regions": ["eu-west-1"],
                "edge_ttfb_ms": 42
            };

export default function F36OpsPage() {
  return (
    <MeetFeatureOpsClient
      featureId="R10-F36"
      title="Active Active Multi Region Geo Replication"
      endpoint="/api/v2/meet/active-active-multi-region-geo-replication"
      aliasEndpoint="/api/v2/meet/r10-f36"
      defaultCreatePayload={DEFAULT_CREATE_PAYLOAD}
      defaultPatchPayload={DEFAULT_PATCH_PAYLOAD}
    />
  );
}
