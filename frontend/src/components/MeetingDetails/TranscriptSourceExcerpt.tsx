'use client';

import { invoke } from '@tauri-apps/api/core';
import React, { useEffect, useState } from 'react';
import { formatTranscriptSourceTime } from '@/lib/transcript-source';

interface SourceSegment {
  transcript: string;
  audio_start_time: number | null;
}

type SourceState =
  | { status: 'loading' | 'missing' | 'error' }
  | { status: 'ready'; segment: SourceSegment };

export function TranscriptSourceExcerpt({ meetingId, segmentId }: {
  meetingId: string;
  segmentId: string;
}) {
  const [source, setSource] = useState<SourceState>({ status: 'loading' });

  useEffect(() => {
    let active = true;
    invoke<SourceSegment | null>('api_get_transcript_source', { meetingId, segmentId })
      .then((segment) => {
        if (!active) return;
        setSource(segment ? { status: 'ready', segment } : { status: 'missing' });
      })
      .catch(() => {
        if (active) setSource({ status: 'error' });
      });
    return () => { active = false; };
  }, [meetingId, segmentId]);

  const time = source.status === 'ready'
    ? formatTranscriptSourceTime(source.segment.audio_start_time)
    : null;
  return (
    <section aria-label="Matched transcript excerpt" className="max-h-52 overflow-y-auto border-b bg-blue-50 p-4 text-sm">
      <h2 className="font-semibold">Matched transcript excerpt{time ? ` · ${time}` : ''}</h2>
      {source.status === 'ready' ? (
        <p className="mt-1 whitespace-pre-wrap break-words">{source.segment.transcript}</p>
      ) : (
        <p role="status" className="mt-1">
          {source.status === 'loading' ? 'Loading excerpt…' :
            source.status === 'missing' ? 'This excerpt is no longer in the saved transcript.' :
              'Could not load this excerpt.'}
        </p>
      )}
    </section>
  );
}
