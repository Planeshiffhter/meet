'use client';

import React from 'react';
import { MeetFeatureOpsClient } from '@/components/MeetFeatureOpsClient';

const DEFAULT_CREATE_PAYLOAD: Record<string, unknown> = {
                "output_format": "vtt",
                "max_chars_per_line": 42,
                "processing_secs_per_hour": 14.2,
                "segments": [
                    {
                        "speaker": "Host",
                        "start_ms": 0,
                        "end_ms": 3400,
                        "text": "Welcome back to the engineering deep dive on local speech models."
                    }
                ]
            };

const DEFAULT_PATCH_PAYLOAD: Record<string, unknown> = {
                "output_format": "srt",
                "max_chars_per_line": 38,
                "processing_secs_per_hour": 12.8,
                "segments": [
                    {
                        "speaker": "Host",
                        "start_ms": 0,
                        "end_ms": 3400,
                        "text": "Welcome back to the show."
                    }
                ]
            };

export default function F58OpsPage() {
  return (
    <MeetFeatureOpsClient
      featureId="R10-F58"
      title="Multi Track Studio To Srt Vtt Pipeline"
      endpoint="/api/v2/meet/multi-track-studio-to-srt-vtt-pipeline"
      aliasEndpoint="/api/v2/meet/r10-f58"
      defaultCreatePayload={DEFAULT_CREATE_PAYLOAD}
      defaultPatchPayload={DEFAULT_PATCH_PAYLOAD}
    />
  );
}
