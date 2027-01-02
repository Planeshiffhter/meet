'use client';

import { useState } from 'react';
import { protectRoomKey, recoverRoomKey } from './envelope';

export function Recovery() {
  const [restore, setRestore] = useState(false);
  const [backup, setBackup] = useState<{ packet: string; code: string } | null>(null);
  const [key, setKey] = useState('');
  const [error, setError] = useState('');
  const [reveal, setReveal] = useState(false);
  const [busy, setBusy] = useState(false);
  function clear() {
    setBackup(null);
    setReveal(false);
    setKey('');
    setError('');
  }
  return (
    <details
      onToggle={(e) => {
        if (!e.currentTarget.open) {
          e.currentTarget.querySelector('form')?.reset();
          clear();
        }
      }}
    >
      <summary>Back up or restore a room key on this device</summary>
      <p>
        Keep the encrypted packet and recovery code in separate safe places. Both are required after device
        loss.
      </p>
      <form
        autoComplete="off"
        onReset={clear}
        onSubmit={async (event) => {
          event.preventDefault();
          const form = event.currentTarget;
          const fields = new FormData(form);
          const workspace = String(fields.get('workspace'));
          const room = String(fields.get('room'));
          const secret = String(fields.get('secret'));
          form.reset();
          setBusy(true);
          try {
            if (restore) {
              setKey(await recoverRoomKey(workspace, room, secret, String(fields.get('packet'))));
            } else {
              setBackup(await protectRoomKey(workspace, room, secret));
            }
          } catch {
            setError('Check the workspace, room and key material. Nothing was sent.');
          } finally {
            setBusy(false);
          }
        }}
      >
        <fieldset className="grid gap-2" disabled={busy}>
          <button
            type="button"
            onClick={(event) => {
              event.currentTarget.form?.reset();
              setRestore(!restore);
            }}
          >
            {restore ? 'Switch to backup' : 'Switch to recovery'}
          </button>
          <label>
            Workspace ID <input name="workspace" maxLength={256} required />
          </label>
          <label>
            Room ID <input name="room" maxLength={128} required />
          </label>
          <label>
            {restore ? 'Recovery code' : 'Room key'}{' '}
            <input name="secret" type="password" required autoComplete="off" pattern="[a-fA-F0-9]{64}" />
          </label>
          {restore && (
            <label>
              Encrypted packet <input name="packet" required pattern="[a-fA-F0-9]{120}" spellCheck={false} />
            </label>
          )}
          <button type="submit">{restore ? 'Recover key locally' : 'Create offline backup'}</button>
          <button type="reset">Clear recovery data</button>
        </fieldset>
      </form>
      {error && <p role="alert">{error}</p>}
      {(backup || key) && (
        <button type="button" onClick={() => setReveal(!reveal)}>
          {reveal ? 'Hide secret' : 'Show secret to copy'}
        </button>
      )}
      {backup && (
        <div className="grid gap-2">
          <label>
            Encrypted packet{' '}
            <input readOnly value={backup.packet} onFocus={(e) => e.currentTarget.select()} />
          </label>
          <label>
            Recovery code{' '}
            <input
              type={reveal ? 'text' : 'password'}
              spellCheck={false}
              autoComplete="off"
              readOnly
              value={backup.code}
              onFocus={(e) => e.currentTarget.select()}
            />
          </label>
        </div>
      )}
      {key && (
        <label>
          Recovered room key{' '}
          <input
            type={reveal ? 'text' : 'password'}
            spellCheck={false}
            autoComplete="off"
            readOnly
            value={key}
            onFocus={(e) => e.currentTarget.select()}
          />
        </label>
      )}
    </details>
  );
}
