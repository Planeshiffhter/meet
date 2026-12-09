import type { MeetingSummary, Transcript } from '@/types';

export interface BrandedExportOptions {
  meetingTitle: string;
  meetingDate: string;
  summaryMarkdown: string;
  brandName?: string;
  preparedBy?: string;
  accentColor?: string;
  includeFooter?: boolean;
}

interface FollowUpEmailOptions {
  meetingTitle: string;
  meetingDate: string;
  summaryMarkdown: string;
  brandName?: string;
  senderName?: string;
}

const DEFAULT_ACCENT_COLOR = '#2563eb';
const DEFAULT_CUE_MS = 3000;
const DAY_MS = 86_400_000;
const MAX_MAILTO_LENGTH = 2000;

function toMilliseconds(seconds: number | undefined): number | undefined {
  if (typeof seconds !== 'number' || !Number.isFinite(seconds) || seconds < 0) {
    return undefined;
  }

  const milliseconds = Math.round(seconds * 1000);
  return milliseconds < Number.MAX_SAFE_INTEGER ? milliseconds : undefined;
}

function formatTimestamp(milliseconds: number, decimal: ',' | '.'): string {
  const hours = Math.floor(milliseconds / 3_600_000);
  const minutes = Math.floor(milliseconds / 60_000) % 60;
  const seconds = Math.floor(milliseconds / 1000) % 60;
  const whole = [hours, minutes, seconds].map((part) => String(part).padStart(2, '0'));
  return whole.join(':') + decimal + String(milliseconds % 1000).padStart(3, '0');
}

export function formatSrtTimestamp(seconds: number): string {
  return formatTimestamp(toMilliseconds(seconds) ?? 0, ',');
}

export function formatVttTimestamp(seconds: number): string {
  return formatTimestamp(toMilliseconds(seconds) ?? 0, '.');
}

type WallClock = {
  kind: 'date' | 'time';
  milliseconds: number;
};

function parseWallClock(timestamp: string): WallClock | undefined {
  if (/^\d{4}-\d{2}-\d{2}T/.test(timestamp)) {
    const milliseconds = Date.parse(timestamp);
    return Number.isFinite(milliseconds) ? { kind: 'date', milliseconds } : undefined;
  }
  const match = /^([01]\d|2[0-3]):([0-5]\d):([0-5]\d)(?:\.(\d{1,3}))?$/.exec(timestamp);
  if (match) {
    const [, hours, minutes, seconds, fraction = ''] = match;
    const milliseconds =
      1000 * (Number(hours) * 3600 + Number(minutes) * 60 + Number(seconds)) +
      Number(fraction.padEnd(3, '0'));
    return { kind: 'time', milliseconds };
  }
}

function resolveCues(transcripts: readonly Transcript[]) {
  const segments = transcripts
    .map((segment) => ({
      text: segment.text.replace(/\u0000/g, '').split(/\r\n?|\n/).map((line) => line.trim()).filter(Boolean).join('\n'),
      start: toMilliseconds(segment.audio_start_time),
      end: toMilliseconds(segment.audio_end_time),
      duration: toMilliseconds(segment.duration),
      wallClock: parseWallClock(segment.timestamp),
    }))
    .filter(({ text }) => text.length > 0);

  // Legacy transcripts stored wall-clock times. Pair those times with any known
  // recording offset, or use the first transcript cue as the recording origin.
  const anchors = new Map<WallClock['kind'], { milliseconds: number; hasRecordingOffset: boolean }>();
  for (const { wallClock, start } of segments) {
    if (!wallClock) continue;
    const anchor = anchors.get(wallClock.kind);
    if (!anchor || (!anchor.hasRecordingOffset && start !== undefined)) {
      anchors.set(wallClock.kind, {
        milliseconds: wallClock.milliseconds - (start ?? 0),
        hasRecordingOffset: start !== undefined,
      });
    }
  }

  const starts = segments.map(({ start, wallClock }) => {
    if (start !== undefined || !wallClock) return start;
    let relative = wallClock.milliseconds - anchors.get(wallClock.kind)!.milliseconds;
    if (wallClock.kind === 'time' && relative < -DAY_MS / 2) relative += DAY_MS;
    return relative >= 0 ? relative : undefined;
  });

  let cursor = 0;
  const cues = segments.map((segment, index) => {
    const start = starts[index] ?? cursor;
    const next = starts[index + 1];
    const estimate = next !== undefined && next > start
      ? Math.min(start + DEFAULT_CUE_MS, next)
      : start + DEFAULT_CUE_MS;
    const end = segment.end !== undefined && segment.end > start
      ? segment.end
      : segment.duration
        ? start + segment.duration
        : estimate;
    cursor = Math.max(cursor, end);
    return { start, end, text: segment.text };
  });

  return cues.sort((left, right) => left.start - right.start);
}

export function transcriptsToSrt(transcripts: readonly Transcript[]): string {
  const cues = resolveCues(transcripts).map(({ start, end, text }, index) =>
    `${index + 1}\n${formatTimestamp(start, ',')} --> ${formatTimestamp(end, ',')}\n${text}`
  );
  return cues.length ? cues.join('\n\n') + '\n' : '';
}

export function transcriptsToVtt(transcripts: readonly Transcript[]): string {
  const cues = resolveCues(transcripts).map(({ start, end, text }) =>
    `${formatTimestamp(start, '.')} --> ${formatTimestamp(end, '.')}\n${escapeHtml(text)}`
  );
  return cues.length ? 'WEBVTT\n\n' + cues.join('\n\n') + '\n' : '';
}

export function extractSummaryMarkdown(
  summary: MeetingSummary | null,
  editorMarkdown?: string,
): string {
  const liveMarkdown = editorMarkdown?.trim();
  if (liveMarkdown) return liveMarkdown;
  if (!summary) return '';

  if (typeof summary.markdown === 'string' && summary.markdown.trim()) {
    return summary.markdown.trim();
  }

  const preferredOrder = Array.isArray(summary._section_order)
    ? summary._section_order.filter((name): name is string => typeof name === 'string')
    : [];
  const keys = new Set([...preferredOrder, ...Object.keys(summary)]);
  const sections: string[] = [];
  for (const key of keys) {
    if (!Object.prototype.hasOwnProperty.call(summary, key)) continue;
    const section = summary[key];
    if (!section || typeof section.title !== 'string' || !Array.isArray(section.blocks)) continue;
    const lines = section.blocks.flatMap((block: unknown) => {
      if (
        !block || typeof block !== 'object' || !('content' in block) ||
        typeof block.content !== 'string' || !block.content.trim()
      ) return [];
      return [`- ${block.content.trim()}`];
    });
    if (lines.length) sections.push(`## ${section.title}\n\n${lines.join('\n')}`);
  }
  return sections.join('\n\n');
}

function escapeHtml(value: string): string {
  return value.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;').replace(/'/g, '&#39;');
}

function singleLine(value: string): string {
  return value.replace(/[\x00-\x20\x7F-\x9F\u2028\u2029]+/g, ' ').trim();
}

function escapeMarkdownLabel(value: string): string {
  return singleLine(value).replace(/[\\`*_[\]<>]/g, '\\$&');
}

function formatInlineMarkdown(value: string): string {
  // Render only known text formatting after escaping every user-supplied character.
  return escapeHtml(value).replace(
    /`([^`\n]+)`|\*\*(.+?)\*\*|\*([^*]+?)\*/g,
    (_match, code: string | undefined, bold: string | undefined, emphasis: string | undefined) => {
      if (code !== undefined) return `<code>${code}</code>`;
      if (bold !== undefined) return `<strong>${bold}</strong>`;
      return `<em>${emphasis}</em>`;
    },
  );
}

function readTableCells(line: string): string[] | undefined {
  const cells: string[] = [];
  let cell = '';
  for (let i = 0; i < line.length; i++) {
    if (line[i] === '\\' && line[i + 1] === '|') {
      cell += '|';
      i++;
    } else if (line[i] === '|') {
      cells.push(cell.trim());
      cell = '';
    } else {
      cell += line[i];
    }
  }
  if (!cells.length) return undefined;
  if (line.startsWith('|')) cells.shift();
  if (cell || !line.endsWith('|')) cells.push(cell.trim());
  return cells;
}

function markdownToReportHtml(markdown: string): string {
  const lines = markdown.split(/\r\n?|\n/).map((line) => line.trim());
  const html: string[] = [];
  let list: 'ul' | 'ol' | undefined;

  const closeList = () => {
    if (list) html.push(`</${list}>`);
    list = undefined;
  };

  for (let index = 0; index < lines.length; index++) {
    const line = lines[index];
    const header = readTableCells(line);
    const divider = header?.length ? readTableCells(lines[index + 1] ?? '') : undefined;
    if (header && divider?.length === header.length && divider.every((cell) => /^:?-{3,}:?$/.test(cell))) {
      closeList();
      html.push(`<table><thead><tr>${header.map((cell) => `<th>${formatInlineMarkdown(cell)}</th>`).join('')}</tr></thead><tbody>`);
      index++;
      for (let cells = readTableCells(lines[index + 1] ?? ''); cells?.length === header.length;
        cells = readTableCells(lines[index + 1] ?? '')) {
        html.push(`<tr>${cells.map((cell) => `<td>${formatInlineMarkdown(cell)}</td>`).join('')}</tr>`);
        index++;
      }
      html.push('</tbody></table>');
      continue;
    }

    const listItem = /^([-*+]|\d+[.)])\s+(.+)$/.exec(line);
    if (listItem) {
      const type = /^\d/.test(listItem[1]) ? 'ol' : 'ul';
      if (list !== type) {
        closeList();
        list = type;
        html.push(`<${type}>`);
      }
      html.push(`<li>${formatInlineMarkdown(listItem[2])}</li>`);
      continue;
    }

    closeList();
    if (!line) continue;
    const heading = /^(#{1,6})\s+(.+)$/.exec(line);
    if (heading) {
      const level = Math.min(6, heading[1].length + 1);
      html.push(`<h${level}>${formatInlineMarkdown(heading[2])}</h${level}>`);
    } else {
      html.push(`<p>${formatInlineMarkdown(line)}</p>`);
    }
  }

  closeList();
  return html.join('\n');
}

export function buildBrandedReportMarkdown({
  meetingTitle,
  meetingDate,
  summaryMarkdown,
  brandName,
  preparedBy,
  includeFooter = true,
}: BrandedExportOptions): string {
  const header = [
    brandName?.trim() ? `**${escapeMarkdownLabel(brandName)}**` : '',
    `# ${escapeMarkdownLabel(meetingTitle) || 'Meeting Summary'}`,
  ].filter(Boolean).join('\n\n');
  const metadata = [
    meetingDate.trim() ? `**Date:** ${escapeMarkdownLabel(meetingDate)}` : '',
    preparedBy?.trim() ? `**Prepared by:** ${escapeMarkdownLabel(preparedBy)}` : '',
  ].filter(Boolean).join('  \n');
  const parts = [header, metadata, summaryMarkdown.trim()].filter(Boolean);
  if (includeFooter) {
    parts.push(brandName?.trim() ? `*Prepared for ${escapeMarkdownLabel(brandName)}*` : '*Generated with Meet*');
  }
  return parts.join('\n\n') + '\n';
}

export function buildBrandedReportHtml({
  meetingTitle,
  meetingDate,
  summaryMarkdown,
  brandName,
  preparedBy,
  accentColor,
  includeFooter = true,
}: BrandedExportOptions): string {
  const accent = /^#[0-9a-f]{6}$/i.test(accentColor ?? '') ? accentColor : DEFAULT_ACCENT_COLOR;
  const title = escapeHtml(meetingTitle.trim() || 'Meeting Summary');
  const brand = escapeHtml(brandName?.trim() ?? '');
  const author = escapeHtml(preparedBy?.trim() ?? '');
  const date = escapeHtml(meetingDate.trim());

  return `<!doctype html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'">
  <title>${title}</title>
  <style>
    :root { --accent: ${accent}; }
    body { margin: 0; padding: 2rem 1rem; background: #f1f5f9; color: #111827;
      font: 1rem/1.6 system-ui, sans-serif; overflow-wrap: anywhere; }
    article { max-width: 46rem; margin: auto; padding: clamp(1rem, 4vw, 3rem);
      border-top: .35rem solid var(--accent); background: #fff; border-radius: .5rem; }
    h1, h2, h3, h4, h5, h6 { line-height: 1.25; break-after: avoid; }
    h1 { margin: .4rem 0; }
    .brand { font-weight: 700; }
    .meta, footer { color: #475569; font-size: .9em; }
    main, footer { border-top: 1px solid #cbd5e1; margin-top: 1.5rem; padding-top: 1rem; }
    code { background: #f1f5f9; padding: .1em .25em; }
    table { border-collapse: collapse; width: 100%; }
    th, td { padding: .3rem .6rem; text-align: start; border: 1px solid #cbd5e1; }
    @media print {
      body { background: white; padding: 0; }
      article { margin: 0; padding: 1rem 0; max-width: none; border-radius: 0;
        print-color-adjust: exact; -webkit-print-color-adjust: exact; }
    }
  </style>
</head>
<body>
  <article>
    ${brand ? `<div class="brand">${brand}</div>` : ''}
    <h1>${title}</h1>
    ${date ? `<div class="meta"><strong>Date:</strong> ${date}</div>` : ''}
    ${author ? `<div class="meta"><strong>Prepared by:</strong> ${author}</div>` : ''}
    <main>
      ${markdownToReportHtml(summaryMarkdown)}
    </main>
    ${includeFooter ? `<footer>${brand ? `Prepared for ${brand}` : 'Generated with Meet'}</footer>` : ''}
  </article>
</body>
</html>`;
}

function encodeMailField(value: string): string {
  // Round-trip through UTF-8 so an unpaired surrogate cannot abort encoding.
  return encodeURIComponent(new TextDecoder('utf-8', { ignoreBOM: true }).decode(new TextEncoder().encode(value)));
}

export function buildMailtoUrl(subject: string, body: string): string | null {
  const normalized = body.replace(/\r\n?|\n/g, '\r\n').replace(/[\x00-\x08\x0B\x0C\x0E-\x1F\x7F]/g, '');
  const url = `mailto:?subject=${encodeMailField(singleLine(subject))}&body=${encodeMailField(normalized)}`;
  return url.length <= MAX_MAILTO_LENGTH ? url : null;
}

export function buildFollowUpEmail({
  meetingTitle,
  meetingDate,
  summaryMarkdown,
  brandName,
  senderName,
}: FollowUpEmailOptions) {
  const title = singleLine(meetingTitle) || 'Our meeting';
  const date = singleLine(meetingDate);
  const subject = `Follow-up: ${title}${date ? ` (${date})` : ''}`;
  const recap = summaryMarkdown
    .replace(/^#{1,6}[ \t]+(.+)$/gm, (_match, heading: string) => `${heading.trim()}:`)
    .replace(/\*\*(.+?)\*\*|\*(.+?)\*|`([^`]+)`/g, (_match, bold, emphasis, code) => bold ?? emphasis ?? code)
    .trim();
  const signOff = ['Best regards,', senderName?.trim(), brandName?.trim()].filter(Boolean).join('\n');
  const body = [
    'Hi everyone,',
    `Thanks for joining ${title}${date ? ` on ${date}` : ''}. Here’s the recap:`,
    recap,
    'Please let me know if I missed anything or if any action items need updating.',
    signOff,
  ].filter(Boolean).join('\n\n');

  return { subject, body, mailtoUrl: buildMailtoUrl(subject, body) };
}

export function sanitizeFilename(title: string, extension: string): string {
  const separators = new RegExp('[^\\p{L}\\p{M}\\p{N}]+', 'gu');
  const normalized = title.normalize('NFC').toLowerCase().replace(separators, '-').replace(/^-|-$/g, '');
  const base = Array.from(normalized).slice(0, 60).join('').replace(/-$/, '') || 'meeting';
  const safeBase = /^(?:con|prn|aux|nul|com[0-9]|lpt[0-9])$/i.test(base) ? `meeting-${base}` : base;
  const suffix = extension.replace(/[^a-z0-9]/gi, '');
  return suffix ? `${safeBase}.${suffix}` : safeBase;
}
