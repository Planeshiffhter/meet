import { expect, test } from 'bun:test';
import { fallbackWebhookMarkdown, webhookDestination } from '../../src/lib/summary-webhook';

test('shows the HTTPS address without exposing the token-bearing path or query', () => {
  expect(webhookDestination(' https://example.test:8443/path-secret?key=secret ')).toBe('example.test:8443');
  for (const invalid of [
    'http://example.test/send',
    'https:example.test/send',
    'https:///example.test/send',
    'https://user:secret@example.test/send',
    'https://@example.test/send',
    'https://example.test/send#',
    'https://example.test/a b',
  ]) expect(webhookDestination(invalid)).toBeNull();
});

test('converts only visible legacy summary sections into Markdown', () => {
  expect(fallbackWebhookMarkdown({
    MeetingName: 'Planning',
    decisions: { title: 'Decisions', blocks: [{ content: 'Ship it' }] },
    _section_order: ['decisions'],
  } as Parameters<typeof fallbackWebhookMarkdown>[0])).toBe('## Decisions\n\n- Ship it');
});
