'use client';

import React from 'react';
import { MeetFeatureOpsClient } from '@/components/MeetFeatureOpsClient';

const DEFAULT_CREATE_PAYLOAD: Record<string, unknown> = {
                "release_tag": "v2.4.0-sovereign",
                "helm_chart_version": "2.4.0",
                "image_digests": [PINNED_SHA256],
                "cold_boot_secs": 45
            };

const DEFAULT_PATCH_PAYLOAD: Record<string, unknown> = {
                "release_tag": "v2.4.1-sovereign",
                "helm_chart_version": "2.4.1",
                "image_digests": [PINNED_SHA256],
                "cold_boot_secs": 40
            };

export default function F31OpsPage() {
  return (
    <MeetFeatureOpsClient
      featureId="R10-F31"
      title="Air Gapped Sovereign Docker Helm Bundle"
      endpoint="/api/v2/meet/air-gapped-sovereign-docker-helm-bundle"
      aliasEndpoint="/api/v2/meet/r10-f31"
      defaultCreatePayload={DEFAULT_CREATE_PAYLOAD}
      defaultPatchPayload={DEFAULT_PATCH_PAYLOAD}
    />
  );
}
