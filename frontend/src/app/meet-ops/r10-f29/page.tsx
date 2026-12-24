'use client';

import React from 'react';
import { MeetFeatureOpsClient } from '@/components/MeetFeatureOpsClient';

const DEFAULT_CREATE_PAYLOAD: Record<string, unknown> = {
                "locale": "en-US",
                "codec": "opus",
                "vad_threshold": 0.55,
                "utterance_text": "Summarize action items from the Q4 review meeting.",
                "measured_ttfa_ms": 145
            };

const DEFAULT_PATCH_PAYLOAD: Record<string, unknown> = {
                "locale": "hi-IN",
                "codec": "pcm16",
                "vad_threshold": 0.6,
                "utterance_text": "Agli baithak ka samay batayein.",
                "measured_ttfa_ms": 180
            };

export default function F29OpsPage() {
  return (
    <MeetFeatureOpsClient
      featureId="R10-F29"
      title="R02 Multilingual Tts R10 Voice Command Mode"
      endpoint="/api/v2/meet/r02-multilingual-tts-r10-voice-command-mode"
      aliasEndpoint="/api/v2/meet/r10-f29"
      defaultCreatePayload={DEFAULT_CREATE_PAYLOAD}
      defaultPatchPayload={DEFAULT_PATCH_PAYLOAD}
    />
  );
}
