'use client';

import React from 'react';
import { MeetFeatureOpsClient } from '@/components/MeetFeatureOpsClient';

const DEFAULT_CREATE_PAYLOAD: Record<string, unknown> = {
                "quantization": "INT4",
                "accelerator": "coreml_ane",
                "rtf": 0.045,
                "fp16_verify_pass": true,
                "offline_only": true
            };

const DEFAULT_PATCH_PAYLOAD: Record<string, unknown> = {
                "quantization": "INT8",
                "accelerator": "vulkan",
                "rtf": 0.052,
                "fp16_verify_pass": true,
                "offline_only": true
            };

export default function F48OpsPage() {
  return (
    <MeetFeatureOpsClient
      featureId="R10-F48"
      title="Speculative Decoding Ane Vulkan Quant Engine"
      endpoint="/api/v2/meet/speculative-decoding-ane-vulkan-quant-engine"
      aliasEndpoint="/api/v2/meet/r10-f48"
      defaultCreatePayload={DEFAULT_CREATE_PAYLOAD}
      defaultPatchPayload={DEFAULT_PATCH_PAYLOAD}
    />
  );
}
