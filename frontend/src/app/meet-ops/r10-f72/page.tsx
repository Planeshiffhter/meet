'use client';

import React from 'react';
import { MeetFeatureOpsClient } from '@/components/MeetFeatureOpsClient';

const DEFAULT_CREATE_PAYLOAD: Record<string, unknown> = {
                "provider_wire_compat": "deepgram",
                "transport": "websocket",
                "tenant_api_key_auth": true,
                "contract_tests_total": 48,
                "contract_tests_passed": 48
            };

const DEFAULT_PATCH_PAYLOAD: Record<string, unknown> = {
                "provider_wire_compat": "assemblyai",
                "transport": "grpc",
                "tenant_api_key_auth": true,
                "contract_tests_total": 36,
                "contract_tests_passed": 36
            };

export default function F72OpsPage() {
  return (
    <MeetFeatureOpsClient
      featureId="R10-F72"
      title="Drop In Deepgram Assembly Streaming Sdk"
      endpoint="/api/v2/meet/drop-in-deepgram-assembly-streaming-sdk"
      aliasEndpoint="/api/v2/meet/r10-f72"
      defaultCreatePayload={DEFAULT_CREATE_PAYLOAD}
      defaultPatchPayload={DEFAULT_PATCH_PAYLOAD}
    />
  );
}
