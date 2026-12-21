'use client';

import React from 'react';
import { MeetFeatureOpsClient } from '@/components/MeetFeatureOpsClient';

const DEFAULT_CREATE_PAYLOAD: Record<string, unknown> = {
                "seed_entity": "ProjectAtlas",
                "max_hops": 2,
                "edges": [
                    {"src": "ProjectAtlas", "relation": "owned_by", "dst": "TeamCore"},
                    {"src": "TeamCore", "relation": "depends_on", "dst": "PostgresCluster"}
                ]
            };

const DEFAULT_PATCH_PAYLOAD: Record<string, unknown> = {
                "seed_entity": "ProjectAtlas",
                "max_hops": 1,
                "edges": [
                    {"src": "ProjectAtlas", "relation": "owned_by", "dst": "TeamCore"}
                ]
            };

export default function F28OpsPage() {
  return (
    <MeetFeatureOpsClient
      featureId="R10-F28"
      title="R42 Lightrag Multi Hop Context Enrichment"
      endpoint="/api/v2/meet/r42-lightrag-multi-hop-context-enrichment"
      aliasEndpoint="/api/v2/meet/r10-f28"
      defaultCreatePayload={DEFAULT_CREATE_PAYLOAD}
      defaultPatchPayload={DEFAULT_PATCH_PAYLOAD}
    />
  );
}
