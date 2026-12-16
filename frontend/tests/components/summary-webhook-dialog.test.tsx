import React from 'react';
import { afterAll, afterEach, expect, mock, test } from 'bun:test';
import { act, create, type ReactTestRenderer } from 'react-test-renderer';

const originals = await Promise.all(
  ['@tauri-apps/api/core', 'sonner', '../../src/components/ui/dialog'].map(async (path) =>
    [path, { ...await import(path) }] as const),
);
afterAll(() => { for (const [path, exports] of originals) mock.module(path, () => exports); });

let deliver: () => Promise<number> = async () => 204;
const invoke = mock(async (_command: string, _params: unknown) => deliver());
const success = mock((_message: string) => {});
mock.module('@tauri-apps/api/core', () => ({ ...originals[0][1], invoke }));
mock.module('sonner', () => ({ ...originals[1][1], toast: { success } }));

const Section = ({ children }: { children?: React.ReactNode }) => <div>{children}</div>;
const Dialog = ({ children }: { children?: React.ReactNode; open: boolean; onOpenChange: (open: boolean) => void }) =>
  <div>{children}</div>;
mock.module('../../src/components/ui/dialog', () => ({
  Dialog, DialogContent: Section, DialogDescription: Section, DialogFooter: Section,
  DialogHeader: Section, DialogTitle: Section, DialogTrigger: Section,
}));

const { SummaryWebhookDialog } = await import('../../src/components/MeetingDetails/SummaryWebhookDialog');

let renderer: ReactTestRenderer;
afterEach(() => {
  act(() => renderer.unmount());
  invoke.mockClear();
  success.mockClear();
  deliver = async () => 204;
});

const change = (value: string) => ({ currentTarget: { value } });
const sendButton = () => renderer.root.findAllByType('button').at(-1)!;
const urlInput = () => renderer.root.findByProps({ type: 'password' });
async function openPreview() {
  await act(async () => {
    renderer = create(<SummaryWebhookDialog meetingTitle="Planning" readMarkdown={async () => 'Original summary'} />);
  });
  await act(async () => renderer.root.findByType(Dialog).props.onOpenChange(true));
}

test('sends only the reviewed draft after explicit confirmation', async () => {
  await openPreview();
  expect(invoke).not.toHaveBeenCalled();
  expect(sendButton().props.disabled).toBe(true);
  expect(renderer.root.findByType('textarea').props.value).toBe('Original summary');

  act(() => urlInput().props.onChange(change('http://example.test/insecure')));
  expect(sendButton().props.disabled).toBe(true);
  act(() => {
    urlInput().props.onChange(change('https://example.test/private-token'));
    renderer.root.findByType('textarea').props.onChange(change('Reviewed summary'));
  });
  expect(invoke).not.toHaveBeenCalled();
  const click = sendButton().props.onClick;
  await act(async () => { click(); click(); });
  expect(invoke.mock.calls).toEqual([['send_summary_webhook', {
    endpoint: 'https://example.test/private-token',
    payload: { meetingTitle: 'Planning', summaryMarkdown: 'Reviewed summary' },
  }]]);
  expect(success).toHaveBeenCalledTimes(1);
  expect(urlInput().props.value).toBe('');
});

test('keeps the preview on failure without showing transport details or retrying', async () => {
  deliver = async () => { throw new Error('https://example.test/private-token'); };
  await openPreview();
  act(() => urlInput().props.onChange(change('https://example.test/private-token')));
  await act(async () => sendButton().props.onClick());
  const alert = renderer.root.findByProps({ role: 'alert' });
  expect(alert.children.join('')).toContain('Delivery could not be confirmed');
  expect(alert.children.join('')).not.toContain('private-token');
  expect(renderer.root.findByType('textarea').props.value).toBe('Original summary');
  expect(invoke).toHaveBeenCalledTimes(1);
  expect(success).not.toHaveBeenCalled();
});

test('Slack requires explicit selection and clears the previous destination', async () => {
  await openPreview();
  act(() => urlInput().props.onChange(change('https://example.test/webhook')));
  act(() => renderer.root.findByType('select').props.onChange(change('slack')));
  expect(urlInput().props.value).toBe('');
  act(() => urlInput().props.onChange(change('https://example.test/webhook')));
  expect(sendButton().props.disabled).toBe(true);
  const endpoint = 'https://hooks.slack.com/services/T1/B2/secret';
  act(() => urlInput().props.onChange(change(endpoint)));
  await act(async () => sendButton().props.onClick());
  expect(invoke.mock.calls).toEqual([['send_summary_webhook', {
    endpoint, format: 'slack',
    payload: { meetingTitle: 'Planning', summaryMarkdown: 'Original summary' },
  }]]);
});
