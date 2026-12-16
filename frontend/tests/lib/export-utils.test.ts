import { describe, expect, test } from 'bun:test';
import type { Transcript } from '../../src/types';
import {
  buildBrandedReportHtml,
  buildBrandedReportMarkdown,
  buildFollowUpEmail,
  buildMailtoUrl,
  extractSummaryMarkdown,
  formatSrtTimestamp,
  formatVttTimestamp,
  sanitizeFilename,
  transcriptsToSrt,
  transcriptsToVtt,
} from '../../src/lib/export-utils';

function transcript(text: string, timestamp: string, timing: Partial<Transcript> = {}): Transcript {
  return { id: text, text, timestamp, ...timing };
}

describe('subtitle formatting', () => {
  test('normalizes invalid positions and rounds timestamps across minute boundaries', () => {
    expect(formatSrtTimestamp(NaN)).toBe('00:00:00,000');
    expect(formatVttTimestamp(-1)).toBe('00:00:00.000');
    expect(formatSrtTimestamp(59.9998)).toBe('00:01:00,000');
    expect(formatVttTimestamp(3661.5)).toBe('01:01:01.500');
  });

  test('sorts cue positions and anchors legacy times to known recording offsets', () => {
    const segments = [
      transcript('Current', '12:00:05', { audio_start_time: 5, audio_end_time: 7 }),
      transcript('Legacy', '12:00:01', { duration: 1 }),
      transcript('   ', '12:00:02'),
    ];
    expect(transcriptsToSrt(segments)).toBe(
      '1\n00:00:01,000 --> 00:00:02,000\nLegacy\n\n2\n00:00:05,000 --> 00:00:07,000\nCurrent\n',
    );
  });

  test('estimates missing timing and derives relative times across midnight', () => {
    const segments = [
      transcript('Before midnight', '23:59:59.500'),
      transcript('After midnight', '00:00:00.500'),
      transcript('Unknown time', ''),
    ];
    expect(transcriptsToVtt(segments)).toBe(
      'WEBVTT\n\n' +
      '00:00:00.000 --> 00:00:01.000\nBefore midnight\n\n' +
      '00:00:01.000 --> 00:00:04.000\nAfter midnight\n\n' +
      '00:00:04.000 --> 00:00:07.000\nUnknown time\n',
    );
  });

  test('keeps cue text in one block and escapes WebVTT markup', () => {
    const segments = [transcript('Text\r\n\r\n<v Speaker>& -->', '', { duration: 2 })];
    const output = transcriptsToVtt(segments);
    expect(output).toContain('Text\n&lt;v Speaker&gt;&amp; --&gt;\n');
    expect(output.split('\n\n')).toHaveLength(2);
  });

  test('reports an empty result when no cue can be exported', () => {
    const segments = [transcript('\n \t', '12:00:00')];
    expect(transcriptsToSrt(segments)).toBe('');
    expect(transcriptsToVtt(segments)).toBe('');
  });
});

describe('branded reporting', () => {
  test('prefers the latest editor text and preserves legacy section order', () => {
    expect(extractSummaryMarkdown({ markdown: '# Saved' }, '# Edited')).toBe('# Edited');
    expect(extractSummaryMarkdown({ markdown: '# Saved' })).toBe('# Saved');
    expect(extractSummaryMarkdown({
      _section_order: ['decisions', 'missing', 'overview', 'overview'],
      overview: { title: 'Overview', blocks: [{ content: 'Keep moving' }] },
      decisions: { title: 'Decisions', blocks: [null, 'bad data', { content: 'Ship v1' }] },
      malformed: { title: 'Ignored', blocks: {} },
    })).toBe('## Decisions\n\n- Ship v1\n\n## Overview\n\n- Keep moving');
  });

  test('renders an inert printable report with headings, lists and table cells', () => {
    const html = buildBrandedReportHtml({
      meetingTitle: '</title><script>alert(1)</script>',
      meetingDate: '9 December 2026',
      brandName: 'Acme & Co',
      preparedBy: 'Person <person@example.com>',
      accentColor: '#10b981',
      summaryMarkdown: [
        '# Recap', '- **Ship** `v1`',
        '<img src="https://example.com/private" onerror="alert(1)">',
        '| Owner | Action |',
        '| :--- | ---: |',
        '| A \\| B | <svg onload=alert(1)> |',
      ].join('\n'),
    });
    expect(html).toContain('Content-Security-Policy');
    expect(html).toContain("default-src 'none'");
    expect(html).toContain('@media print');
    expect(html).toContain('--accent: #10b981;');
    expect(html).toContain('&lt;/title&gt;&lt;script&gt;');
    expect(html).toContain('Acme &amp; Co');
    expect(html).toContain('&lt;person@example.com&gt;');
    expect(html).toContain('<h2>Recap</h2>');
    expect(html).toContain('<li><strong>Ship</strong> <code>v1</code></li>');
    expect(html).toContain('<th>Owner</th><th>Action</th>');
    expect(html).toContain('<td>A | B</td>');
    expect(html).not.toMatch(/<(?:script|img|svg|iframe|a\b)/);
  });

  test('renders Markdown metadata as literal text and allows omitting the footer', () => {
    const report = buildBrandedReportMarkdown({
      meetingTitle: 'Client\n[Kickoff]',
      meetingDate: '9 December 2026',
      summaryMarkdown: '## Action Items\n- Follow up',
      preparedBy: '*Pat*',
      includeFooter: false,
    });
    expect(report).toContain('# Client \\[Kickoff\\]');
    expect(report).toContain('**Prepared by:** \\*Pat\\*');
    expect(report).toContain('## Action Items\n- Follow up');
    expect(report).not.toContain('Generated with Meet');
  });

  test('rejects unsafe accent colors', () => {
    const marker = '</style><script>cssBreakout()</script>';
    const report = buildBrandedReportHtml({
      meetingTitle: 'Report', meetingDate: '', summaryMarkdown: 'Content', accentColor: marker,
    });
    expect(report).toContain('--accent: #2563eb;');
    expect(report).not.toContain('cssBreakout');
  });
});

describe('follow-up email', () => {
  test('includes the meeting details, recap, and action items in the draft', () => {
    const draft = buildFollowUpEmail({
      meetingTitle: 'Weekly sync',
      meetingDate: '9 December 2026',
      summaryMarkdown: '## Action items\n- **Alice** to send the proposal',
      senderName: 'Sam',
      brandName: 'Acme',
    });
    expect(draft.subject).toBe('Follow-up: Weekly sync (9 December 2026)');
    expect(draft.body).toContain('Action items:\n- Alice to send the proposal');
    expect(draft.body).toContain('Best regards,\nSam\nAcme');
    expect(draft.mailtoUrl).toStartWith('mailto:?subject=');
  });

  test('encodes edited text as two fields and keeps the subject on one line', () => {
    const link = buildMailtoUrl('Notes\r\nBcc: test@example.com', 'First\nSecond &bcc=bad@example.com #');
    const url = new URL(link!);
    expect(url.pathname).toBe('');
    expect(url.hash).toBe('');
    expect([...url.searchParams.keys()]).toEqual(['subject', 'body']);
    expect(url.searchParams.get('subject')).toBe('Notes Bcc: test@example.com');
    expect(url.searchParams.get('body')).toBe('First\r\nSecond &bcc=bad@example.com #');
  });

  test('keeps the complete draft when its encoded URL would be too long', () => {
    const content = '🗒️'.repeat(400);
    const draft = buildFollowUpEmail({ meetingTitle: 'Call', meetingDate: '', summaryMarkdown: content });
    expect(draft.mailtoUrl).toBeNull();
    expect(draft.body).toContain(content);
    expect(buildMailtoUrl('Bad \uD800 surrogate', 'Message')).toContain('%EF%BF%BD');
  });
});

test('builds usable export filenames across platforms', () => {
  expect(sanitizeFilename('Q4 Client / Final!', 'srt')).toBe('q4-client-final.srt');
  expect(sanitizeFilename('Réunion', 'html')).toBe('réunion.html');
  expect(sanitizeFilename('CON', '.vtt')).toBe('meeting-con.vtt');
  expect(sanitizeFilename(' / ', 'md')).toBe('meeting.md');
});
