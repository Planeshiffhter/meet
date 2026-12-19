# Local speech turn detection

Meet's Tauri commands accept a live stream of mono 16 kHz PCM. Silero detects speech activity. Smart Turn can prepare a score on a voiced frame ending in at least 2.5 ms of quiet. Without a prepared score, a clean pause starts scoring after 30 ms. A semantic boundary requires at least 60 ms of quiet. An uncertain result leaves the turn open until speech resumes or the configurable silence timeout passes. The service keeps up to eight seconds of audio context in memory and returns timestamps and an optional completion probability.

Download Smart Turn once with `install_turn_detection_model`. `turn_detection_model_installed` verifies the cached model using the pinned SHA-256. The model is Pipecat Smart Turn v3.2 CPU under BSD-2-Clause. [Pinned artifact](https://github.com/pipecat-ai/pipecat/blob/8ffe55125d16cd5260fb4decd8cab3857f5b2879/src/pipecat/audio/turn/smart_turn/data/smart-turn-v3.2-cpu.onnx)

## Timing and cancellation

A short quiet tail is only a scheduling hint. A prepared score expires on new sound or a continuation veto, and never advances the cursor. Preparation is limited to one attempt per 300 ms. If it fails, the ordinary pause check retries. On a full eight-second window the prediction excludes the oldest 30 ms so the context matches the next silent frame.

Only the turn detector runs Silero with one intra-op thread to reduce contention with Smart Turn. Recording and file transcription keep their existing thread counts. Inference runs on the current processing call. It can add computation when a speaker resumes. The 60 ms decision interval measures input audio. To measure actual latency, feed 480 samples every 30 ms, serialize calls for the same stream, and measure from the final audible sample through delivery of the result. Include queued work on earlier frames. Report distribution, sample count and hardware separately from model confidence.

## Tauri commands

| Command | Arguments | Result |
| --- | --- | --- |
| `open_turn_detection` | Optional `options` with `completionThreshold` and `silenceTimeoutMs` | Local stream ID |
| `push_turn_audio` | `streamId`, `startSample`, and 1 to 1,600 normalized PCM samples in `samples` | `nextSample` and zero or more `turns` |
| `finish_turn_detection` | `streamId`, `startSample` set to the last returned cursor | Returns the final chunk result and releases the stream on success |
| `close_turn_detection` | `streamId` | Cancels the stream and discards pending audio |

Start at sample zero, await each result, then use `nextSample` for the following chunk. Send 480-sample chunks for the quickest detection at the service's 30 ms frame size. One stream can be open at a time. Finish the stream when the audio source ends. A stale cursor leaves the stream open for retry. A final partial frame contributes only the samples received. An active turn that meets the speech minimum ends with `endOfStream` and a null probability. `completionThreshold` defaults to `0.85` and accepts `0.5` through `0.99`. `silenceTimeoutMs` defaults to `750` and accepts `400` through `3000`.

Each turn reports `startMs`, `speechEndMs`, `decisionMs`, `reason`, and `completionProbability`. All times are relative to the start of the PCM stream. A `semantic` result includes the model probability. A `silenceTimeout` result uses `null` for `completionProbability`. The difference between `decisionMs` and `speechEndMs` measures quiet audio observed by the detector. PCM arrival, IPC scheduling, and inference also contribute to actual end-to-end latency.

```ts
import { invoke } from '@tauri-apps/api/core';

type Turn = {
  startMs: number;
  speechEndMs: number;
  decisionMs: number;
  reason: 'semantic' | 'silenceTimeout' | 'endOfStream';
  completionProbability: number | null;
};

async function observeTurns(chunks: AsyncIterable<Float32Array>, onTurn: (turn: Turn) => void) {
  const streamId = await invoke<string>('open_turn_detection');
  let startSample = 0;
  let finished = false;
  try {
    for await (const samples of chunks) {
      const result = await invoke<{ nextSample: number; turns: Turn[] }>('push_turn_audio', {
        streamId,
        startSample,
        samples: Array.from(samples),
      });
      startSample = result.nextSample;
      result.turns.forEach(onTurn);
    }
    const last = await invoke<{ turns: Turn[] }>('finish_turn_detection', { streamId, startSample });
    finished = true;
    last.turns.forEach(onTurn);
  } finally {
    if (!finished) await invoke('close_turn_detection', { streamId });
  }
}
```

## Pause handling and turn-intent integration

Silero still processes every frame to maintain its recurrent state. Frames entirely at or below −60 dBFS count as quiet even if Silero is still responding to previous speech. The first silent 30 ms frame reuses a prepared score or starts inference if none is available. It still waits for two consecutive quiet frames before emitting a semantic boundary. If the second frame contains audible samples the detector scores the updated signal. Resuming speech cancels the pending decision. A gap of at least 300 ms below −60 dBFS separates phrases for model context when the newer phrase has at least 120 ms of signal span. The last audible sample ends the feature window, even if the input ends partway through a hop. The ONNX session enables the high-precision x86 quantization path to avoid AVX2 saturation changing the decision. These adjustments only affect inference. The PCM cursor and reported turn timestamps cover the original speech.

A caller with a text-based turn-intent decision can pass `turnIntent: "continuing"` on `push_turn_audio` to veto early completion. Supply the value on each chunk while the thought is unfinished. Decisions apply to frames completed by that call. A veto on either quiet frame suppresses the entire pause until speech resumes or the configured timeout expires. Omit the argument or use `"auto"` for normal acoustic detection. The caller cannot force an early boundary. Unknown intent values are rejected. This is a local hook for a future R38 caller. The app does not send transcripts or audio to R38.

## Reproducing the model tests

From the root of a prepared Linux build, run `bash scripts/verify-smart-turn.sh`. The command verifies the pinned model and synthetic clips, enables `smart-turn-model-tests` and runs the full turn suite. All four real-model tests must run with zero ignores. They check frame-level Silero parity, the score threshold, completed versus unfinished speech, and cancellation of a prepared score when speech resumes or either quiet frame carries a veto. The default offline library suite does not load the weights. To use a local model, set `MEET_TURN_TEST_DIR` to the folder containing `smart-turn-v3.2-cpu.onnx`.

The same command runs the 18 standalone Silero library tests, including the resampling and speech boundary cases. To reproduce just those tests run `bash scripts/verify-silero.sh` on Linux. The vendor checkout can contain Git LFS pointers. The script stages a temporary copy with the original audio from an immutable upstream commit and checks all six SHA-256 digests before running Cargo with the separate vendor lockfile. To run offline set `MEET_SILERO_AUDIO_DIR` to the absolute path of a directory with those six WAVs. A pointer, missing file or digest mismatch in an explicit directory fails verification.

The fixtures under `frontend/src-tauri/tests/fixtures/smart-turn` are synthetic eSpeak NG speech converted to 16 kHz mono little-endian float32 and losslessly compressed. They preserve the original failing inputs independent of the installed synthesizer version. The completed example says “Thank you for your time. Have a wonderful day.” with a pause between sentences. The incomplete example ends with “I think that we should probably go to the…”. These regressions cannot establish an end-to-end latency percentile, general cutoff reduction or R38 compatibility. Measure those separately using a labeled conversational corpus, real-time capture and representative devices.

## Replaying a completed turn through desktop IPC

Use a disposable profile with the verified model installed. Run the model tests above, then prepare the same synthetic example and launch the desktop app from the repository root.

```bash
fixture_dir=$(mktemp -d)
gzip -dc frontend/src-tauri/tests/fixtures/smart-turn/finished.f32.gz > "$fixture_dir/finished.f32"
echo "$fixture_dir/finished.f32"
pnpm --dir frontend run tauri:dev
```

In the desktop webview's developer console, run the following snippet and select only the printed file using the new file input. The replay checks the cursor, number of turns, reason, confidence and quiet interval. It measures wall time from the last audible sample through delivery of the IPC response.

```js
async function replayTurn(buffer) {
  const invoke = window.__TAURI_INTERNALS__.invoke;
  const input = new Float32Array(buffer);
  let last = input.length;
  while (last && Math.abs(input[last - 1]) <= Math.fround(0.001)) last--;
  if (!last) throw new Error('No audible samples');
  const pcm = new Float32Array(input.length + 16000);
  pcm.set(input);
  const streamId = await invoke('open_turn_detection', { options: null });
  let finished = false;
  try {
    const events = [];
    const start = performance.now();
    for (let i = 0; i < pcm.length; i += 480) {
      const samples = Array.from(pcm.subarray(i, i + 480));
      const end = i + samples.length;
      const delay = start + end / 16 - performance.now();
      if (delay > 0) await new Promise(resolve => setTimeout(resolve, delay));
      const result = await invoke('push_turn_audio', { streamId, startSample: i, samples });
      const elapsedMs = performance.now() - start - last / 16;
      if (result.nextSample !== end) throw new Error('Bad PCM cursor');
      for (const turn of result.turns) events.push({ ...turn, elapsedMs });
    }
    const tail = await invoke('finish_turn_detection', { streamId, startSample: pcm.length });
    finished = true;
    const [event] = events;
    if (events.length !== 1 || tail.turns.length || tail.nextSample !== pcm.length ||
        event.reason !== 'semantic' || !(event.completionProbability >= 0.85) ||
        event.decisionMs - event.speechEndMs !== 60 || event.elapsedMs < 0) {
      throw new Error('Unexpected boundary or duplicate at end of stream');
    }
    return event;
  } finally {
    if (!finished) await invoke('close_turn_detection', { streamId });
  }
}
const picker = document.createElement('input');
picker.type = 'file';
picker.onchange = async () => {
  try {
    console.table(await replayTurn(await picker.files[0].arrayBuffer()));
  } finally {
    picker.remove();
  }
};
document.body.prepend(picker);
```

The debug replay includes scheduling and IPC overhead. Measure a release build separately on representative devices. For a timing comparison, open a fresh stream for each replay, keep other workloads fixed and record at least 30 observations per revision. Report the median, p95 and maximum of `elapsedMs`. Keep the sub-80 ms requirement open if the evidence misses the target or only covers a synthetic clip.
