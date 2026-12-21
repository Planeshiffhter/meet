'use client';

import React from 'react';
import { MeetFeatureOpsClient } from '@/components/MeetFeatureOpsClient';

const DEFAULT_CREATE_PAYLOAD: Record<string, unknown> = {
                "egress_blocked": true,
                "fips_tls_enabled": true,
                "runtime_backend": "triton",
                "concurrent_streams": 220
            };

const DEFAULT_PATCH_PAYLOAD: Record<string, unknown> = {
                "egress_blocked": true,
                "fips_tls_enabled": true,
                "runtime_backend": "onnx_runtime",
                "concurrent_streams": 200
            };

export default function F57OpsPage() {
  return (
    <MeetFeatureOpsClient
      featureId="R10-F57"
      title="Air Gapped On Prem Grpc Ws Asr Appliance"
      endpoint="/api/v2/meet/air-gapped-on-prem-grpc-ws-asr-appliance"
      aliasEndpoint="/api/v2/meet/r10-f57"
      defaultCreatePayload={DEFAULT_CREATE_PAYLOAD}
      defaultPatchPayload={DEFAULT_PATCH_PAYLOAD}
    />
  );
}
