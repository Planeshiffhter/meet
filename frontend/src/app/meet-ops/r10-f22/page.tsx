'use client';

import React from 'react';
import { MeetFeatureOpsClient } from '@/components/MeetFeatureOpsClient';

const DEFAULT_CREATE_PAYLOAD: Record<string, unknown> = {
                "doc_id": "mtg-notes-101",
                "base_state_vector": {"client-a": 4, "client-b": 2},
                "incoming_state_vector": {"client-a": 6, "client-c": 3},
                "active_editors": ["user:a", "user:b", "user:c"]
            };

const DEFAULT_PATCH_PAYLOAD: Record<string, unknown> = {
                "doc_id": "mtg-notes-101",
                "base_state_vector": {"client-a": 6, "client-b": 2, "client-c": 3},
                "incoming_state_vector": {"client-b": 5},
                "active_editors": ["user:a", "user:b"]
            };

export default function F22OpsPage() {
  return (
    <MeetFeatureOpsClient
      featureId="R10-F22"
      title="R11 Crdt Multiplayer Co Editing Presence"
      endpoint="/api/v2/meet/r11-crdt-multiplayer-co-editing-presence"
      aliasEndpoint="/api/v2/meet/r10-f22"
      defaultCreatePayload={DEFAULT_CREATE_PAYLOAD}
      defaultPatchPayload={DEFAULT_PATCH_PAYLOAD}
    />
  );
}
