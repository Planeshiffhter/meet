'use client';

import React from 'react';
import { MeetFeatureOpsClient } from '@/components/MeetFeatureOpsClient';

const DEFAULT_CREATE_PAYLOAD: Record<string, unknown> = {
                "report_title": "Q4 Executive Summary",
                "brand_primary_hex": "#1A56DB",
                "export_format": "pdf_a",
                "body_html": "<p>Approved quarterly revenue targets.</p>"
            };

const DEFAULT_PATCH_PAYLOAD: Record<string, unknown> = {
                "report_title": "Q4 Executive Summary Rev 2",
                "brand_primary_hex": "#0F172A",
                "export_format": "pdf_a",
                "body_html": "<p>Updated quarterly revenue targets.</p>"
            };

export default function F24OpsPage() {
  return (
    <MeetFeatureOpsClient
      featureId="R10-F24"
      title="R01 Deterministic Pdf Branded Report Export"
      endpoint="/api/v2/meet/r01-deterministic-pdf-branded-report-export"
      aliasEndpoint="/api/v2/meet/r10-f24"
      defaultCreatePayload={DEFAULT_CREATE_PAYLOAD}
      defaultPatchPayload={DEFAULT_PATCH_PAYLOAD}
    />
  );
}
