import { afterAll, expect, mock, test } from 'bun:test';
import { act, create, type ReactTestRenderer } from 'react-test-renderer';

const core = { ...(await import('@tauri-apps/api/core')) };
const invoke = mock(async (command: string, args?: { phrases: string[] }) => {
  if (command === 'get_transcription_vocabulary') {
    if (invoke.mock.calls.length === 1) throw new Error('Unreadable vocabulary');
    return ['Previous term'];
  }
  if (command !== 'set_transcription_vocabulary' || !args) throw new Error('Unexpected invocation');
  if (args.phrases.includes('invalid')) throw new Error('Rejected phrase');
  return [...new Set(args.phrases)];
});
mock.module('@tauri-apps/api/core', () => ({ ...core, invoke }));
afterAll(() => {
  mock.module('@tauri-apps/api/core', () => core);
});
const { TranscriptionVocabulary } = await import('../../src/components/TranscriptionVocabulary');

test('failed reads require explicit retry, rejected saves preserve edits and clearing persists an empty list', async () => {
  let view!: ReactTestRenderer;
  await act(async () => {
    view = create(<TranscriptionVocabulary />);
  });
  const input = () => view.root.findByType('textarea').props;
  const button = () => view.root.findByType('button');
  const click = async () => {
    await act(async () => {
      button().props.onClick();
    });
  };
  const edit = (value: string) =>
    act(() => {
      input().onChange({ target: { value } });
    });
  try {
    expect(input().disabled).toBe(true);
    expect(view.root.findByProps({ role: 'alert' }).children.join('')).toContain('Unreadable vocabulary');
    expect(button().children).toEqual(['Retry']);
    expect(invoke).toHaveBeenCalledTimes(1);
    await click();
    expect(input().value).toBe('Previous term');
    expect(button().props.disabled).toBe(true);
    edit('invalid');
    await click();
    expect(input().value).toBe('invalid');
    expect(view.root.findByProps({ role: 'alert' }).children.join('')).toContain('Rejected phrase');
    expect(view.root.findAllByType('output')).toHaveLength(0);
    edit('  First term\r\n\nSecond\nFirst term ');
    await click();
    expect(input().value).toBe('First term\nSecond');
    expect(button().props.disabled).toBe(true);
    expect(view.root.findByType('output').children).toEqual(['Vocabulary saved.']);
    edit('');
    await click();
    expect(input().value).toBe('');
    expect(view.root.findByType('output').children).toEqual(['Vocabulary cleared.']);
    expect(invoke.mock.calls).toEqual([
      ['get_transcription_vocabulary'],
      ['get_transcription_vocabulary'],
      ['set_transcription_vocabulary', { phrases: ['invalid'] }],
      ['set_transcription_vocabulary', { phrases: ['First term', 'Second', 'First term'] }],
      ['set_transcription_vocabulary', { phrases: [] }],
    ]);
  } finally {
    act(() => {
      view.unmount();
    });
  }
});
