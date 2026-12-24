'use client';

import React from 'react';
import { MeetFeatureOpsClient } from '@/components/MeetFeatureOpsClient';

const DEFAULT_CREATE_PAYLOAD: Record<string, unknown> = {
                "accelerator": "metal",
                "quantization": "q40",
                "ops": [
                    {"node_id": "n1", "lamport_ts": 1, "segment_id": "s1", "text": "hello"},
                    {"node_id": "n2", "lamport_ts": 2, "segment_id": "s1", "text": "hello world"}
                ],
                "compact_snapshot": true
            };

const DEFAULT_PATCH_PAYLOAD: Record<string, unknown> = {
                "accelerator": "cuda",
                "quantization": "fp16",
                "ops": [
                    {"node_id": "n3", "lamport_ts": 5, "segment_id": "s1", "text": "final text"}
                ],
                "compact_snapshot": true
            };

export default function F03OpsPage() {
  return (
    <MeetFeatureOpsClient
      featureId="R10-F03"
      title="Offline Whisper Parakeet V3 Metal Cuda"
      endpoint="/api/v2/meet/offline-whisper-parakeet-v3-metal-cuda"
      aliasEndpoint="/api/v2/meet/r10-f03"
      defaultCreatePayload={DEFAULT_CREATE_PAYLOAD}
      defaultPatchPayload={DEFAULT_PATCH_PAYLOAD}
    />
  );
}
