'use client';

import React from 'react';
import { MeetFeatureOpsClient } from '@/components/MeetFeatureOpsClient';

const DEFAULT_CREATE_PAYLOAD: Record<string, unknown> = {
                "vault_scope": "board-meeting-q4",
                "client_key_commitment_sha256": TEST_COMMITMENT,
                "sensitive_payload": "M&A acquisition term sheet summary",
                "allowed_subjects": ["user:ceo", "user:cfo"],
                "requesting_subject": "user:ceo"
            };

const DEFAULT_PATCH_PAYLOAD: Record<string, unknown> = {
                "vault_scope": "board-meeting-q4",
                "client_key_commitment_sha256": TEST_COMMITMENT,
                "sensitive_payload": "Updated M&A term sheet summary",
                "allowed_subjects": ["user:ceo", "user:cfo"],
                "requesting_subject": "user:cfo"
            };

export default function F18OpsPage() {
  return (
    <MeetFeatureOpsClient
      featureId="R10-F18"
      title="R08 Zero Knowledge E2Ee Sensitive Vault Mode"
      endpoint="/api/v2/meet/r08-zero-knowledge-e2ee-sensitive-vault-mode"
      aliasEndpoint="/api/v2/meet/r10-f18"
      defaultCreatePayload={DEFAULT_CREATE_PAYLOAD}
      defaultPatchPayload={DEFAULT_PATCH_PAYLOAD}
    />
  );
}
