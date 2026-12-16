export interface TranscriptSearchResult {
  id: string;
  title: string;
  matchContext: string;
  timestamp: string;
  segmentId: string;
  audioStartTime: number | null;
}

export function transcriptSourceHref(meetingId: string, segmentId: string): string {
  return `/meeting-details?${new URLSearchParams({ id: meetingId, segment: segmentId })}`;
}

export function formatTranscriptSourceTime(seconds: number | null): string | null {
  if (seconds === null || !Number.isFinite(seconds) || seconds < 0) return null;
  const total = Math.floor(seconds);
  const minutes = Math.floor(total / 60);
  return `${minutes}:${String(total % 60).padStart(2, '0')}`;
}

export function meetingSourceHref(meetingId: string, segmentId: string | null): string {
  if (segmentId !== null) return transcriptSourceHref(meetingId, segmentId);
  return `/meeting-details?${new URLSearchParams({ id: meetingId, tab: 'summary' })}`;
}
