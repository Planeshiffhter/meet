'use client';

import { useState } from 'react';
import { MeetFeatureOpsClient } from '@/components/MeetFeatureOpsClient';
import { type Envelope, migrateEnvelope, openEnvelope, seal } from './envelope';
import { Recovery } from './Recovery';

export default function F18OpsPage() {
  const [envelope, setEnvelope] = useState<Envelope | null>(null);
  const [error, setError] = useState('');
  const [opened, setOpened] = useState('');
  const [mode, setMode] = useState('seal');
  const [busy, setBusy] = useState(false);
  return (
    <section className="p-6 space-y-4">
      <h1>Private workspace vault</h1>
      <p>
        Use your existing room key. This device encrypts the text before sending it. Keep your key safe. The
        service cannot recover it.
      </p>
      <Recovery />
      <form
        className="grid gap-3"
        autoComplete="off"
        onSubmit={async (event) => {
          event.preventDefault();
          const form = event.currentTarget;
          const inputs = new FormData(form);
          const tenant = String(inputs.get('tenant'));
          const raw = String(inputs.get('roomKey'));
          const text = String(inputs.get('message'));
          setBusy(true);
          setError('');
          setOpened('');
          setEnvelope(null);
          try {
            if (mode === 'open') {
              setOpened(await openEnvelope(tenant, raw, JSON.parse(text)));
            } else if (mode === 'migrate') {
              setEnvelope(
                await migrateEnvelope(
                  tenant,
                  JSON.parse(text),
                  raw,
                  String(inputs.get('scope')),
                  String(inputs.get('newKey')),
                ),
              );
            } else {
              setEnvelope(await seal(tenant, String(inputs.get('scope')), raw, text));
            }
            form.reset();
          } catch {
            setError(
              'Check the workspace, room ID, key and message. Encryption accepts up to 48,000 bytes. No data was sent.',
            );
          } finally {
            setBusy(false);
          }
        }}
      >
        <fieldset disabled={busy} className="grid gap-2">
          <label>
            Action{' '}
            <select
              name="mode"
              value={mode}
              onChange={(e) => {
                setMode(e.target.value);
                setOpened('');
                setEnvelope(null);
                setError('');
              }}
            >
              <option value="seal">Encrypt text</option>
              <option value="open">Open a saved envelope locally</option>
              <option value="migrate">Re-encrypt a saved envelope for a new room</option>
            </select>
          </label>
          <label>
            Workspace ID <input name="tenant" required />
          </label>
          {mode !== 'open' && (
            <label>
              {mode === 'migrate' ? 'Destination room' : 'Room ID'}{' '}
              <input name="scope" required maxLength={128} />
            </label>
          )}
          {mode === 'migrate' && (
            <>
              <p>
                Revoke the lost device key first. Create a new room and submit the re-encrypted copy with its
                new credential. The old copy remains in the original room.
              </p>
              <label>
                New room key{' '}
                <input name="newKey" required type="password" autoComplete="off" pattern="[a-fA-F0-9]{64}" />
              </label>
            </>
          )}
          <label>
            {mode === 'migrate' ? 'Original room key' : 'Room key in hex'}{' '}
            <input name="roomKey" required type="password" autoComplete="off" pattern="[a-fA-F0-9]{64}" />
          </label>
          <label>
            Text or saved envelope JSON <textarea required name="message" spellCheck={false} />
          </label>
          <button type="submit">Process on this device</button>
          <button
            type="reset"
            onClick={() => {
              setEnvelope(null);
              setOpened('');
              setError('');
            }}
          >
            Clear vault
          </button>
        </fieldset>
      </form>
      {error && <p role="alert">{error}</p>}
      {opened && <pre className="whitespace-pre-wrap">{opened}</pre>}
      {envelope && (
        <MeetFeatureOpsClient
          key={envelope.sealed_envelope_aes256_gcm.slice(0, 16)}
          featureId="R10-F18"
          title="Sealed records"
          endpoint="/api/v2/meet/r08-zero-knowledge-e2ee-sensitive-vault-mode"
          aliasEndpoint="/api/v2/meet/r10-f18"
          defaultCreatePayload={envelope}
          defaultPatchPayload={envelope}
          preparedOnly
        />
      )}
    </section>
  );
}
