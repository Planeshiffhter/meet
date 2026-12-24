'use client';

import React from 'react';
import { MeetFeatureOpsClient } from '@/components/MeetFeatureOpsClient';

const DEFAULT_CREATE_PAYLOAD: Record<string, unknown> = {
                "query_text": "roadmap deadline",
                "query_embedding": [1.0, 0.0],
                "documents": [
                    {"meeting_id": "m1", "text": "roadmap deadline confirmed", "embedding": [0.9, 0.1]},
                    {"meeting_id": "m2", "text": "lunch menu", "embedding": [0.0, 1.0]}
                ],
                "top_k": 5,
                "retry_attempt": 1
            };

const DEFAULT_PATCH_PAYLOAD: Record<string, unknown> = {
                "query_text": "deadline",
                "query_embedding": [1.0, 0.0],
                "documents": [
                    {"meeting_id": "m1", "text": "deadline moved", "embedding": [1.0, 0.0]}
                ],
                "top_k": 3,
                "retry_attempt": 2
            };

export default function F07OpsPage() {
  return (
    <MeetFeatureOpsClient
      featureId="R10-F07"
      title="Cross Meeting Semantic Search"
      endpoint="/api/v2/meet/cross-meeting-semantic-search"
      aliasEndpoint="/api/v2/meet/r10-f07"
      defaultCreatePayload={DEFAULT_CREATE_PAYLOAD}
      defaultPatchPayload={DEFAULT_PATCH_PAYLOAD}
    />
  );
}
