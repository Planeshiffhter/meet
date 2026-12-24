'use client';

import React from 'react';
import { MeetFeatureOpsClient } from '@/components/MeetFeatureOpsClient';

const DEFAULT_CREATE_PAYLOAD: Record<string, unknown> = {
                "enabled_routes": ["/meetings", "/live", "/templates", "/sync", "/settings"],
                "wcag_level": "AA",
                "onboarding_secs": 75,
                "zero_sonora_dependency": true,
                "sso_providers": ["oidc", "saml2", "passkeys"]
            };

const DEFAULT_PATCH_PAYLOAD: Record<string, unknown> = {
                "enabled_routes": ["/meetings", "/live", "/templates", "/sync", "/settings"],
                "wcag_level": "AAA",
                "onboarding_secs": 60,
                "zero_sonora_dependency": true,
                "sso_providers": ["oidc", "passkeys"]
            };

export default function F38OpsPage() {
  return (
    <MeetFeatureOpsClient
      featureId="R10-F38"
      title="Standalone Web Application"
      endpoint="/api/v2/meet/standalone-web-application"
      aliasEndpoint="/api/v2/meet/r10-f38"
      defaultCreatePayload={DEFAULT_CREATE_PAYLOAD}
      defaultPatchPayload={DEFAULT_PATCH_PAYLOAD}
    />
  );
}
