# Meet dependency audit

## Local Git sources

Cargo uses the five external Git checkouts as path dependencies. The source trees and their license notices are committed as ordinary files. Exact revisions and provenance are recorded in [VERSIONS.lock](VERSIONS.lock). Registry dependencies are resolved through the workspace Cargo lockfile and the frontend pnpm lockfile. The archived Python backend uses its own requirements.

| Source path | Role | License |
| --- | --- | --- |
| `vendor/silero-rs` | Silero voice activity detection and its bundled ONNX model | MIT |
| `vendor/ffmpeg-sidecar` | Interface for launching FFmpeg, which is a separate executable dependency | MIT |
| `vendor/cidre` | Apple platform bindings, including AVFoundation support | MIT |
| `vendor/cpal` | Audio device input and output | Apache-2.0 |
| `vendor/esaxx-rs` | Suffix arrays used by the native app. The locked pull-request revision supports dynamic MSVC linkage. | Apache-2.0 |

The [archived Whisper.cpp tree](backend/whisper.cpp) declares version 1.7.4 and was already present in the initial Meet snapshot. Its recorded tree and commit identify that snapshot precisely. Its contents differ from the upstream v1.7.4 tag, and its exact upstream commit is unknown. The supported desktop app uses the workspace's crates.io `whisper-rs` dependency for Whisper transcription.

## Inference dependencies

| Option | Execution and data flow |
| --- | --- |
| Whisper.cpp / Whisper | Local inference through `whisper-rs`. GGML model weights can be fetched from the Whisper.cpp model repository on Hugging Face. |
| Parakeet | Local ONNX Runtime inference. Meet downloads the selected NVIDIA Parakeet v2 or v3 ONNX conversion from the configured Hugging Face model source. |
| SpeechBrain ECAPA-TDNN | Optional 192-dimensional speaker embedding from [spkrec-ecapa-voxceleb-mel-spec](https://huggingface.co/speechbrain/spkrec-ecapa-voxceleb-mel-spec) under Apache-2.0. Meet verifies the [pinned ONNX export](https://github.com/calebtt/MinimalDiarization/tree/748ba57302a8c12557f412e6b9d24c36ef501442/MinimalDiarization) against its 83,401,371-byte size and SHA-256 before offline inference. |
| WeSpeaker ResNet34 | Optional speaker model for local voice profiles. Meet downloads the pinned ONNX file from the [sherpa-onnx speaker model release](https://github.com/k2-fsa/sherpa-onnx/releases/tag/speaker-recongition-models) on request and verifies its size and SHA-256 before inference. |
| Built-in GGUF summaries | Local inference through the `llama-helper` sidecar. The model catalog supports Qwen and Gemma GGUF releases. Model distribution terms vary with the model. |
| Ollama | Summary requests go to the selected Ollama server, which defaults to localhost. The configured server and model determine where processing and model downloads occur. |
| OpenAI | Optional text summarization via `api.openai.com`. Requires a user-configured key. |
| Anthropic | Optional Claude text summarization via `api.anthropic.com`. Requires a user-configured key. |
| Groq | Optional text summarization via `api.groq.com`. Requires a user-configured key. |
| OpenRouter | Optional text summarization via `openrouter.ai`. Requires a user-configured key. |

A custom OpenAI-compatible endpoint can also be used. When a remote summary provider is selected, it receives the transcript text and prompts needed for the request. Downloaded model weights carry their own terms. The root [MIT license](LICENSE.md) covers the project code.

## Build and optional network services

- FFmpeg can be staged from a native executable on `PATH` or downloaded from the configured release asset base. See [build instructions](docs/BUILDING.md#ffmpeg-and-signed-updates) for override variables and packaging behavior. The FFmpeg executable's license depends on its build configuration.
- Cargo and pnpm install locked registry packages. The build also uses platform libraries and ONNX Runtime. Frontend font loading can contact Google Fonts.
- Release and updater publication are manually dispatched. An unsigned build can run without updater signing credentials. Signed releases use the fork's own updater public key and the matching private signing key.
- Analytics sends no events by default. To use a PostHog project, set `MEET_POSTHOG_API_KEY` and `MEET_POSTHOG_ENDPOINT` to your HTTPS capture endpoint (including its path, such as `/capture/`) and opt in from the About screen. See the [privacy policy](PRIVACY_POLICY.md).
