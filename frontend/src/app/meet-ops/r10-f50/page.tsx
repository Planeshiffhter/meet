'use client';

import React from 'react';
import { MeetFeatureOpsClient } from '@/components/MeetFeatureOpsClient';

const DEFAULT_CREATE_PAYLOAD: Record<string, unknown> = {
                "words": [
                    { "word": "hello", "start_ms": 100, "end_ms": 320, "confidence": 0.98 },
                    { "word": "sonora", "start_ms": 340, "end_ms": 710, "confidence": 0.95 }
                ],
                "alignment_precision_ms": 11.5,
                "viterbi_beam_width": 64
            };

const DEFAULT_PATCH_PAYLOAD: Record<string, unknown> = {
                "words": [
                    { "word": "hello", "start_ms": 100, "end_ms": 320, "confidence": 0.99 },
                    { "word": "world", "start_ms": 330, "end_ms": 620, "confidence": 0.97 }
                ],
                "alignment_precision_ms": 9.0,
                "viterbi_beam_width": 80
            };

export default function F50OpsPage() {
  return (
    <MeetFeatureOpsClient
      featureId="R10-F50"
      title="Millisecond Word Alignment Confidence Sdk"
      endpoint="/api/v2/meet/millisecond-word-alignment-confidence-sdk"
      aliasEndpoint="/api/v2/meet/r10-f50"
      defaultCreatePayload={DEFAULT_CREATE_PAYLOAD}
      defaultPatchPayload={DEFAULT_PATCH_PAYLOAD}
    />
  );
}
