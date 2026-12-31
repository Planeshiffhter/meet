import { expect, test } from 'bun:test';
import { act, create, type ReactTestRenderer } from 'react-test-renderer';
import { MeetFeatureOpsClient, readEvents, validatedBase } from '../../src/components/MeetFeatureOpsClient';

test('operations accepts loopback or HTTPS and rejects unsafe credential destinations', () => {
  expect(validatedBase('http://127.0.0.1:3100')).toBe('http://127.0.0.1:3100');
  expect(validatedBase('https://ops.example.org/')).toBe('https://ops.example.org');
  for (const value of [
    'http://ops.example.org',
    'https://user@ops.example.org',
    'https://ops.example.org/?token=a',
    'http://127.0.0.1:3101',
  ])
    expect(() => validatedBase(value)).toThrow();
});

test('operations assembles split UTF-8 events and retains the reconnect cursor', async () => {
  const data = new TextEncoder().encode(
    ': heartbeat\n\nid: first\r\ndata: café\r\n\r\nid: second\ndata: two\n\n',
  );
  const frames: string[] = [];
  const stream = new ReadableStream<Uint8Array>({
    start(controller) {
      for (const b of data) controller.enqueue(Uint8Array.of(b));
      controller.close();
    },
  });
  await expect(readEvents(stream, (id, frame) => frames.push(`${id}=${frame}`))).rejects.toThrow('Reconnect');
  expect(frames).toEqual(['first=id: first\ndata: café', 'second=id: second\ndata: two']);
});

test('operations removes the active editor and tenant payload when clearing a session', async () => {
  let view: ReactTestRenderer | undefined;
  await act(async () => {
    view = create(
      <MeetFeatureOpsClient
        featureId="test"
        title="Pipelines"
        endpoint="/api/v2/meet/pipelines"
        aliasEndpoint="/api/v2/meet/ops-pipelines"
        defaultCreatePayload={{ name: 'initial' }}
        defaultPatchPayload={{ name: 'replace' }}
      />,
    );
  });
  if (!view) throw new Error('Missing view');
  const tree = view;
  const credential = tree.root.findByType('input');
  expect(tree.root.findAllByType('textarea')).toHaveLength(0);
  await act(async () => {
    credential.props.onChange({ target: { value: 'session-a' } });
  });
  await act(async () => {
    tree.root.findAllByType('textarea')[0].props.onChange({ target: { value: 'private draft' } });
  });
  await act(async () => {
    tree.root.findAllByType('button')[0].props.onClick();
  });
  expect(tree.root.findAllByType('textarea')).toHaveLength(0);
  expect(credential.props.value).toBe('');
  await act(async () => {
    credential.props.onChange({ target: { value: 'session-b' } });
  });
  expect(tree.root.findAllByType('textarea')[0].props.value).toContain('initial');
  expect(JSON.stringify(tree.toJSON())).not.toContain('private draft');
  await act(async () => tree.unmount());
});
