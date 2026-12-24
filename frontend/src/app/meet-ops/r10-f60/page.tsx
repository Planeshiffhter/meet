'use client';

import React from 'react';
import { MeetFeatureOpsClient } from '@/components/MeetFeatureOpsClient';

const DEFAULT_CREATE_PAYLOAD: Record<string, unknown> = {
                "in_browser_only": true,
                "backend": "webgpu",
                "rtf": 0.22,
                "indexeddb_model_mb": 72.5
            };

const DEFAULT_PATCH_PAYLOAD: Record<string, unknown> = {
                "in_browser_only": true,
                "backend": "wasm_simd",
                "rtf": 0.45,
                "indexeddb_model_mb": 68.0
            };

export default function F60OpsPage() {
  return (
    <MeetFeatureOpsClient
      featureId="R10-F60"
      title="Rust Wasm Browser Zero Server Asr Sdk"
      endpoint="/api/v2/meet/rust-wasm-browser-zero-server-asr-sdk"
      aliasEndpoint="/api/v2/meet/r10-f60"
      defaultCreatePayload={DEFAULT_CREATE_PAYLOAD}
      defaultPatchPayload={DEFAULT_PATCH_PAYLOAD}
    />
  );
}
