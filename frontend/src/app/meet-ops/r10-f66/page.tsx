'use client';

import React from 'react';
import { MeetFeatureOpsClient } from '@/components/MeetFeatureOpsClient';

const DEFAULT_CREATE_PAYLOAD: Record<string, unknown> = {
                "immutable_raw_track": true,
                "word_id_anchor_enabled": true,
                "tokens": [
                    { "word_id": 1, "text": "Um", "is_filler": true },
                    { "word_id": 2, "text": "we", "is_filler": false },
                    { "word_id": 3, "text": "agree.", "is_filler": false }
                ]
            };

const DEFAULT_PATCH_PAYLOAD: Record<string, unknown> = {
                "immutable_raw_track": true,
                "word_id_anchor_enabled": true,
                "tokens": [
                    { "word_id": 1, "text": "We", "is_filler": false },
                    { "word_id": 2, "text": "confirm.", "is_filler": false }
                ]
            };

export default function F66OpsPage() {
  return (
    <MeetFeatureOpsClient
      featureId="R10-F66"
      title="Verbatim Legal Clean Read Dual Formatter"
      endpoint="/api/v2/meet/verbatim-legal-clean-read-dual-formatter"
      aliasEndpoint="/api/v2/meet/r10-f66"
      defaultCreatePayload={DEFAULT_CREATE_PAYLOAD}
      defaultPatchPayload={DEFAULT_PATCH_PAYLOAD}
    />
  );
}
