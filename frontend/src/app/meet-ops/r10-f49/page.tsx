'use client';

import React from 'react';
import { MeetFeatureOpsClient } from '@/components/MeetFeatureOpsClient';

const DEFAULT_CREATE_PAYLOAD: Record<string, unknown> = {
                "mic_array_channels": 8,
                "max_overlap_speakers": 2,
                "overlap_wer_reduction_pct": 44.5,
                "offload_target": "npu"
            };

const DEFAULT_PATCH_PAYLOAD: Record<string, unknown> = {
                "mic_array_channels": 4,
                "max_overlap_speakers": 2,
                "overlap_wer_reduction_pct": 41.0,
                "offload_target": "gpu"
            };

export default function F49OpsPage() {
  return (
    <MeetFeatureOpsClient
      featureId="R10-F49"
      title="Far Field Beamforming Overlap Separation"
      endpoint="/api/v2/meet/far-field-beamforming-overlap-separation"
      aliasEndpoint="/api/v2/meet/r10-f49"
      defaultCreatePayload={DEFAULT_CREATE_PAYLOAD}
      defaultPatchPayload={DEFAULT_PATCH_PAYLOAD}
    />
  );
}
