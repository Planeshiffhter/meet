'use client';

import React from 'react';
import { MeetFeatureOpsClient } from '@/components/MeetFeatureOpsClient';

const DEFAULT_CREATE_PAYLOAD: Record<string, unknown> = {
                "local_only_check": true,
                "hot_plug_listener_enabled": true,
                "probe_duration_secs": 2.4,
                "snr_db": 26.5,
                "clipping_ratio_pct": 0.2,
                "reverb_rt60_ms": 310
            };

const DEFAULT_PATCH_PAYLOAD: Record<string, unknown> = {
                "local_only_check": true,
                "hot_plug_listener_enabled": true,
                "probe_duration_secs": 2.8,
                "snr_db": 10.0,
                "clipping_ratio_pct": 0.1,
                "reverb_rt60_ms": 350
            };

export default function F70OpsPage() {
  return (
    <MeetFeatureOpsClient
      featureId="R10-F70"
      title="Pre Call Mic Health Acoustic Probe"
      endpoint="/api/v2/meet/pre-call-mic-health-acoustic-probe"
      aliasEndpoint="/api/v2/meet/r10-f70"
      defaultCreatePayload={DEFAULT_CREATE_PAYLOAD}
      defaultPatchPayload={DEFAULT_PATCH_PAYLOAD}
    />
  );
}
