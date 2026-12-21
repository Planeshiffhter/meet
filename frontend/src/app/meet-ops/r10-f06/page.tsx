'use client';

import React from 'react';
import { MeetFeatureOpsClient } from '@/components/MeetFeatureOpsClient';

const DEFAULT_CREATE_PAYLOAD: Record<string, unknown> = {
                "meeting_id": "mtg-100",
                "transcript_plaintext": "Confidential quarterly roadmap review.",
                "query_terms": ["roadmap", "quarterly"],
                "candidates": [
                    {"doc_id": "doc-1", "lexical_rank": 1, "semantic_rank": 2},
                    {"doc_id": "doc-2", "lexical_rank": 3, "semantic_rank": 1}
                ],
                "rrf_k": 60
            };

const DEFAULT_PATCH_PAYLOAD: Record<string, unknown> = {
                "meeting_id": "mtg-100",
                "transcript_plaintext": "Updated confidential roadmap review.",
                "query_terms": ["roadmap"],
                "candidates": [
                    {"doc_id": "doc-1", "lexical_rank": 1, "semantic_rank": 1}
                ],
                "rrf_k": 60
            };

export default function F06OpsPage() {
  return (
    <MeetFeatureOpsClient
      featureId="R10-F06"
      title="Encrypted Local Sqlite Transcript Vault"
      endpoint="/api/v2/meet/encrypted-local-sqlite-transcript-vault"
      aliasEndpoint="/api/v2/meet/r10-f06"
      defaultCreatePayload={DEFAULT_CREATE_PAYLOAD}
      defaultPatchPayload={DEFAULT_PATCH_PAYLOAD}
    />
  );
}
