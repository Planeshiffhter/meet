'use client';

import React from 'react';
import { MeetFeatureOpsClient } from '@/components/MeetFeatureOpsClient';

const DEFAULT_CREATE_PAYLOAD: Record<string, unknown> = {
                "ephemeral_overlay": true,
                "source_lang": "en",
                "target_lang": "es",
                "speech_to_caption_ms": 640,
                "stable_prefix_text": "El lanzamiento esta listo",
                "unstable_suffix_text": "para hoy"
            };

const DEFAULT_PATCH_PAYLOAD: Record<string, unknown> = {
                "ephemeral_overlay": true,
                "source_lang": "en",
                "target_lang": "ja",
                "speech_to_caption_ms": 720,
                "stable_prefix_text": "リリース準備完了",
                "unstable_suffix_text": ""
            };

export default function F67OpsPage() {
  return (
    <MeetFeatureOpsClient
      featureId="R10-F67"
      title="Live Sub Second Translated Captions Overlay"
      endpoint="/api/v2/meet/live-sub-second-translated-captions-overlay"
      aliasEndpoint="/api/v2/meet/r10-f67"
      defaultCreatePayload={DEFAULT_CREATE_PAYLOAD}
      defaultPatchPayload={DEFAULT_PATCH_PAYLOAD}
    />
  );
}
