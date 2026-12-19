# Local speech turn detection

Meet's Tauri commands accept a live stream of mono 16 kHz PCM. Silero detects speech activity. Smart Turn can prepare a score on a voiced frame ending in at least 2.5 ms of quiet. Without a prepared score, a clean pause starts scoring after 30 ms. A semantic boundary requires at least 60 ms of quiet. An uncertain result leaves the turn open until speech resumes or the configurable silence timeout passes. The service keeps up to eight seconds of audio context in memory and returns timestamps and an optional completion probability.

Download Smart Turn once with `install_turn_detection_model`. `turn_detection_model_installed` verifies the cached model using the pinned SHA-256. The model is Pipecat Smart Turn v3.2 CPU under BSD-2-Clause. [Pinned artifact](https://github.com/pipecat-ai/pipecat/blob/8ffe55125d16cd5260fb4decd8cab3857f5b2879/src/pipecat/audio/turn/smart_turn/data/smart-turn-v3.2-cpu.onnx)

## Timing and cancellation

A short quiet tail is only a scheduling hint. A prepared score expires on new sound or a continuation veto, and never advances the cursor. Preparation is limited to one attempt per 300 ms. If it fails, the ordinary pause check retries. On a full eight-second window the prediction excludes the oldest 30 ms so the context matches the next silent frame.

Inference runs on the current processing call. It can add computation when a speaker resumes. The 60 ms decision interval measures input audio. To measure actual latency, feed 480 samples every 30 ms, serialize calls for the same stream, and measure from the final audible sample through delivery of the result. Include queued work on earlier frames. Report distribution, sample count and hardware separately from model confidence.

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

Silero still processes every frame to maintain its recurrent state. Frames entirely at or below −60 dBFS count as quiet even if Silero is still responding to previous speech. The detector starts scoring after the first silent 30 ms frame when the signal is below −60 dBFS. It still waits for two consecutive quiet frames before emitting a semantic boundary. If the second frame contains audible samples the detector scores the updated signal. Resuming speech cancels the pending decision. A gap of at least 300 ms below −60 dBFS separates phrases for model context when the newer phrase has at least 120 ms of signal span. The last audible sample ends the feature window, even if the input ends partway through a hop. The ONNX session enables the high-precision x86 quantization path to avoid AVX2 saturation changing the decision. These adjustments only affect inference. The PCM cursor and reported turn timestamps cover the original speech.

A caller with a text-based turn-intent decision can pass `turnIntent: "continuing"` on `push_turn_audio` to veto early completion. Supply the value on each chunk while the thought is unfinished. Decisions apply to frames completed by that call. A veto on either quiet frame suppresses the entire pause until speech resumes or the configured timeout expires. Omit the argument or use `"auto"` for normal acoustic detection. The caller cannot force an early boundary. Unknown intent values are rejected. This is a local hook for a future R38 caller. The app does not send transcripts or audio to R38.

## Reproducing the model tests

From the root of a prepared Linux build, run `bash scripts/verify-smart-turn.sh`. The command verifies the pinned model and synthetic clips, runs the full turn suite including both model cases and checks that both cases ran. To use a local model, set `MEET_TURN_TEST_DIR` to the folder containing `smart-turn-v3.2-cpu.onnx`.

The fixtures under `frontend/src-tauri/tests/fixtures/smart-turn` are synthetic eSpeak NG speech converted to 16 kHz mono little-endian float32 and losslessly compressed. They preserve the original failing inputs independent of the installed synthesizer version. The completed example says “Thank you for your time. Have a wonderful day.” with a pause between sentences. The incomplete example ends with “I think that we should probably go to the…”. These regressions cannot establish an end-to-end latency percentile, general cutoff reduction or R38 compatibility. Measure those separately using a labeled conversational corpus, real-time capture and representative devices.

The mandatory CI command is `bash scripts/verify-smart-turn.sh`. It enables `smart-turn-model-tests` in the Rust test build after checking the model and fixture hashes. The script requires the named real-model cases to run, with zero ignored cases. The default offline library suite does not load these weights.
