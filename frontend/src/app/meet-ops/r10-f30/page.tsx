'use client';

import React from 'react';
import { MeetFeatureOpsClient } from '@/components/MeetFeatureOpsClient';

const DEFAULT_CREATE_PAYLOAD: Record<string, unknown> = {
                "attachment_name": "q4-invoice.pdf",
                "mime_type": "application/pdf",
                "page_count": 4,
                "ocr_confidence": 0.92,
                "extracted_headers": ["Item", "Qty", "Total"]
            };

const DEFAULT_PATCH_PAYLOAD: Record<string, unknown> = {
                "attachment_name": "scanned-whiteboard.png",
                "mime_type": "image/png",
                "page_count": 1,
                "ocr_confidence": 0.62,
                "extracted_headers": ["Topic", "Owner"]
            };

export default function F30OpsPage() {
  return (
    <MeetFeatureOpsClient
      featureId="R10-F30"
      title="R34 Neural Ocr R43 Attachment Ingestion"
      endpoint="/api/v2/meet/r34-neural-ocr-r43-attachment-ingestion"
      aliasEndpoint="/api/v2/meet/r10-f30"
      defaultCreatePayload={DEFAULT_CREATE_PAYLOAD}
      defaultPatchPayload={DEFAULT_PATCH_PAYLOAD}
    />
  );
}
