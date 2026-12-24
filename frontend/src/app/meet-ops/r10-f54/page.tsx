'use client';

import React from 'react';
import { MeetFeatureOpsClient } from '@/components/MeetFeatureOpsClient';

const DEFAULT_CREATE_PAYLOAD: Record<string, unknown> = {
                "snomed_terms": ["Atorvastatin", "Hyperlipidemia", "E11.9"],
                "soap_section": "assessment",
                "medical_wer_pct": 2.9,
                "hipaa_local_or_zdr": true,
                "rxnorm_sync_month": "2026-12"
            };

const DEFAULT_PATCH_PAYLOAD: Record<string, unknown> = {
                "snomed_terms": ["Metformin", "E11.9"],
                "soap_section": "plan",
                "medical_wer_pct": 2.4,
                "hipaa_local_or_zdr": true,
                "rxnorm_sync_month": "2026-12"
            };

export default function F54OpsPage() {
  return (
    <MeetFeatureOpsClient
      featureId="R10-F54"
      title="Clinical Medical Dictation Vocabulary Mode"
      endpoint="/api/v2/meet/clinical-medical-dictation-vocabulary-mode"
      aliasEndpoint="/api/v2/meet/r10-f54"
      defaultCreatePayload={DEFAULT_CREATE_PAYLOAD}
      defaultPatchPayload={DEFAULT_PATCH_PAYLOAD}
    />
  );
}
