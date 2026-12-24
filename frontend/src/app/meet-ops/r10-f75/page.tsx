'use client';

import React from 'react';
import { MeetFeatureOpsClient } from '@/components/MeetFeatureOpsClient';

const DEFAULT_CREATE_PAYLOAD: Record<string, unknown> = {
                "regional_storage_pinned": true,
                "chunk_checkpointing_enabled": true,
                "storage_region": "us-east-1",
                "audio_hours": 1200.0,
                "wall_clock_hours": 0.9,
                "cogs_usd_per_hr": 0.062
            };

const DEFAULT_PATCH_PAYLOAD: Record<string, unknown> = {
                "regional_storage_pinned": true,
                "chunk_checkpointing_enabled": true,
                "storage_region": "eu-central-1",
                "audio_hours": 1000.0,
                "wall_clock_hours": 0.95,
                "cogs_usd_per_hr": 0.068
            };

export default function F75OpsPage() {
  return (
    <MeetFeatureOpsClient
      featureId="R10-F75"
      title="1000X Rt Batch S3 Gcs Archive Transcriber"
      endpoint="/api/v2/meet/1000x-rt-batch-s3-gcs-archive-transcriber"
      aliasEndpoint="/api/v2/meet/r10-f75"
      defaultCreatePayload={DEFAULT_CREATE_PAYLOAD}
      defaultPatchPayload={DEFAULT_PATCH_PAYLOAD}
    />
  );
}
