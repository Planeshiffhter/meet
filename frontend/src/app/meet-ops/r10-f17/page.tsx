'use client';

import React from 'react';
import { MeetFeatureOpsClient } from '@/components/MeetFeatureOpsClient';

const DEFAULT_CREATE_PAYLOAD: Record<string, unknown> = {
                "table_name": "meet_transcripts",
                "partition_year": 2026,
                "partition_month": 12,
                "shard_count": 16,
                "retention_days": 365,
                "backup_bucket_uri": "s3://meet-prod-backups/wal"
            };

const DEFAULT_PATCH_PAYLOAD: Record<string, unknown> = {
                "table_name": "meet_transcripts",
                "partition_year": 2027,
                "partition_month": 1,
                "shard_count": 16,
                "retention_days": 730,
                "backup_bucket_uri": "gs://meet-prod-backups/wal"
            };

export default function F17OpsPage() {
  return (
    <MeetFeatureOpsClient
      featureId="R10-F17"
      title="Postgres Object Store Partitioning Backup"
      endpoint="/api/v2/meet/postgres-object-store-partitioning-backup"
      aliasEndpoint="/api/v2/meet/r10-f17"
      defaultCreatePayload={DEFAULT_CREATE_PAYLOAD}
      defaultPatchPayload={DEFAULT_PATCH_PAYLOAD}
    />
  );
}
