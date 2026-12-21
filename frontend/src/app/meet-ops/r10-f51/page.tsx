'use client';

import React from 'react';
import { MeetFeatureOpsClient } from '@/components/MeetFeatureOpsClient';

const DEFAULT_CREATE_PAYLOAD: Record<string, unknown> = {
                "meeting_id": "mtg-2026-q4-rev",
                "action_items": [
                    {
                        "title": "Ship SQLite WAL migration",
                        "owner_speaker_id": "spk_alice",
                        "audio_start_ms": 12400,
                        "audio_end_ms": 16800,
                        "confidence": 0.96
                    }
                ],
                "owner_precision_pct": 95.5
            };

const DEFAULT_PATCH_PAYLOAD: Record<string, unknown> = {
                "meeting_id": "mtg-2026-q4-rev",
                "action_items": [
                    {
                        "title": "Ship SQLite WAL migration & audit",
                        "owner_speaker_id": "spk_alice",
                        "audio_start_ms": 12400,
                        "audio_end_ms": 17200,
                        "confidence": 0.98
                    }
                ],
                "owner_precision_pct": 97.0
            };

export default function F51OpsPage() {
  return (
    <MeetFeatureOpsClient
      featureId="R10-F51"
      title="Decision Action Item Provenance Graph"
      endpoint="/api/v2/meet/decision-action-item-provenance-graph"
      aliasEndpoint="/api/v2/meet/r10-f51"
      defaultCreatePayload={DEFAULT_CREATE_PAYLOAD}
      defaultPatchPayload={DEFAULT_PATCH_PAYLOAD}
    />
  );
}
