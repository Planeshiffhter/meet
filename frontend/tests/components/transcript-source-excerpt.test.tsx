import React from 'react';
import { afterAll, afterEach, expect, mock, test } from 'bun:test';
import { act, create, type ReactTestRenderer } from 'react-test-renderer';

const realCore = { ...await import('@tauri-apps/api/core') };
afterAll(() => mock.module('@tauri-apps/api/core', () => realCore));

const invoke = mock(async (_command: string, args: { meetingId: string; segmentId: string }) =>
  args.segmentId === 'deleted' ? null : { transcript: 'A saved meeting decision', audio_start_time: 125.5 });
mock.module('@tauri-apps/api/core', () => ({ ...realCore, invoke }));

const { TranscriptSourceExcerpt } = await import('../../src/components/MeetingDetails/TranscriptSourceExcerpt');
let renderer: ReactTestRenderer | undefined;
afterEach(() => {
  act(() => renderer?.unmount());
  invoke.mockClear();
});

test('deep-link excerpt resolves its exact source and shows its recording timestamp', async () => {
  await act(async () => {
    renderer = create(<TranscriptSourceExcerpt meetingId="saved-meeting" segmentId="segment-200" />);
  });
  expect(invoke.mock.calls).toEqual([
    ['api_get_transcript_source', { meetingId: 'saved-meeting', segmentId: 'segment-200' }],
  ]);
  expect(renderer!.root.findByType('h2').children.join('')).toContain('2:05');
  expect(renderer!.root.findByType('p').children.join('')).toBe('A saved meeting decision');
});

test('stale links explain when a segment was removed', async () => {
  await act(async () => {
    renderer = create(<TranscriptSourceExcerpt meetingId="saved-meeting" segmentId="deleted" />);
  });
  expect(renderer!.root.findByProps({ role: 'status' }).children.join(''))
    .toBe('This excerpt is no longer in the saved transcript.');
});
