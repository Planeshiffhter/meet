'use client';

import React from 'react';
import { MeetFeatureOpsClient } from '@/components/MeetFeatureOpsClient';

const DEFAULT_CREATE_PAYLOAD: Record<string, unknown> = {
                "index_name": "meet_transcripts_v1",
                "sync_watermark": 4201,
                "query_quantized_vec": [10, 20, -5],
                "candidates": [
                    {"doc_id": "d1", "bm25_score": 8.5, "quantized_vec": [12, 18, -4]},
                    {"doc_id": "d2", "bm25_score": 4.0, "quantized_vec": [-10, 0, 10]}
                ],
                "rrf_k": 60
            };

const DEFAULT_PATCH_PAYLOAD: Record<string, unknown> = {
                "index_name": "meet_transcripts_v1",
                "sync_watermark": 4202,
                "query_quantized_vec": [10, 20, -5],
                "candidates": [
                    {"doc_id": "d1", "bm25_score": 9.0, "quantized_vec": [12, 18, -4]}
                ],
                "rrf_k": 60
            };

export default function F14OpsPage() {
  return (
    <MeetFeatureOpsClient
      featureId="R10-F14"
      title="R24 Hybrid Lexical Vector Search Adapter"
      endpoint="/api/v2/meet/r24-hybrid-lexical-vector-search-adapter"
      aliasEndpoint="/api/v2/meet/r10-f14"
      defaultCreatePayload={DEFAULT_CREATE_PAYLOAD}
      defaultPatchPayload={DEFAULT_PATCH_PAYLOAD}
    />
  );
}
