'use client';

import { invoke } from '@tauri-apps/api/core';
import { useState } from 'react';
import { MeetFeatureOpsClient } from '@/components/MeetFeatureOpsClient';
import { type Measurement, measuredProfile } from './measurement';

export default function F41OpsPage() {
  const [profile, setProfile] = useState<Measurement | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  async function measure() {
    setBusy(true);
    setError('');
    setProfile(null);
    try {
      setProfile(measuredProfile(await invoke('measure_echo_cancellation')));
    } catch (reason) {
      setError(
        typeof reason === 'string' ? reason : 'Run this test in the desktop app after you finish recording.',
      );
    } finally {
      setBusy(false);
    }
  }
  return (
    <section className="mx-auto max-w-4xl space-y-4 p-6">
      <h1 className="text-xl font-semibold">Echo cancellation test</h1>
      <p>
        The desktop app processes nine seconds of generated audio through the recording filters. Your
        microphone and recordings stay private. Results describe this reference signal and processor, not the
        acoustics of your room.
      </p>
      <button type="button" className="rounded border px-3 py-2" disabled={busy} onClick={measure}>
        {busy ? 'Measuring…' : 'Run local test'}
      </button>
      {error && <p role="alert">{error}</p>}
      {profile && (
        <>
          <dl className="grid grid-cols-2 gap-2" aria-live="polite">
            <dt>Echo reduction</dt>
            <dd>{profile.erle_db.toFixed(1)} dB</dd>
            <dt>Frame time (95th percentile)</dt>
            <dd>{profile.frame_latency_ms.toFixed(2)} ms</dd>
            <dt>Clock correction</dt>
            <dd>{profile.clock_drift_ppm} ppm</dd>
            <dt>Double-talk guard</dt>
            <dd>{profile.double_talk_guard_enabled ? 'Active' : 'Unavailable'}</dd>
          </dl>
          <p>The optional profile contains only these measurements and the 48 kHz sample rate.</p>
          <MeetFeatureOpsClient
            featureId="R10-F41"
            title="Save reference measurements"
            endpoint="/api/v2/meet/neural-full-duplex-aec-double-talk-guard"
            aliasEndpoint="/api/v2/meet/r10-f41"
            defaultCreatePayload={profile}
            defaultPatchPayload={profile}
            preparedOnly
          />
        </>
      )}
    </section>
  );
}
