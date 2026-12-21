'use client';

import React from 'react';
import { MeetFeatureOpsClient } from '@/components/MeetFeatureOpsClient';

const DEFAULT_CREATE_PAYLOAD: Record<string, unknown> = {
                "ephemeral_session_bias": true,
                "local_ner_only": true,
                "candidate_terms": ["Aarav", "Meeting", "Kubernetes", "Zoom", "Priya"],
                "attendee_name_acc_gain_pct": 44.5
            };

const DEFAULT_PATCH_PAYLOAD: Record<string, unknown> = {
                "ephemeral_session_bias": true,
                "local_ner_only": true,
                "candidate_terms": ["Elena", "Invite", "PostgreSQL"],
                "attendee_name_acc_gain_pct": 46.0
            };

export default function F73OpsPage() {
  return (
    <MeetFeatureOpsClient
      featureId="R10-F73"
      title="Calendar Doc Auto Hotword Harvester"
      endpoint="/api/v2/meet/calendar-doc-auto-hotword-harvester"
      aliasEndpoint="/api/v2/meet/r10-f73"
      defaultCreatePayload={DEFAULT_CREATE_PAYLOAD}
      defaultPatchPayload={DEFAULT_PATCH_PAYLOAD}
    />
  );
}
