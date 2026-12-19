# System Architecture

Meet is a self-contained desktop application built with [Tauri](https://tauri.app/). It combines a Rust-based backend with a Next.js frontend into a single, efficient, and cross-platform application.

## High-Level Architecture Diagram

```mermaid
graph TD
    subgraph User Interface
        A[Next.js Frontend]
    end

    subgraph "Core Logic (Rust)"
        B[Tauri Core]
        C[Audio Engine]
        D[Transcription Engine]
        E[Database]
        F[Summary Engine]
    end

    A -- Tauri Commands --> B
    B -- Manages --> C
    B -- Manages --> D
    B -- Manages --> E
    B -- Manages --> F
```

## Component Details

### Frontend (Next.js)

*   Provides the user interface for managing meetings, displaying transcriptions, and configuring the application.
*   Communicates with the Rust core through Tauri's command system.

### Backend (Rust Core)

*   **Tauri Core:** The heart of the application, responsible for managing the window, handling events, and exposing the Rust core to the frontend.
*   **Audio Engine:** Captures audio from the microphone and system, processes it, and prepares it for transcription.
*   **Transcription Engine:** Uses local speech-to-text models (Whisper or Parakeet) to transcribe the captured audio. It can be accelerated with a GPU.
*   **Database:** A local SQLite database that stores meeting metadata, transcripts, and summaries.
*   **Summary Engine:** Generates meeting summaries using various Large Language Models (LLMs), including local models via Ollama.

## Frontend and Native Communication

The supported application uses Tauri commands and events, not a separate FastAPI service. The Python/FastAPI, Docker, and standalone whisper-server code under `backend/` is an unsupported legacy archive.

- Frontend code calls Rust commands with `invoke` from `@tauri-apps/api/core`. Command registration lives in [lib.rs](../frontend/src-tauri/src/lib.rs); implementations delegate to the relevant Rust service.
- Rust emits events through Tauri, and frontend listeners update React state. Check the current command arguments and event payloads before changing either side of the interface.
- [SidebarProvider.tsx](../frontend/src/components/Sidebar/SidebarProvider.tsx) manages meeting navigation and summary polling, and uses the recording-state context. Preserve the existing state ownership rather than introducing a second source of truth.

## Audio Pipeline

[pipeline.rs](../frontend/src-tauri/src/audio/pipeline.rs) receives asynchronous microphone and system-audio chunks, converts input to mono, resamples when necessary, and buffers samples for mixing.

The mixed audio has two consumers with different requirements:

- **Recording:** mixed audio is sent to [recording_saver.rs](../frontend/src-tauri/src/audio/recording_saver.rs), which uses incremental saving and tracks recording metadata and transcript segments.
- **Transcription:** [vad.rs](../frontend/src-tauri/src/audio/vad.rs) selects speech segments and resamples them for the transcription workers. Silence filtering must not remove audio from the recording output.

The input-processing target is 48 kHz; VAD-selected transcription segments are sent at 16 kHz. Timing and buffering settings belong to the implementation, so inspect the current code rather than assuming a fixed mixing-window duration. During shutdown, the pipeline drains its channel and flushes remaining speech before completing.

On Linux, [pulse_linux.rs](../frontend/src-tauri/src/audio/capture/pulse_linux.rs) captures microphone and system audio through the PulseAudio protocol, including on PipeWire. It dispatches pending mainloop events in bounded nonblocking bursts, sleeping only when idle, so capture can keep up without starving sample delivery or stop checks.

For audio changes, start in the relevant subsystem:

- Device discovery and platform configuration: [devices/](../frontend/src-tauri/src/audio/devices/).
- Stream capture and platform integration: [capture/](../frontend/src-tauri/src/audio/capture/) and [stream.rs](../frontend/src-tauri/src/audio/stream.rs).
- Recording lifecycle: [recording_manager.rs](../frontend/src-tauri/src/audio/recording_manager.rs) and [recording_commands.rs](../frontend/src-tauri/src/audio/recording_commands.rs).
- Mixing and speech segmentation: [pipeline.rs](../frontend/src-tauri/src/audio/pipeline.rs) and [vad.rs](../frontend/src-tauri/src/audio/vad.rs).
- Provider dispatch and transcript emission: [transcription/](../frontend/src-tauri/src/audio/transcription/).

## Transcription and Model Management

Local speech recognition is implemented through the Whisper and Parakeet providers under [audio/transcription/](../frontend/src-tauri/src/audio/transcription/). Whisper model discovery, downloads, loading, and cached context are managed by [whisper_engine.rs](../frontend/src-tauri/src/whisper_engine/whisper_engine.rs).

Model directories and acceleration behavior depend on application configuration and the compiled backend. Use the current initialization and loading code as the source of truth rather than hardcoding storage paths or assuming runtime GPU fallback. See the [build instructions](BUILDING.md) and [GPU acceleration guide](GPU_ACCELERATION.md) for platform setup.

### Enrolled voice profiles

In Transcript settings, a speaker can enable a passphrase-protected vault, install pinned SpeechBrain ECAPA-TDNN and WeSpeaker ResNet34 ONNX models, sign the consent statement, and select a short local clip of their voice. The native service keeps names, signatures, and normalized embeddings in a single SQLite payload encrypted with AES-256-GCM. PBKDF2-HMAC-SHA-256 derives the key from the passphrase. The original media stays in its existing location and audio processing runs on-device. [Voice profile service](../frontend/src-tauri/src/voiceprints/mod.rs)

Profile changes clear the settings dialog, the visible name list and pending unlock results. A reply from an earlier vault revision cannot repopulate the list or finish enabling a vault after it was disabled. Unlocking, enrollment and speaker matching wait for the change listener. If the listener fails, Meet clears names and blocks these operations. The disable-and-delete control remains available. Leaving a meeting or switching to recording clears its suggestions.

On a saved meeting, **Match enrolled speakers** checks local audio excerpts against the profiles after an explicit confirmation. It selects timestamped segments of at least two seconds across all transcript pages and processes up to 12 excerpts per batch. Only sufficiently long, confidently matched excerpts get a suggested name in the current transcript view. Profile deletion and the disable control invalidate in-flight suggestions. Profiles stay on the device where they were enrolled.


New enrollments store two normalized embeddings inside the same authenticated vault. ECAPA uses 80 Slaney bands over centered 1024-sample frames with 256-sample hops at 16 kHz. WeSpeaker retains its 25 ms Kaldi features. The models use separate feature spaces. A new profile requires a WeSpeaker cosine of at least 0.85, an ECAPA cosine of at least 0.80 and an unambiguous lead over competing profiles. Both scores are provisional. A weak or disputed match stays unnamed. Old profiles remain readable with their existing WeSpeaker checks. Re-enrollment is required to add an ECAPA vector because Meet never kept the original sample.

Run `bash scripts/verify-voiceprints.sh` on a prepared Linux checkout. Supply `MEET_VOICEPRINT_TEST_DIR` with both pinned files to run offline. Tests use synthetic eSpeak NG clips at 16 kHz, truncated to the same four seconds as enrollment. The tests check rejection of an unrelated speaker, model disagreement, encrypted profile migration and tampering. They cannot establish named diarization error rate. No cross-device transfer is enabled by local consent.

CI enables `voiceprints-model-tests` in the Rust test build after checking the model and fixture hashes. The script requires the named real-model cases to run, with zero ignored cases. The default offline library suite does not load these weights.
