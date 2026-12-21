'use client';

import React from 'react';
import { MeetFeatureOpsClient } from '@/components/MeetFeatureOpsClient';

const DEFAULT_CREATE_PAYLOAD: Record<string, unknown> = {
                "contract_version": "v1.0.0",
                "sdk_targets": ["typescript", "rust"],
                "endpoints": {
                    "/api/v2/meet/r10-f16": "POST,GET,PATCH,DELETE"
                },
                "freeze_lock": true
            };

const DEFAULT_PATCH_PAYLOAD: Record<string, unknown> = {
                "contract_version": "v1.1.0",
                "sdk_targets": ["typescript", "rust", "python"],
                "endpoints": {
                    "/api/v2/meet/r10-f16": "POST,GET,PATCH,DELETE"
                },
                "freeze_lock": true
            };

export default function F16OpsPage() {
  return (
    <MeetFeatureOpsClient
      featureId="R10-F16"
      title="Frozen V1 0 Openapi Grpc Typed Client Sdks"
      endpoint="/api/v2/meet/frozen-v1-0-openapi-grpc-typed-client-sdks"
      aliasEndpoint="/api/v2/meet/r10-f16"
      defaultCreatePayload={DEFAULT_CREATE_PAYLOAD}
      defaultPatchPayload={DEFAULT_PATCH_PAYLOAD}
    />
  );
}
