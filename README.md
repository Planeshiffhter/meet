# Meet

Meet records meetings, transcribes them locally, and generates summaries with a local model or a provider you choose. It is an MIT-licensed fork of [Meetily](https://github.com/Zackriya-Solutions/meetily), originally developed by Zackriya Solutions.

[Releases](https://github.com/Planeshiffhter/meet/releases) · [Issues](https://github.com/Planeshiffhter/meet/issues) · [Dependency audit](DEPENDENCY_AUDIT.md)

## Features

- **Local transcription:** Whisper and Parakeet process recordings on your device. Summary text is sent to a remote provider only when you select one.
- **Local transcript search:** Search saved meeting transcripts in the sidebar and open a matching excerpt at its recorded timestamp. Search does not send transcript text to an AI provider.
- **Ask Meetings** searches an on-device SQLite index of your saved transcripts and summaries. Choose **Find sources** for excerpts or **Ask** for a cited answer from a downloaded built-in summary model. Select a citation to review the original summary or timestamped excerpt. Check important claims against those sources.
- **Real-time Transcription:** Get a live transcript of your meeting as it happens.
- **AI-Powered Summaries:** Generate summaries of your meetings using powerful language models.
- **Multi-Platform:** Native apps for Windows and macOS (Apple Silicon). On Linux, build from source.
- **Open Source:** Meet is open source and free to use.
- **Flexible AI Provider Support:** Choose from Ollama (local), Claude, Groq, OpenRouter, or use your own OpenAI-compatible endpoint.

## Installation

Download packages when available from the [Meet releases page](https://github.com/Planeshiffhter/meet/releases). For a development build or a platform without a package, follow the [build guide](docs/BUILDING.md).

On Linux x64, use [the installer](scripts/install-linux.sh) for published Debian or AppImage packages.

## Key Features in Action

### Meeting exports

Open a saved meeting and select **Export** in the summary toolbar. Set an optional brand name, preparer, and accent color, then save an HTML or Markdown report. **Open for printing** opens the saved HTML in your browser so you can print it or save a PDF.

Use **Subtitles** in the transcript toolbar to save the complete transcript as SRT or WebVTT. Select **Email** in the summary toolbar to edit a follow-up draft, copy it in full, or open it in your mail app. Meet prepares the draft locally and leaves sending to you.

### 🎯 Local Transcription

Transcribe meetings entirely on your device using **Whisper** or **Parakeet** models. No cloud required.

<p align="center">
    <img src="docs/home.png" width="650" style="border-radius: 10px;" alt="Meet Demo" />
</p>

### 📥 Import & Enhance `Beta`

Import existing audio files to generate transcripts, or enhance to re-transcribe any recorded meeting with a different model or language, all processed locally.

> Contributed by [Jeremi Joslin](https://github.com/jeremi), improved by [Vishnu P S](https://github.com/p-s-vishnu) and [Mohammed Safvan](https://github.com/mohammedsafvan)

<p align="center">
    <img src="docs/meetily-export.gif" width="650" style="border-radius: 10px;" alt="Import and Enhance" />
</p>

### 🤖 AI-Powered Summaries

Generate meeting summaries with your choice of AI provider. **Ollama** (local) is recommended, with support for Claude, Groq, OpenRouter, and OpenAI.

Choose a default summary template during setup or in **Settings → General**. Engineering, Customer Success, and Education each have two starter templates. You can override the default for a single meeting.

Use **Template → Manage templates** in a meeting's summary toolbar to customize the sections and instructions for generation. You can share templates as JSON and import them on another device. [Summary template guide](frontend/src-tauri/templates/README.md)

<p align="center">
    <img src="docs/summary.png" width="650" style="border-radius: 10px;" alt="Summary generation" />
</p>

<p align="center">
    <img src="docs/editor1.png" width="650" style="border-radius: 10px;" alt="Editor Summary generation" />
</p>

### 🔒 Privacy-First Design

Transcription models, recordings, and transcripts are stored locally. Cloud summary providers receive the text used to generate the summary when selected.

<p align="center">
    <img src="docs/settings.png" width="650" style="border-radius: 10px;" alt="Local Transcription and storage" />
</p>

### 🌐 Custom OpenAI Endpoint Support

Use your own OpenAI-compatible endpoint for AI summaries. Perfect for organizations with custom AI infrastructure or preferred providers.

<p align="center">
    <img src="docs/custom.png" width="650" style="border-radius: 10px;" alt="Custom OpenAI Endpoint Configuration" />
</p>

### 🎙️ Professional Audio Mixing

Capture microphone and system audio simultaneously with intelligent ducking and clipping prevention.

<p align="center">
    <img src="docs/audio.png" width="650" style="border-radius: 10px;" alt="Device selection" />
</p>

### ⚡ GPU Acceleration

Acceleration depends on the platform and build you use:

- **macOS packages:** Metal and CoreML are enabled automatically.
- **Windows packages:** Whisper is built with Vulkan support.
- **Linux:** Build from source with the acceleration configuration appropriate for your system.

CUDA is available through an appropriately configured NVIDIA source build; the standard Windows installer does not select it automatically.

## System Architecture

Meet is a single, self-contained application built with [Tauri](https://tauri.app/). It uses a Rust-based backend to handle all the core logic, and a Next.js frontend for the user interface.

For more details, see the [Architecture documentation](docs/architecture.md).

### Send a summary to a workflow

In a saved meeting’s Summary tab, choose **Webhook**, enter the workflow’s HTTPS URL,
review or edit the title and Markdown, and select **Send summary**. The generic format sends one JSON
POST with `meetingTitle` and `summaryMarkdown`. It does not attach the recording or
transcript, store the URL, follow redirects, or retry automatically.
See [workflow integrations](docs/workflow-integrations.md) for the Slack format
and guidance on mapping the generic payload to Notion or a CRM.

## For Developers

If you want to contribute to Meet or build it from source, you'll need to have Rust and Node.js installed. For detailed build instructions, please see the [Building from Source guide](docs/BUILDING.md).

## Contributing

We welcome contributions to Meet! Before starting, search existing issues and PRs and read [CONTRIBUTING.md](CONTRIBUTING.md). Coding agents should also follow [AGENTS.md](AGENTS.md). Use the [issue forms](https://github.com/Planeshiffhter/meet/issues/new/choose) for actionable bug reports, feature requests, and documentation problems; ask usage questions in the [GitHub Discussions](https://github.com/Planeshiffhter/meet/discussions).

Thanks for all the contributions. Our community is what makes this project possible.

## License

MIT License - Feel free to use this project for your own purposes.

## Acknowledgments

- We borrowed some code from [Whisper.cpp](https://github.com/ggerganov/whisper.cpp).
- We borrowed some code from [Screenpipe](https://github.com/mediar-ai/screenpipe).
- We borrowed some code from [transcribe-rs](https://crates.io/crates/transcribe-rs).
- Thanks to **NVIDIA** for developing the **Parakeet** model.
- Thanks to [istupakov](https://huggingface.co/istupakov/parakeet-tdt-0.6b-v3-onnx) for providing the **ONNX conversion** of the Parakeet model.

## Star History

[![Star History Chart](https://api.star-history.com/chart?repos=Planeshiffhter/meet&type=date&legend=top-left)](https://www.star-history.com/?repos=Planeshiffhter%2Fmeet&type=date&legend=bottom-right)
