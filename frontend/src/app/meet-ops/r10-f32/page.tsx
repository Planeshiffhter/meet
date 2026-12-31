'use client';

import { artifactDigest } from './digest';
import { useRef, useState } from 'react';
import { MeetFeatureOpsClient } from '@/components/MeetFeatureOpsClient';

export default function F32OpsPage() {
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
        setError('Cannot validate this WebAssembly module. Choose a valid file up to 16 MiB.');
    }
  }
  const payload = { plugin_id: '', wasm_sha256: digest, requested_capabilities: [] };
  return (
    <section className="p-6 space-y-4">
      <h1>Plugin hook permissions</h1>
      <label className="grid gap-2">
        WebAssembly module
        <input type="file" accept=".wasm" onChange={(e) => void selectFile(e.target.files?.[0])} />
      </label>
      <p>
        Only the digest goes into the form. Supply plugin_id, requested_capabilities and measured
        cold_start_ms. Selecting the file does not run the module.
      </p>
      {error && <p role="alert">{error}</p>}
      {digest && (
        <MeetFeatureOpsClient
          key={digest}
          featureId="R10-F32"
          title="Plugin hook permissions"
          endpoint="/api/v2/meet/sandboxed-plugin-marketplace-hook-runtime"
          aliasEndpoint="/api/v2/meet/r10-f32"
          defaultCreatePayload={payload}
          defaultPatchPayload={payload}
        />
      )}
    </section>
  );
}
