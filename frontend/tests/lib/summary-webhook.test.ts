import { expect, test } from 'bun:test';
import {
  slackDestination,
  webhookPreview,
  fallbackWebhookMarkdown,
  webhookDestination,
} from '../../src/lib/summary-webhook';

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
  ])
    expect(webhookDestination(invalid)).toBeNull();
});

test('converts only visible legacy summary sections into Markdown', () => {
  expect(
    fallbackWebhookMarkdown({
      MeetingName: 'Planning',
      decisions: { title: 'Decisions', blocks: [{ content: 'Ship it' }] },
      _section_order: ['decisions'],
    } as Parameters<typeof fallbackWebhookMarkdown>[0]),
  ).toBe('## Decisions\n\n- Ship it');
});

test('clearing a dirty editor cannot restore saved text to the preview', async () => {
  const editor = {
    isDirty: true,
    getMarkdown: async ({ fallbackToSaved }: { fallbackToSaved: boolean }) => (fallbackToSaved ? 'Old' : ''),
  };
  expect(await webhookPreview(editor, { markdown: 'Old' })).toBe('');
});

test('Slack requires a specific incoming webhook destination', () => {
  expect(slackDestination('https://hooks.slack.com/services/T1/B2/secret')).toBe('hooks.slack.com');
  expect(slackDestination('https://hooks.slack.com/services/T1/B2/secret?')).toBeNull();
  expect(slackDestination('https://example.com/services/T1/B2/secret')).toBeNull();
});

test('a second edit to an empty summary never reuses a previous delivery', async () => {
  const saved = { markdown: 'Previous private summary' };
  const calls: boolean[] = [];
  let draft = 'Only this text may leave the app';
  const editor = {
    isDirty: true,
    getMarkdown: async ({ fallbackToSaved }: { fallbackToSaved: boolean }) => {
      calls.push(fallbackToSaved);
      return draft || (fallbackToSaved ? saved.markdown : '');
    },
  };
  expect(await webhookPreview(editor, saved)).toBe(draft);
  draft = '';
  expect(await webhookPreview(editor, saved)).toBe('');
  expect(calls).toEqual([false, false]);
});
