'use client';

import React from 'react';
import { MeetFeatureOpsClient } from '@/components/MeetFeatureOpsClient';

const DEFAULT_CREATE_PAYLOAD: Record<string, unknown> = {
                "platform": "ios_swift",
                "encrypted_local_store": true,
                "foreground_audio_service": true,
                "battery_draw_pct_per_hr": 3.1,
                "continuous_hours": 9.5
            };

const DEFAULT_PATCH_PAYLOAD: Record<string, unknown> = {
                "platform": "android_kotlin",
                "encrypted_local_store": true,
                "foreground_audio_service": true,
                "battery_draw_pct_per_hr": 3.4,
                "continuous_hours": 8.5
            };

export default function F65OpsPage() {
  return (
    <MeetFeatureOpsClient
      featureId="R10-F65"
      title="Ultra Low Power Mobile Background Capture"
      endpoint="/api/v2/meet/ultra-low-power-mobile-background-capture"
      aliasEndpoint="/api/v2/meet/r10-f65"
      defaultCreatePayload={DEFAULT_CREATE_PAYLOAD}
      defaultPatchPayload={DEFAULT_PATCH_PAYLOAD}
    />
  );
}
