"use client";

import { useState, useCallback, useEffect, useRef } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { Button } from '@/components/ui/button';
import { ButtonGroup } from '@/components/ui/button-group';
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from '@/components/ui/dropdown-menu';
import { Copy, Download, FolderOpen, Loader2, RefreshCw } from 'lucide-react';
import { toast } from 'sonner';
import Analytics from '@/lib/analytics';
import { sanitizeFilename, transcriptsToSrt, transcriptsToVtt } from '@/lib/export-utils';
import { saveMeetingExport } from '@/lib/meeting-export-files';
import { readTranscriptsForExport } from '@/lib/transcript-export';
import type { PaginatedTranscriptsResponse } from '@/types';
import { RetranscribeDialog } from './RetranscribeDialog';
import { useConfig } from '@/contexts/ConfigContext';


interface TranscriptButtonGroupProps {
  transcriptCount: number;
  onCopyTranscript: () => void;
  onOpenMeetingFolder: () => Promise<void>;
  meetingId?: string;
  meetingTitle?: string;
  meetingFolderPath?: string | null;
  onRefetchTranscripts?: () => Promise<void>;
}


export function TranscriptButtonGroup({
  transcriptCount,
  onCopyTranscript,
  onOpenMeetingFolder,
  meetingId,
  meetingTitle,
  meetingFolderPath,
  onRefetchTranscripts,
}: TranscriptButtonGroupProps) {
  const { betaFeatures } = useConfig();
  const [showRetranscribeDialog, setShowRetranscribeDialog] = useState(false);
  const [isExporting, setIsExporting] = useState(false);
  const exportRequestRef = useRef<AbortController | null>(null);

  useEffect(() => {
    setIsExporting(false);
    return () => {
      exportRequestRef.current?.abort();
      exportRequestRef.current = null;
    };
  }, [meetingId]);

  const handleRetranscribeComplete = useCallback(async () => {
    // Refetch transcripts to show the updated data
    if (onRefetchTranscripts) {
      await onRefetchTranscripts();
    }
  }, [onRefetchTranscripts]);

  const handleExportSubtitles = async (format: 'srt' | 'vtt') => {
    if (!meetingId || exportRequestRef.current) return;

    const request = new AbortController();
    exportRequestRef.current = request;
    setIsExporting(true);
    try {
      const transcripts = await readTranscriptsForExport(
        (offset, limit) => invoke<PaginatedTranscriptsResponse>(
          'api_get_meeting_transcripts',
          { meetingId, offset, limit },
        ),
        request.signal,
      );
      request.signal.throwIfAborted();

      const content = format === 'srt' ? transcriptsToSrt(transcripts) : transcriptsToVtt(transcripts);
      if (!content) {
        toast.error('No subtitles are available for this transcript.');
        return;
      }

      const result = await saveMeetingExport(
        format,
        sanitizeFilename(meetingTitle || 'Transcript', format),
        content,
      );
      if (result === 'saved' && !request.signal.aborted) {
        toast.success(`${format.toUpperCase()} subtitles saved`);
      }
    } catch {
      if (!request.signal.aborted) {
        toast.error('Could not export subtitles. Please try again.');
      }
    } finally {
      if (exportRequestRef.current === request) {
        exportRequestRef.current = null;
        setIsExporting(false);
      }
    }
  };

  return (
    <div className="flex items-center justify-center w-full gap-2">
      <ButtonGroup>
        <Button
          variant="outline"
          size="sm"
          className="px-2 @[22rem]:px-3"
          onClick={() => {
            Analytics.trackButtonClick('copy_transcript', 'meeting_details');
            onCopyTranscript();
          }}
          disabled={transcriptCount === 0}
          title={transcriptCount === 0 ? 'No transcript available' : 'Copy Transcript'}
        >
          <Copy />
          <span className="hidden @[22rem]:inline">Copy</span>
        </Button>

        <DropdownMenu>
          <DropdownMenuTrigger asChild>
            <Button
              variant="outline"
              size="sm"
              className="px-2 @[22rem]:px-3"
              disabled={!meetingId || transcriptCount === 0 || isExporting}
              aria-label="Export subtitles"
              aria-busy={isExporting}
              title={transcriptCount === 0 ? 'No transcript available' : 'Export subtitles'}
            >
              {isExporting ? <Loader2 className="animate-spin" /> : <Download />}
              <span className="hidden @[22rem]:inline">Subtitles</span>
            </Button>
          </DropdownMenuTrigger>
          <DropdownMenuContent align="end">
            <DropdownMenuItem onSelect={() => void handleExportSubtitles('srt')}>
              SubRip (.srt)
            </DropdownMenuItem>
            <DropdownMenuItem onSelect={() => void handleExportSubtitles('vtt')}>
              WebVTT (.vtt)
            </DropdownMenuItem>
          </DropdownMenuContent>
        </DropdownMenu>

        <Button
          size="sm"
          variant="outline"
          className="px-2 @[22rem]:px-4"
          onClick={() => {
            Analytics.trackButtonClick('open_recording_folder', 'meeting_details');
            onOpenMeetingFolder();
          }}
          title="Open Recording Folder"
        >
          <FolderOpen className="@[22rem]:mr-2" size={18} />
          <span className="hidden @[22rem]:inline">Recording</span>
        </Button>

        {betaFeatures.importAndRetranscribe && meetingId && meetingFolderPath && (
          <Button
            size="sm"
            variant="outline"
            className="bg-gradient-to-r from-blue-50 to-purple-50 hover:from-blue-100 hover:to-purple-100 border-blue-200 px-2 @[22rem]:px-4"
            disabled={isExporting}
            onClick={() => {
              Analytics.trackButtonClick('enhance_transcript', 'meeting_details');
              setShowRetranscribeDialog(true);
            }}
            title="Retranscribe to enhance your recorded audio"
          >
            <RefreshCw className="@[22rem]:mr-2" size={18} />
            <span className="hidden @[22rem]:inline">Enhance</span>
          </Button>
        )}
      </ButtonGroup>

      {betaFeatures.importAndRetranscribe && meetingId && meetingFolderPath && (
        <RetranscribeDialog
          open={showRetranscribeDialog}
          onOpenChange={setShowRetranscribeDialog}
          meetingId={meetingId}
          meetingFolderPath={meetingFolderPath}
          onComplete={handleRetranscribeComplete}
        />
      )}
    </div>
  );
}
