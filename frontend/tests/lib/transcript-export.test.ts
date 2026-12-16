import { expect, mock, test } from 'bun:test';
import { readTranscriptsForExport } from '../../src/lib/transcript-export';
import type { PaginatedTranscriptsResponse } from '../../src/types';

const page = (
  ids: string[],
  totalCount: number,
  hasMore = false,
): PaginatedTranscriptsResponse => ({
  transcripts: ids.map(id => ({ id, text: id, timestamp: '12:00:00' })),
  total_count: totalCount,
  has_more: hasMore,
});

test('reads the entire transcript with bounded pages', async () => {
  const ids = Array.from({ length: 203 }, (_, index) => String(index));
  const readPage = mock(async (offset: number, limit: number) =>
    page(ids.slice(offset, offset + limit), ids.length, offset + limit < ids.length));

  const result = await readTranscriptsForExport(readPage, new AbortController().signal);

  expect(result.map(record => record.id)).toEqual(ids);
  expect(readPage.mock.calls).toEqual([[0, 200], [200, 200]]);
});

test('rejects pages when the transcript changes during export', async () => {
  const readPage = mock(async (offset: number) =>
    offset === 0 ? page(['first'], 2, true) : page(['first'], 2));

  await expect(readTranscriptsForExport(readPage, new AbortController().signal))
    .rejects.toThrow('Transcript changed during export');
});

test('rejects a missing page without writing a partial transcript', async () => {
  const readPage = mock(async (offset: number) =>
    offset === 0 ? page(['first'], 2, true) : page([], 2));

  await expect(readTranscriptsForExport(readPage, new AbortController().signal))
    .rejects.toThrow('Transcript changed during export');
});

test('discards a page that arrives after cancellation', async () => {
  const request = new AbortController();
  const readPage = mock(async () => {
    request.abort();
    return page(['first'], 2, true);
  });

  await expect(readTranscriptsForExport(readPage, request.signal))
    .rejects.toMatchObject({ name: 'AbortError' });
  expect(readPage).toHaveBeenCalledTimes(1);
});
