'use client';

import React from 'react';
import { MeetFeatureOpsClient } from '@/components/MeetFeatureOpsClient';

const DEFAULT_CREATE_PAYLOAD: Record<string, unknown> = {
                "os_platform": "macos",
                "capture_api": "screencapturekit",
                "cpu_usage_pct": 0.65,
                "bot_joins_count": 0,
                "local_raw_pcm_only": true
            };

const DEFAULT_PATCH_PAYLOAD: Record<string, unknown> = {
                "os_platform": "linux",
                "capture_api": "pipewire",
                "cpu_usage_pct": 0.55,
                "bot_joins_count": 0,
                "local_raw_pcm_only": true
            };

export default function F46OpsPage() {
  return (
    <MeetFeatureOpsClient
      featureId="R10-F46"
      title="Botless Dual Channel Os Audio Tap"
      endpoint="/api/v2/meet/botless-dual-channel-os-audio-tap"
      aliasEndpoint="/api/v2/meet/r10-f46"
      defaultCreatePayload={DEFAULT_CREATE_PAYLOAD}
      defaultPatchPayload={DEFAULT_PATCH_PAYLOAD}
    />
  );
}
