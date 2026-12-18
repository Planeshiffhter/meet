import { afterAll, expect, mock, test } from 'bun:test';
import type { ReactNode } from 'react';
import { act, create, type ReactTestRenderer } from 'react-test-renderer';

const originals = await Promise.all(
  ['@tauri-apps/api/core', '@tauri-apps/api/event', '../../src/components/ui/dialog'].map(
    async (path) => [path, { ...(await import(path)) }] as const,
  ),
);
afterAll(() => {
  for (const [path, exports] of originals) mock.module(path, () => exports);
});

let changed: () => void;
let resolveProfiles: (profiles: { id: string; name: string }[]) => void;
const delayedProfiles = new Promise((resolve) => {
  resolveProfiles = resolve;
});
let unlockCount = 0;
const request = mock(async (command: string, _args?: unknown) => {
  if (command === 'voiceprint_status') return { enabled: true, modelInstalled: true };
  if (command === 'list_voiceprints') {
    unlockCount++;
    return unlockCount === 1 ? delayedProfiles : [{ id: 'new', name: 'Current speaker' }];
  }
  throw new Error('Unexpected native call');
});
mock.module('@tauri-apps/api/core', () => ({ ...originals[0][1], invoke: request }));
mock.module('@tauri-apps/api/event', () => ({
  ...originals[1][1],
  listen: async (event: string, callback: () => void) => {
    expect(event).toBe('voiceprints-changed');
    changed = callback;
    return () => {};
  },
}));
const Section = ({ children }: { children?: ReactNode }) => <div>{children}</div>;
mock.module('../../src/components/ui/dialog', () => ({
  Dialog: Section,
  DialogContent: Section,
  DialogDescription: Section,
  DialogFooter: Section,
  DialogHeader: Section,
  DialogTitle: Section,
}));
const { VoiceprintSettings } = await import('../../src/components/VoiceprintSettings');

test('a profile change between native unlock and delivery cannot reveal the stale names', async () => {
  let view!: ReactTestRenderer;
  await act(async () => {
    view = create(<VoiceprintSettings />);
  });
  const button = (label: string) =>
    view.root.findAllByType('button').find((node) => node.children.includes(label));
  try {
    act(() => {
      button('Unlock profile list')?.props.onClick();
    });
    act(() => {
      view.root.findByType('input').props.onChange({ target: { value: 'synthetic password' } });
    });
    let submitted!: Promise<void>;
    act(() => {
      submitted = view.root.findByType('form').props.onSubmit({ preventDefault() {} });
    });
    expect(request).toHaveBeenCalledWith('list_voiceprints', { passphrase: 'synthetic password' });
    await act(async () => {
      changed();
    });
    await act(async () => {
      resolveProfiles([{ id: 'removed', name: 'Revoked speaker' }]);
      await submitted;
    });
    expect(JSON.stringify(view.toJSON())).not.toContain('Revoked speaker');
    expect(view.root.findAllByType('input')).toHaveLength(0);
    expect(button('Unlock profile list')).toBeDefined();
    expect(button('Lock profile list')).toBeUndefined();

    // A stale result must be dropped without breaking a subsequent unlock.
    act(() => {
      button('Unlock profile list')?.props.onClick();
    });
    act(() => {
      view.root.findByType('input').props.onChange({ target: { value: 'another synthetic passphrase' } });
    });
    await act(async () => {
      await view.root.findByType('form').props.onSubmit({ preventDefault() {} });
    });
    expect(view.root.findByType('li').findByType('span').children).toEqual(['Current speaker']);
    expect(button('Lock profile list')).toBeDefined();
    await act(async () => {
      changed();
    });
    expect(view.root.findAllByType('li')).toHaveLength(0);

    // Browser validation is not the only line of defense before invoking native enrollment.
    act(() => {
      button('Enroll your voice')?.props.onClick();
    });
    await act(async () => {
      await view.root.findByType('form').props.onSubmit({ preventDefault() {} });
    });
    expect(view.root.findByProps({ role: 'alert' }).children).toEqual([
      'Confirm consent before choosing audio.',
    ]);
    expect(request.mock.calls.some(([command]) => command === 'enroll_voiceprint')).toBe(false);
  } finally {
    act(() => {
      view.unmount();
    });
  }
});
