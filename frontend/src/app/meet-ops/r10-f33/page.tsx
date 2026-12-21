'use client';

import React from 'react';
import { MeetFeatureOpsClient } from '@/components/MeetFeatureOpsClient';

const DEFAULT_CREATE_PAYLOAD: Record<string, unknown> = {
                "locale": "ar-SA",
                "region_compliance": "GDPR",
                "gzip_bundle_bytes": 11200,
                "icu_overrides": {"nav.meetings": "الاجتماعات"}
            };

const DEFAULT_PATCH_PAYLOAD: Record<string, unknown> = {
                "locale": "en-IN",
                "region_compliance": "DPDP",
                "gzip_bundle_bytes": 9800,
                "icu_overrides": {"nav.meetings": "Meetings"}
            };

export default function F33OpsPage() {
  return (
    <MeetFeatureOpsClient
      featureId="R10-F33"
      title="Full I18N Rtl Regional Compliance Pack"
      endpoint="/api/v2/meet/full-i18n-rtl-regional-compliance-pack"
      aliasEndpoint="/api/v2/meet/r10-f33"
      defaultCreatePayload={DEFAULT_CREATE_PAYLOAD}
      defaultPatchPayload={DEFAULT_PATCH_PAYLOAD}
    />
  );
}
