'use client';

import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { type FormEvent, useCallback, useEffect, useState } from 'react';
import { Button } from '@/components/ui/button';
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from '@/components/ui/dialog';
import { Input } from '@/components/ui/input';
import { VOICEPRINTS_CHANGED, type VoiceprintStatus, type VoiceProfile } from '@/lib/voiceprints';

type Action = { kind: 'enable' | 'unlock' | 'enroll' | 'disable' } | { kind: 'delete'; profile: VoiceProfile };

const actionTitles = {
  enable: 'Enable voice profiles',
  unlock: 'Unlock profile list',
  enroll: 'Enroll your voice',
  delete: 'Delete voice profile',
  disable: 'Disable and delete all voice profiles',
};

export function VoiceprintSettings() {
  const [status, setStatus] = useState<VoiceprintStatus>();
  const [profiles, setProfiles] = useState<VoiceProfile[]>();
  const [action, setAction] = useState<Action>();
  const [pending, setPending] = useState(false);
  const [installing, setInstalling] = useState(false);
  const [message, setMessage] = useState('');
  const [statusError, setStatusError] = useState('');
  const [formError, setFormError] = useState('');
  const [passphrase, setPassphrase] = useState('');
  const [repeat, setRepeat] = useState('');
  const [name, setName] = useState('');
  const [signature, setSignature] = useState('');
  const [confirmed, setConfirmed] = useState(false);

  const refreshStatus = useCallback(async () => {
    setStatusError('');
    try {
      setStatus(await invoke<VoiceprintStatus>('voiceprint_status'));
    } catch (error) {
      setStatusError(String(error));
    }
  }, []);

  useEffect(() => {
    void refreshStatus();
    const subscription = listen(VOICEPRINTS_CHANGED, () => {
      setProfiles(undefined);
      void refreshStatus();
    });
    void subscription.catch(() => {});
    return () => { void subscription.then(unlisten => unlisten()).catch(() => {}); };
  }, [refreshStatus]);

  function clearForm() {
    setPassphrase('');
    setRepeat('');
    setName('');
    setSignature('');
    setConfirmed(false);
    setFormError('');
  }

  function openForm(next: Action) {
    clearForm();
    setAction(next);
  }

  async function installModel() {
    setInstalling(true);
    setMessage('');
    try {
      await invoke('install_voiceprint_model');
      await refreshStatus();
    } catch (error) {
      setStatusError(String(error));
    } finally {
      setInstalling(false);
    }
  }

  async function submit(event: FormEvent) {
    event.preventDefault();
    if (!action || pending || !status) return;
    if (action.kind === 'enable' && passphrase !== repeat) {
      setFormError('The passphrases do not match.');
      return;
    }
    setPending(true);
    setFormError('');
    setMessage('');
    try {
      switch (action.kind) {
        case 'enable':
          await invoke('enable_voiceprints', { passphrase });
          setMessage('Voice profiles enabled.');
          await refreshStatus();
          break;
        case 'unlock':
          setProfiles(await invoke<VoiceProfile[]>('list_voiceprints', { passphrase }));
          break;
        case 'enroll': {
          const profile = await invoke<VoiceProfile | null>('enroll_voiceprint', {
            passphrase, name, signature, confirmed, consentVersion: status.consentVersion,
          });
          if (profile) setMessage(`Enrolled ${profile.name}.`);
          break;
        }
        case 'delete':
          await invoke('delete_voiceprint', { passphrase, profileId: action.profile.id });
          setProfiles(undefined);
          setMessage('Voice profile deleted.');
          break;
        case 'disable':
          await invoke('disable_voiceprints', { confirmed: true });
          setProfiles(undefined);
          setMessage('Voice profiles disabled and deleted.');
          await refreshStatus();
          break;
      }
      setAction(undefined);
      clearForm();
    } catch (error) {
      setPassphrase('');
      setRepeat('');
      setFormError(String(error));
    } finally {
      setPending(false);
    }
  }

  return (
    <section className="mt-6 space-y-3 rounded-lg border p-4" aria-labelledby="voice-profile-heading">
      <div>
        <h3 id="voice-profile-heading" className="font-medium">Voice Profiles</h3>
        <p className="text-sm text-gray-600">
          Enroll your voice to suggest your name on saved meeting transcripts. Profiles are optional and encrypted on this device.
        </p>
      </div>
      {statusError && <p role="alert" className="text-sm text-red-700">{statusError}</p>}
      {message && <p role="status" className="text-sm text-gray-700">{message}</p>}
      {!status && statusError && <Button variant="outline" size="sm" onClick={() => void refreshStatus()}>Retry</Button>}
      {!status && !statusError && <p role="status" className="text-sm text-gray-500">Loading voice profiles…</p>}
      {status && !status.enabled && (
        <Button size="sm" onClick={() => openForm({ kind: 'enable' })}>Enable voice profiles</Button>
      )}
      {status?.enabled && (
        <>
          {!status.modelInstalled && (
            <div className="space-y-2">
              <p className="text-sm text-gray-600">Download ECAPA-TDNN and WeSpeaker once to match voices offline (105 MiB total).</p>
              <Button variant="outline" size="sm" disabled={installing} onClick={() => void installModel()}>
                {installing ? 'Downloading…' : 'Download speaker models'}
              </Button>
            </div>
          )}
          <div className="flex flex-wrap gap-2">
            <Button size="sm" disabled={!status.modelInstalled} onClick={() => openForm({ kind: 'enroll' })}>Enroll your voice</Button>
            {profiles ? (
              <Button variant="outline" size="sm" onClick={() => setProfiles(undefined)}>Lock profile list</Button>
            ) : (
              <Button variant="outline" size="sm" onClick={() => openForm({ kind: 'unlock' })}>Unlock profile list</Button>
            )}
            <Button variant="outline" size="sm" onClick={() => openForm({ kind: 'disable' })}>Disable and delete profiles</Button>
          </div>
          {profiles && (profiles.length === 0 ? <p className="text-sm text-gray-600">No enrolled voices.</p> : (
            <ul className="divide-y rounded-md border">
              {profiles.map(profile => (
                <li key={profile.id} className="flex items-center justify-between gap-4 p-2">
                  <span className="min-w-0 break-all text-sm">{profile.name}</span>
                  <Button variant="ghost" size="sm" aria-label={`Delete voice profile for ${profile.name}`} onClick={() => openForm({ kind: 'delete', profile })}>
                    Delete
                  </Button>
                </li>
              ))}
            </ul>
          ))}
        </>
      )}

      <Dialog open={!!action} onOpenChange={open => {
        if (!open && !pending) { setAction(undefined); clearForm(); }
      }}>
        {action && status && (
          <DialogContent className="max-h-[90vh] overflow-y-auto">
            <DialogHeader>
              <DialogTitle>{actionTitles[action.kind]}</DialogTitle>
              <DialogDescription>
                {action.kind === 'enable' && 'Create a passphrase to encrypt voice profiles. If you lose it, you can delete the vault and start again.'}
                {action.kind === 'unlock' && 'Enter your passphrase to view or remove enrolled profiles.'}
                {action.kind === 'enroll' && 'Choose a local clip that starts with at least two seconds of your voice alone. Meet analyzes up to its first four seconds.'}
                {action.kind === 'delete' && `Remove the voiceprint and signed consent for ${action.profile.name}.`}
                {action.kind === 'disable' && 'This deletes every enrolled voiceprint and its consent record from Meet’s active vault.'}
              </DialogDescription>
            </DialogHeader>
            <form onSubmit={submit} className="space-y-4">
              {action.kind === 'enroll' && (
                <>
                  <label className="block space-y-1 text-sm font-medium">
                    Display name
                    <Input required maxLength={80} autoComplete="off" value={name} onChange={event => setName(event.target.value)} disabled={pending} />
                  </label>
                  <label className="flex items-start gap-2 rounded-md border p-3 text-sm">
                    <input type="checkbox" className="mt-1" required checked={confirmed} onChange={event => setConfirmed(event.target.checked)} disabled={pending} />
                    <span>{status.consent}</span>
                  </label>
                  <label className="block space-y-1 text-sm font-medium">
                    Type your name to sign
                    <Input required maxLength={80} autoComplete="off" value={signature} onChange={event => setSignature(event.target.value)} disabled={pending} />
                  </label>
                </>
              )}
              {action.kind !== 'disable' && (
                <label className="block space-y-1 text-sm font-medium">
                  Vault passphrase
                  <Input type="password" required minLength={12} maxLength={256} autoComplete={action.kind === 'enable' ? 'new-password' : 'current-password'} value={passphrase} onChange={event => setPassphrase(event.target.value)} disabled={pending} />
                </label>
              )}
              {action.kind === 'enable' && (
                <label className="block space-y-1 text-sm font-medium">
                  Confirm passphrase
                  <Input type="password" required minLength={12} maxLength={256} autoComplete="new-password" value={repeat} onChange={event => setRepeat(event.target.value)} disabled={pending} />
                </label>
              )}
              {formError && <p role="alert" className="text-sm text-red-700">{formError}</p>}
              <DialogFooter>
                <Button type="button" variant="outline" disabled={pending} onClick={() => { setAction(undefined); clearForm(); }}>Cancel</Button>
                <Button type="submit" disabled={pending} variant={action.kind === 'delete' || action.kind === 'disable' ? 'destructive' : 'default'}>
                  {pending ? 'Working…' : action.kind === 'enroll' ? 'Choose audio and enroll' : actionTitles[action.kind]}
                </Button>
              </DialogFooter>
            </form>
          </DialogContent>
        )}
      </Dialog>
    </section>
  );
}
