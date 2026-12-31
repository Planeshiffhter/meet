'use client';

import React from 'react';
import { MeetFeatureOpsClient } from '@/components/MeetFeatureOpsClient';

const DEFAULT_CREATE_PAYLOAD: Record<string, unknown> = {
                "hotwords": ["Sonora", "Meetily", "LiveKit", "SQLCipher"],
                "logit_bias": 2.5,
                "oov_wer_reduction_pct": 71.0
            };

const DEFAULT_PATCH_PAYLOAD: Record<string, unknown> = {
                "hotwords": ["Sonora", "Meetily", "PipeWire"],
                "logit_bias": 3.0,
                "oov_wer_reduction_pct": 74.0
            };

export default function F44OpsPage() {
  return (
    <MeetFeatureOpsClient
      featureId="R10-F44"
      title="Dynamic Wfst Trie Hotword Vocabulary Bias"
      endpoint="/api/v2/meet/dynamic-wfst-trie-hotword-vocabulary-bias"
      aliasEndpoint="/api/v2/meet/r10-f44"
      defaultCreatePayload={DEFAULT_CREATE_PAYLOAD}
      defaultPatchPayload={DEFAULT_PATCH_PAYLOAD}
    />
  );
}
