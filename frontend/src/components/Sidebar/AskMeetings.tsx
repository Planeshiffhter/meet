'use client';

import React, { useRef, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import Link from 'next/link';
import { MessageSquare } from 'lucide-react';
import { Button } from '@/components/ui/button';
import { Dialog, DialogContent, DialogDescription, DialogHeader, DialogTitle, DialogTrigger } from '@/components/ui/dialog';
import { formatTranscriptSourceTime, meetingSourceHref } from '@/lib/transcript-source';

interface Source {
  meetingId: string;
  title: string;
  segmentId: string | null;
  audioStartTime: number | null;
  excerpt: string;
}

interface Answer {
  answer: string | null;
  notice: string | null;
  sources: Source[];
}

export function AskMeetings() {
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState('');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const [result, setResult] = useState<Answer>();
  const request = useRef(0);

  function reset(value: string) {
    request.current++;
    setQuery(value);
    setResult(undefined);
    setBusy(false);
    setError('');
  }

  function changeOpen(value: boolean) {
    setOpen(value);
    if (!value) reset('');
  }

  async function search(generate: boolean) {
    const question = query.trim();
    if (!question || busy) return;
    const current = ++request.current;
    setBusy(true);
    setResult(undefined);
    setError('');
    try {
      const answer = await invoke<Answer>('ask_meetings', { question, generate });
      if (current === request.current) setResult(answer);
    } catch (e) {
      if (current === request.current) setError(typeof e === 'string' ? e : 'Could not search saved meetings.');
    } finally {
      if (current === request.current) setBusy(false);
    }
  }

  function link(source: Source, label: React.ReactNode) {
    return <Link href={meetingSourceHref(source.meetingId, source.segmentId)}
      prefetch={false} className="text-blue-700 underline" onClick={() => changeOpen(false)}>{label}</Link>;
  }

  return (
    <Dialog open={open} onOpenChange={changeOpen}>
      <DialogTrigger asChild>
        <Button variant="ghost" className="mx-3 mt-1 justify-start gap-3"><MessageSquare /> Ask Meetings</Button>
      </DialogTrigger>
      <DialogContent className="max-h-[85vh] overflow-y-auto sm:max-w-xl">
        <DialogHeader>
          <DialogTitle>Ask Meetings</DialogTitle>
          <DialogDescription>Search saved transcripts and summaries on this device. Answers use a built-in local model.</DialogDescription>
        </DialogHeader>
        <form onSubmit={e => { e.preventDefault(); void search(true); }} className="grid gap-3">
          <input autoFocus aria-label="Question or keywords" className="rounded-md border p-2" maxLength={500}
            placeholder="What did we decide about launch?" value={query} disabled={busy}
            onChange={e => reset(e.currentTarget.value)} />
          <div className="flex justify-end gap-2">
            <Button type="button" variant="outline" disabled={busy || !query.trim()}
              onClick={() => void search(false)}>Find sources</Button>
            <Button type="submit" disabled={busy || !query.trim()}>Ask</Button>
          </div>
        </form>
        {busy && <p role="status">Checking saved meetings…</p>}
        {error && <p role="alert">{error}</p>}
        {result && (
          <div aria-live="polite" className="space-y-3 break-words text-sm">
            {result.notice && <p>{result.notice}</p>}
            {result.answer && <p className="whitespace-pre-wrap">
              {result.answer.split(/(\[\d+\])/).map((part, index) => {
                const source = /^\[\d+\]$/.test(part) && result.sources[Number(part.slice(1, -1)) - 1];
                return <React.Fragment key={index}>{source ? link(source, part) : part}</React.Fragment>;
              })}
            </p>}
            <h3 className="font-semibold">{result.sources.length ? 'Matching sources' : 'No matching sources'}</h3>
            {result.sources.map((source, index) => {
              const label = source.segmentId ? formatTranscriptSourceTime(source.audioStartTime) ?? 'Transcript' : 'Summary';
              return <div key={index} className="border-t pt-2">
                {link(source, `[${index + 1}] ${source.title} · ${label}`)}
                <p className="mt-1">{source.excerpt}</p>
              </div>;
            })}
          </div>
        )}
      </DialogContent>
    </Dialog>
  );
}
