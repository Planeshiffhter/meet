'use client';

import React from 'react';
import { MeetFeatureOpsClient } from '@/components/MeetFeatureOpsClient';

const DEFAULT_CREATE_PAYLOAD: Record<string, unknown> = {
                "suite_name": "batch-03-contract-gate",
                "baseline_contract_fields": {"id": "string", "version": "integer"},
                "candidate_contract_fields": {"id": "string", "version": "integer", "checksum": "string"},
                "observed_p95_ms": 38,
                "max_allowed_p95_ms": 45,
                "idor_fuzz_passed": true
            };

const DEFAULT_PATCH_PAYLOAD: Record<string, unknown> = {
                "suite_name": "batch-03-contract-gate",
                "baseline_contract_fields": {"id": "string", "version": "integer"},
                "candidate_contract_fields": {"id": "string", "version": "string"},
                "observed_p95_ms": 38,
                "max_allowed_p95_ms": 45,
                "idor_fuzz_passed": true
            };

export default function F15OpsPage() {
  return (
    <MeetFeatureOpsClient
      featureId="R10-F15"
      title="Automated Contract Load Regression Ci Suite"
      endpoint="/api/v2/meet/automated-contract-load-regression-ci-suite"
      aliasEndpoint="/api/v2/meet/r10-f15"
      defaultCreatePayload={DEFAULT_CREATE_PAYLOAD}
      defaultPatchPayload={DEFAULT_PATCH_PAYLOAD}
    />
  );
}
