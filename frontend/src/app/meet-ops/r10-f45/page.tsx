'use client';

import React from 'react';
import { MeetFeatureOpsClient } from '@/components/MeetFeatureOpsClient';

const DEFAULT_CREATE_PAYLOAD: Record<string, unknown> = {
                "languages": ["en-IN", "hi-IN"],
                "lookahead_ms": 500,
                "hinglish_wer_pct": 7.4,
                "sovereign_local_only": true
            };

const DEFAULT_PATCH_PAYLOAD: Record<string, unknown> = {
                "languages": ["en-US", "es-MX"],
                "lookahead_ms": 450,
                "hinglish_wer_pct": 6.8,
                "sovereign_local_only": true
            };

export default function F45OpsPage() {
  return (
    <MeetFeatureOpsClient
      featureId="R10-F45"
      title="Real Time Code Switching Multilingual Asr"
      endpoint="/api/v2/meet/real-time-code-switching-multilingual-asr"
      aliasEndpoint="/api/v2/meet/r10-f45"
      defaultCreatePayload={DEFAULT_CREATE_PAYLOAD}
      defaultPatchPayload={DEFAULT_PATCH_PAYLOAD}
    />
  );
}
