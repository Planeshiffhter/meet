# Meet Privacy Policy

## Meeting data

Meet stores recordings, transcripts, and settings on your device. Whisper and Parakeet transcribe locally. The built-in GGUF summarizer and a local Ollama server can generate summaries locally.

If you select OpenAI, Anthropic, Groq, OpenRouter, or a custom remote LLM endpoint, Meet sends the text and prompts needed for summarization to that provider. Its terms and privacy policy apply to those requests. Provider settings and credentials are managed on your device.

## Optional voice profiles

Voice profiles start disabled. Enrollment requires the speaker to opt in, sign the consent statement, and choose their own local audio sample. Meet runs speaker matching on this device when you request it for a saved meeting. Suggested names stay in the current transcript view for review.

Meet stores profile names, signed consent records, and voice embeddings in a passphrase-encrypted SQLite vault. The enrollment clip stays in its original location. Delete an individual profile or disable voice profiles to remove the entire active vault. Backups you create can retain encrypted copies. New enrollments use two local voice embeddings for independent checks. Downloads retrieve only ECAPA-TDNN and WeSpeaker model weights. Meet does not upload your clips or voiceprints.

## Optional analytics

Meet ships without a telemetry endpoint or project key. Analytics sends no events unless you configure both `MEET_POSTHOG_ENDPOINT` (an HTTPS capture URL) and `MEET_POSTHOG_API_KEY` and opt in from the About screen.

Configured analytics sends pseudonymous usage events, including app and platform versions, session information, feature and model usage, and recording and transcription metrics. Meeting titles, file paths, transcripts, and recordings are excluded from the intended event payloads. The operator of the configured endpoint controls access and retention. You can turn off analytics in the About screen.

## Other network requests

Meet can fetch selected model weights and check the project's GitHub releases for updates. These requests do not include meeting audio or transcript text. See the [dependency audit](DEPENDENCY_AUDIT.md) for model sources and build-time downloads.

## Data and questions

You can view, export, and delete your local meeting data in the application or from your device. For questions about this policy, use the [project issue tracker](https://github.com/Planeshiffhter/meet/issues) and omit private meeting data and credentials.
