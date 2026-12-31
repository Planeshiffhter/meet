import { expect, mock, test } from 'bun:test';
import { act, create, type ReactTestRenderer } from 'react-test-renderer';

let recording = false;
let rejectSave = false;
const original = {
  device_selection_version: [2, 1],
  save_folder: '/synthetic',
  auto_save: false,
  file_format: 'mp4',
  preferred_mic_device: 'microphone-2',
  preferred_system_device: 'speaker-1',
};
let saved: typeof original & { echo_cancellation?: boolean } = original;
const write = mock(async (command: string, payload?: { preferences: typeof saved }) => {
  if (command === 'get_recording_preferences') return saved;
  if (command !== 'set_recording_preferences' || !payload) throw new Error('Unexpected native operation');
  if (rejectSave) throw new Error('Write denied');
  saved = payload.preferences;
});
const sync = mock(() => {});
const success = mock(() => {});
const failure = mock(() => {});
mock.module('@tauri-apps/api/core', () => ({ invoke: write }));
mock.module('@tauri-apps/plugin-store', () => ({ Store: { load: async () => ({ get: async () => true }) } }));
mock.module('../../src/contexts/RecordingStateContext', () => ({
  useRecordingState: () => ({ isRecording: recording }),
}));
mock.module('../../src/contexts/ConfigContext', () => ({ useConfig: () => ({ setSelectedDevices: sync }) }));
mock.module('../../src/components/DeviceSelection', () => ({ DeviceSelection: () => null }));
mock.module('../../src/components/ui/switch', () => ({ Switch: () => null }));
mock.module('../../src/lib/analytics', () => ({ default: { track: async () => {} } }));
mock.module('../../src/lib/audioDevices', () => ({ cachedDeviceLabel: (id: string) => id }));
mock.module('sonner', () => ({ toast: { success, error: failure } }));
const { RecordingSettings } = await import('../../src/components/RecordingSettings');

test('echo stays off for legacy preferences, retains both devices and does not report a rejected save as successful', async () => {
  const onSave = mock(() => {});
  let view!: ReactTestRenderer;
  await act(async () => {
    view = create(<RecordingSettings onSave={onSave} />);
  });
  const echo = () => view.root.findByProps({ id: 'recording-echo-cancellation' }).props;
  try {
    expect(echo().checked).toBe(false);
    expect(write.mock.calls).toEqual([['get_recording_preferences']]);
    await act(async () => {
      echo().onCheckedChange(true);
    });
    expect(write.mock.calls[1]).toEqual([
      'set_recording_preferences',
      { preferences: { ...original, echo_cancellation: true } },
    ]);
    expect(echo().checked).toBe(true);
    expect(sync).toHaveBeenCalledWith({ micDevice: 'microphone-2', systemDevice: 'speaker-1' });
    expect(onSave).toHaveBeenCalledWith({ ...original, echo_cancellation: true });
    recording = true;
    act(() => {
      view.update(<RecordingSettings onSave={onSave} />);
    });
    expect(echo().disabled).toBe(true);
    recording = false;
    act(() => {
      view.update(<RecordingSettings onSave={onSave} />);
    });
    expect(echo().disabled).toBe(false);
    rejectSave = true;
    await act(async () => {
      echo().onCheckedChange(false);
    });
    expect(failure).toHaveBeenCalledWith('Failed to save recording preferences', {
      description: 'Write denied',
    });
    expect(success).toHaveBeenCalledTimes(1);
    expect(onSave).toHaveBeenCalledTimes(1);
    expect(echo().checked).toBe(true);
  } finally {
    act(() => {
      view.unmount();
    });
  }
});
