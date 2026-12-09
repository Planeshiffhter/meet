import { expect, test } from 'bun:test';
import { formatTranscriptSourceTime, transcriptSourceHref } from '../../src/lib/transcript-source';

test('source links round-trip meeting and segment IDs without transcript content', () => {
  const url = new URL(transcriptSourceHref('meeting&1', 'segment?2'), 'https://example.test');
  expect(url.pathname).toBe('/meeting-details');
  expect([...url.searchParams]).toEqual([['id', 'meeting&1'], ['segment', 'segment?2']]);
});

test('recording-relative time preserves zero and does not invent a legacy timestamp', () => {
  expect(formatTranscriptSourceTime(0)).toBe('0:00');
  expect(formatTranscriptSourceTime(125.5)).toBe('2:05');
  expect(formatTranscriptSourceTime(null)).toBeNull();
  expect(formatTranscriptSourceTime(-1)).toBeNull();
});
