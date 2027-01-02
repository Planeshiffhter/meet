'use client';

import { artifactDigest } from './digest';
import { useRef, useState } from 'react';
import { MeetFeatureOpsClient } from '@/components/MeetFeatureOpsClient';

export default function F31OpsPage() {
  const [digest, setDigest] = useState('');
  const [error, setError] = useState('');
  const revision = useRef(0);
  async function selectFile(file?: File) {
    const current = ++revision.current;
    setDigest('');
    setError('');
    if (!file) return;
    try {
      const value = await artifactDigest(file);
      if (current === revision.current) setDigest(value);
    } catch {
      if (current === revision.current)
        setError('Cannot validate this OCI image manifest. Choose a valid file up to 16 MiB.');
    }
  }
  const payload = { release_tag: '', helm_chart_version: '', image_digests: [`sha256:${digest}`] };
  return (
    <section className="p-6 space-y-4">
      <h1>Air-gapped release manifest</h1>
      <label className="grid gap-2">
        OCI image manifest
        <input
          type="file"
          accept=".json,application/json"
          onChange={(e) => void selectFile(e.target.files?.[0])}
        />
      </label>
      <p>
        Only the digest goes into the form. Supply release_tag, helm_chart_version and measured
        cold_boot_secs. The local digest identifies the manifest. It does not verify a release signature.
      </p>
      {error && <p role="alert">{error}</p>}
      {digest && (
        <MeetFeatureOpsClient
          key={digest}
          featureId="R10-F31"
          title="Air-gapped release manifest"
          endpoint="/api/v2/meet/air-gapped-sovereign-docker-helm-bundle"
          aliasEndpoint="/api/v2/meet/r10-f31"
          defaultCreatePayload={payload}
          defaultPatchPayload={payload}
        />
      )}
    </section>
  );
}
