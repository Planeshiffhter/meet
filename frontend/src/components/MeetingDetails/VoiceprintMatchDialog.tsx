'use client';

import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { type FormEvent, useEffect, useId, useRef, useState } from 'react';
import { Button } from '@/components/ui/button';
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog';
import { Input } from '@/components/ui/input';
import { VOICEPRINTS_CHANGED, type VoiceprintMatchBatch, type VoiceprintStatus } from '@/lib/voiceprints';

interface VoiceprintMatchDialogProps {
  meetingId: string;
  suggestionCount: number;
  onSuggestions: (suggestions: Map<string, string>) => void;
}

export function VoiceprintMatchDialog({
  meetingId,
  suggestionCount,
  onSuggestions,
}: VoiceprintMatchDialogProps) {
  const passwordId = useId();
  const [monitor, setMonitor] = useState<'pending' | 'ready' | 'failed'>('pending');
  const [open, setOpen] = useState(false);
  const [status, setStatus] = useState<VoiceprintStatus>();
  const [passphrase, setPassphrase] = useState('');
  const [confirmed, setConfirmed] = useState(false);
  const [error, setError] = useState('');
  const [result, setResult] = useState('');
  const [processed, setProcessed] = useState<number>();
  const request = useRef(0);
  const [total, setTotal] = useState<number>();

  useEffect(() => {
    let active = true;
    setMonitor('pending');
    const invalidate = () => {
      if (!active) return;
      request.current += 1;
      setOpen(false);
      setProcessed(undefined);
      setPassphrase('');
      setConfirmed(false);
      setResult('');
      onSuggestions(new Map());
    };
    const subscription = listen(VOICEPRINTS_CHANGED, invalidate);
    void subscription.then(
      () => {
        if (active) setMonitor('ready');
      },
      () => {
        if (!active) return;
        setMonitor('failed');
        invalidate();
      },
    );
    return () => {
      active = false;
      request.current += 1;
      void subscription.then((unlisten) => unlisten()).catch(() => {});
    };
  }, [onSuggestions]);

  useEffect(() => {
    if (!open) return;
    let active = true;
    void invoke<VoiceprintStatus>('voiceprint_status')
      .then((value) => {
        if (active) setStatus(value);
      })
      .catch((reason) => {
        if (active) setError(String(reason));
      });
    return () => {
      active = false;
    };
  }, [open]);

  function changeOpen(next: boolean) {
    if (next && monitor !== 'ready') return;
    request.current += 1;
    setStatus(undefined);
    setOpen(next);
    setPassphrase('');
    setConfirmed(false);
    setError('');
    setProcessed(undefined);
  }

  async function match(event: FormEvent) {
    event.preventDefault();
    if (
      monitor !== 'ready' ||
      !status?.enabled ||
      !status.modelInstalled ||
      !confirmed ||
      processed !== undefined
    )
      return;
    const current = ++request.current;
    const password = passphrase;
    setPassphrase('');
    setError('');
    setResult('');
    setTotal(undefined);
    setProcessed(0);
    onSuggestions(new Map());
    const suggestions = new Map<string, string>();
    let analyzed = 0;
    try {
      const ids = await invoke<string[]>('voiceprint_segment_ids', {
        meetingId,
        confirmed,
      });
      if (request.current !== current) return;
      if (!ids.length) throw new Error('This meeting has no timestamped segments at least two seconds long.');
      setTotal(ids.length);
      for (let start = 0; start < ids.length; start += status.batchSize) {
        const segmentIds = ids.slice(start, start + status.batchSize);
        const batch = await invoke<VoiceprintMatchBatch>('match_voiceprints', {
          meetingId,
          segmentIds,
          passphrase: password,
          confirmed,
        });
        if (request.current !== current) return;
        for (const item of batch.suggestions) suggestions.set(item.segmentId, item.name);
        analyzed += batch.analyzed;
        setProcessed(start + segmentIds.length);
      }
      onSuggestions(suggestions);
      setResult(
        analyzed === 0
          ? 'No usable speech was found in the meeting excerpts.'
          : `Suggested names for ${suggestions.size} of ${analyzed} analyzed segments.`,
      );
      changeOpen(false);
    } catch (reason) {
      if (request.current === current) setError(String(reason));
    } finally {
      if (request.current === current) setProcessed(undefined);
    }
  }

  return (
    <div className="mt-2 flex flex-wrap items-center gap-2">
      <Button size="sm" variant="outline" disabled={monitor !== 'ready'} onClick={() => changeOpen(true)}>
        Match enrolled speakers
      </Button>
      {monitor === 'failed' && (
        <p role="alert" className="text-sm text-red-700">
          Cannot monitor voice profile changes. Reopen the meeting to retry.
        </p>
      )}
      {result && <output className="text-xs text-gray-600">{result}</output>}
      {suggestionCount > 0 && (
        <Button
          size="sm"
          variant="ghost"
          onClick={() => {
            onSuggestions(new Map());
            setResult('');
          }}
        >
          Clear suggestions
        </Button>
      )}
      <Dialog open={open} onOpenChange={changeOpen}>
        <DialogContent>
          <DialogHeader>
            <DialogTitle>Match Enrolled Speakers</DialogTitle>
            <DialogDescription>
              Analyze excerpts from all timestamped segments of at least two seconds in this meeting on this
              device. Suggested names appear in this view until you clear them or leave the meeting.
            </DialogDescription>
          </DialogHeader>
          {!status && !error && (
            <output className="text-sm text-gray-600">Checking voice profile settings…</output>
          )}
          {error && (
            <p role="alert" className="text-sm text-red-700">
              {error}
            </p>
          )}
          {status && (!status.enabled || !status.modelInstalled) && (
            <p className="text-sm text-gray-700">
              Enable Voice Profiles, download the speaker models, and enroll in Transcript settings.
            </p>
          )}
          {status?.enabled && status.modelInstalled && (
            <form onSubmit={match} className="space-y-4">
              <label htmlFor={passwordId} className="block space-y-1 text-sm font-medium">
                Vault passphrase
                <Input
                  id={passwordId}
                  type="password"
                  required
                  minLength={12}
                  maxLength={256}
                  autoComplete="current-password"
                  value={passphrase}
                  onChange={(event) => setPassphrase(event.target.value)}
                  disabled={processed !== undefined}
                />
              </label>
              <label className="flex items-start gap-2 text-sm">
                <input
                  type="checkbox"
                  required
                  className="mt-1"
                  checked={confirmed}
                  onChange={(event) => setConfirmed(event.target.checked)}
                  disabled={processed !== undefined}
                />
                <span>I have permission to match voices in this recording.</span>
              </label>
              {processed !== undefined && (
                <output className="text-sm text-gray-600">
                  {total === undefined ? 'Finding excerpts…' : `Checked ${processed} of ${total} excerpts…`}
                </output>
              )}
              <DialogFooter>
                <Button variant="outline" type="button" onClick={() => changeOpen(false)}>
                  Cancel
                </Button>
                <Button type="submit" disabled={processed !== undefined || !confirmed}>
                  Suggest speaker names
                </Button>
              </DialogFooter>
            </form>
          )}
        </DialogContent>
      </Dialog>
    </div>
  );
}
