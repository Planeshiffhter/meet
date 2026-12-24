'use client';

import React from 'react';
import { MeetFeatureOpsClient } from '@/components/MeetFeatureOpsClient';

const DEFAULT_CREATE_PAYLOAD: Record<string, unknown> = {
                "os_platform": "macos",
                "audio_capture_backend": "screencapturekit",
                "keychain_provider": "keychain",
                "offline_whisper_ready": true,
                "sqlcipher_enabled": true
            };

const DEFAULT_PATCH_PAYLOAD: Record<string, unknown> = {
                "os_platform": "linux",
                "audio_capture_backend": "pipewire",
                "keychain_provider": "libsecret",
                "offline_whisper_ready": true,
                "sqlcipher_enabled": true
            };

export default function F39OpsPage() {
  return (
    <MeetFeatureOpsClient
      featureId="R10-F39"
      title="Standalone Desktop Application"
      endpoint="/api/v2/meet/standalone-desktop-application"
      aliasEndpoint="/api/v2/meet/r10-f39"
      defaultCreatePayload={DEFAULT_CREATE_PAYLOAD}
      defaultPatchPayload={DEFAULT_PATCH_PAYLOAD}
    />
  );
}
