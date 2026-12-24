'use client';

import React from 'react';
import { MeetFeatureOpsClient } from '@/components/MeetFeatureOpsClient';

const DEFAULT_CREATE_PAYLOAD: Record<string, unknown> = {
                "import_source": "zoom",
                "template_id": "tpl-exec-standup",
                "imported_meeting_count": 12,
                "completed_steps": ["connect_source", "import_transcripts"]
            };

const DEFAULT_PATCH_PAYLOAD: Record<string, unknown> = {
                "import_source": "zoom",
                "template_id": "tpl-exec-standup",
                "imported_meeting_count": 12,
                "completed_steps": ["connect_source", "import_transcripts", "bind_template", "verify_search"]
            };

export default function F19OpsPage() {
  return (
    <MeetFeatureOpsClient
      featureId="R10-F19"
      title="Zero Friction Importer Interactive Templates"
      endpoint="/api/v2/meet/zero-friction-importer-interactive-templates"
      aliasEndpoint="/api/v2/meet/r10-f19"
      defaultCreatePayload={DEFAULT_CREATE_PAYLOAD}
      defaultPatchPayload={DEFAULT_PATCH_PAYLOAD}
    />
  );
}
