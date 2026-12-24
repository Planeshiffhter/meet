'use client';

import React from 'react';
import { MeetFeatureOpsClient } from '@/components/MeetFeatureOpsClient';

const DEFAULT_CREATE_PAYLOAD: Record<string, unknown> = {
                "active_window_app": "Keynote",
                "allowed_apps": ["Keynote", "Google Slides", "PowerPoint"],
                "local_frame_diff_only": true,
                "slide_flips_total": 18,
                "slide_flips_captured": 18
            };

const DEFAULT_PATCH_PAYLOAD: Record<string, unknown> = {
                "active_window_app": "1Password",
                "allowed_apps": ["Keynote", "Google Slides"],
                "local_frame_diff_only": true,
                "slide_flips_total": 18,
                "slide_flips_captured": 18
            };

export default function F62OpsPage() {
  return (
    <MeetFeatureOpsClient
      featureId="R10-F62"
      title="Live Screen Slide Ocr To Transcript Sync"
      endpoint="/api/v2/meet/live-screen-slide-ocr-to-transcript-sync"
      aliasEndpoint="/api/v2/meet/r10-f62"
      defaultCreatePayload={DEFAULT_CREATE_PAYLOAD}
      defaultPatchPayload={DEFAULT_PATCH_PAYLOAD}
    />
  );
}
