'use client';

import { useCallback, useEffect, useMemo, useState } from 'react';
import { VirtualizedTranscriptView } from '@/components/VirtualizedTranscriptView';
import type { Transcript, TranscriptSegmentData } from '@/types';
import { TranscriptButtonGroup } from './TranscriptButtonGroup';
import { TranscriptSourceExcerpt } from './TranscriptSourceExcerpt';
import { VoiceprintMatchDialog } from './VoiceprintMatchDialog';

interface TranscriptPanelProps {
  transcripts: Transcript[];
  customPrompt: string;
  onPromptChange: (value: string) => void;
  onCopyTranscript: () => void;
  onOpenMeetingFolder: () => Promise<void>;
  isRecording: boolean;
  disableAutoScroll?: boolean;

  // Optional pagination props (when using virtualization)
  usePagination?: boolean;
  segments?: TranscriptSegmentData[];
  hasMore?: boolean;
  isLoadingMore?: boolean;
  totalCount?: number;
  loadedCount?: number;
  onLoadMore?: () => void;

  // Retranscription props
  meetingId?: string;
  sourceSegmentId?: string | null;
  meetingTitle?: string;
  meetingFolderPath?: string | null;
  onRefetchTranscripts?: () => Promise<void>;
}

export function TranscriptPanel({
  transcripts,
  customPrompt,
  onPromptChange,
  onCopyTranscript,
  onOpenMeetingFolder,
  isRecording,
  disableAutoScroll = false,
  usePagination = false,
  segments,
  hasMore,
  isLoadingMore,
  totalCount,
  loadedCount,
  onLoadMore,
  meetingId,
  sourceSegmentId,
  meetingTitle,
  meetingFolderPath,
  onRefetchTranscripts,
}: TranscriptPanelProps) {
  const [speakerSuggestions, setSpeakerSuggestions] = useState<{
    meetingId?: string;
    labels: Map<string, string>;
  }>();
  const updateSuggestions = useCallback(
    (labels: Map<string, string>) => {
      setSpeakerSuggestions({ meetingId, labels });
    },
    [meetingId],
  );

  // Convert transcripts to segments if pagination is not used but we want virtualization
  const convertedSegments = useMemo(() => {
    if (usePagination && segments) {
      return segments;
    }
    // Convert transcripts to segments for virtualization
    return transcripts.map((t) => ({
      id: t.id,
      timestamp: t.audio_start_time ?? 0,
      endTime: t.audio_end_time,
      text: t.text,
      confidence: t.confidence,
    }));
  }, [transcripts, usePagination, segments]);

  const canMatch = Boolean(meetingId && meetingFolderPath && !isRecording && convertedSegments.length);
  const labels =
    canMatch && speakerSuggestions?.meetingId === meetingId ? speakerSuggestions?.labels : undefined;
  // The revocation listener lives in the match dialog. Drop the names when
  // leaving a meeting or whenever that listener is removed.
  useEffect(() => {
    setSpeakerSuggestions((current) => (canMatch && current?.meetingId === meetingId ? current : undefined));
  }, [meetingId, canMatch]);

  return (
    <div className="flex h-full min-w-0 w-full bg-white flex-col relative @container">
      {/* Title area */}
      <div className="p-4 border-b border-gray-200">
        <TranscriptButtonGroup
          transcriptCount={
            usePagination ? (totalCount ?? convertedSegments.length) : transcripts?.length || 0
          }
          onCopyTranscript={onCopyTranscript}
          onOpenMeetingFolder={onOpenMeetingFolder}
          meetingId={meetingId}
          meetingTitle={meetingTitle}
          meetingFolderPath={meetingFolderPath}
          onRefetchTranscripts={onRefetchTranscripts}
        />
        {meetingId && canMatch && (
          <VoiceprintMatchDialog
            key={meetingId}
            meetingId={meetingId}
            suggestionCount={labels?.size ?? 0}
            onSuggestions={updateSuggestions}
          />
        )}
      </div>

      {meetingId && sourceSegmentId && (
        <TranscriptSourceExcerpt key={sourceSegmentId} meetingId={meetingId} segmentId={sourceSegmentId} />
      )}

      {/* Transcript content - use virtualized view for better performance */}
      <div className="flex-1 overflow-hidden pb-4">
        <VirtualizedTranscriptView
          segments={convertedSegments}
          speakerSuggestions={labels}
          isRecording={isRecording}
          isPaused={false}
          isProcessing={false}
          isStopping={false}
          enableStreaming={false}
          showConfidence={true}
          disableAutoScroll={disableAutoScroll}
          hasMore={hasMore}
          isLoadingMore={isLoadingMore}
          totalCount={totalCount}
          loadedCount={loadedCount}
          onLoadMore={onLoadMore}
        />
      </div>

      {/* Custom prompt input at bottom of transcript section */}
      {!isRecording && convertedSegments.length > 0 && (
        <div className="p-1 border-t border-gray-200">
          <textarea
            placeholder="Add context for AI summary. For example people involved, meeting overview, objective etc..."
            className="w-full px-3 py-2 border border-gray-200 rounded-md text-sm focus:outline-none focus:ring-1 focus:ring-blue-500 focus:border-blue-500 bg-white shadow-sm min-h-[80px] resize-y"
            value={customPrompt}
            onChange={(e) => onPromptChange(e.target.value)}
          />
        </div>
      )}
    </div>
  );
}
