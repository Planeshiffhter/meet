import { invoke } from '@tauri-apps/api/core';

export type MeetingExportFormat = 'html' | 'md' | 'srt' | 'vtt';
export type MeetingExportResult = 'cancelled' | 'saved' | 'opened' | 'open_failed';

export function saveMeetingExport(
  format: MeetingExportFormat,
  filename: string,
  content: string,
  openAfterSave = false,
): Promise<MeetingExportResult> {
  return invoke('save_meeting_export', { format, filename, content, openAfterSave });
}

export function openMeetingFollowUp(mailtoUrl: string): Promise<void> {
  return invoke('open_meeting_follow_up', { mailtoUrl });
}
