import type { PaginatedTranscriptsResponse, Transcript } from '@/types';

const PAGE_SIZE = 200;

export async function readTranscriptsForExport(
  readPage: (offset: number, limit: number) => Promise<PaginatedTranscriptsResponse>,
  signal: AbortSignal,
): Promise<Transcript[]> {
  const transcripts: Transcript[] = [];
  const transcriptIds = new Set<string>();
  let totalCount: number | undefined;

  for (;;) {
    signal.throwIfAborted();
    const page = await readPage(transcripts.length, PAGE_SIZE);
    signal.throwIfAborted();

    totalCount ??= page.total_count;
    if (page.total_count !== totalCount || (page.has_more && page.transcripts.length === 0)) {
      throw new Error('Transcript changed during export');
    }

    for (const transcript of page.transcripts) {
      if (transcriptIds.has(transcript.id)) {
        throw new Error('Transcript changed during export');
      }
      transcriptIds.add(transcript.id);
      transcripts.push(transcript);
    }

    if (!page.has_more && transcripts.length === totalCount) {
      return transcripts;
    }
    if (!page.has_more || transcripts.length >= totalCount) {
      throw new Error('Transcript changed during export');
    }
  }
}
