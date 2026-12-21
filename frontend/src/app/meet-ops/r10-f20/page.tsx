'use client';

import React from 'react';
import { MeetFeatureOpsClient } from '@/components/MeetFeatureOpsClient';

const DEFAULT_CREATE_PAYLOAD: Record<string, unknown> = {
                "plan_tier": "pro",
                "billing_window_id": "2026-12",
                "audio_minutes_used": 3250,
                "ai_tokens_used": 180000
            };

const DEFAULT_PATCH_PAYLOAD: Record<string, unknown> = {
                "plan_tier": "team",
                "billing_window_id": "2026-12",
                "audio_minutes_used": 3250,
                "ai_tokens_used": 180000
            };

export default function F20OpsPage() {
  return (
    <MeetFeatureOpsClient
      featureId="R10-F20"
      title="Stripe Usage Metering Self Serve Billing"
      endpoint="/api/v2/meet/stripe-usage-metering-self-serve-billing"
      aliasEndpoint="/api/v2/meet/r10-f20"
      defaultCreatePayload={DEFAULT_CREATE_PAYLOAD}
      defaultPatchPayload={DEFAULT_PATCH_PAYLOAD}
    />
  );
}
