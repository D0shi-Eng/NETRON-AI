# Security

NETRON runs commands and controls the desktop on behalf of a language model, so security reports matter.

## Reporting a problem

Use **Security → Report a vulnerability** on the GitHub repository. Please do not open a public issue for a vulnerability.
Fixes go into the latest release only.

## What protects you, and what does not

- Risky tool calls ask first, with the full command, path or text. Commands that would destroy a drive, a profile folder, system folders or credentials are always refused.
- Command classification is defence in depth, **not a sandbox**. An approved command runs with your Windows account's rights. Read what you approve.
- Setting a tool to *allow* skips the question for its ordinary operations; dangerous ones still ask, unless you also turn on *Allow dangerous shell without an extra confirm*. Setting `privacy.mode` to `strict` in `settings.json` blocks commands and desktop control instead of asking; `relaxed` approves ordinary actions without asking.
- Web pages, mail, extension results and downloaded files are passed to the model marked as untrusted data. A model can still be misled by them. After it has read private files, NETRON asks before it visits an unfamiliar site.
- The skill scanner is a hint, not a control. Read a skill, and a cloned project's `.netron/skills` or `.claude/skills`, before relying on it.
- API keys are kept in Windows Credential Manager, or in an AES-256-GCM file whose key is protected by DPAPI. They are removed from the activity log.
- The installers are not code-signed. Compare the download with `SHA256SUMS.txt` in the release.

## The microphone and the screen

NETRON listens for its name and for a double clap from the first start, so the microphone is open while it runs. Speech is recognised on your computer by whisper.cpp. If you choose OpenAI or Deepgram for recognition, everything it hears as speech is sent there. A Gemini Live conversation, which you start yourself, streams the microphone to Google. Turn off the wake word and the double clap in the settings to close the microphone.

A picture of the screen is taken only after you allow it, or while you share the screen in Gemini Live.

## What leaves your computer

NETRON has no telemetry and no server of its own.

| Destination | When | What |
|---|---|---|
| The model provider you choose | Each request | Your messages, history that fits, matching memories, tool results, attached images |
| Your installed CLI's vendor | When a CLI is the model | The same, through that CLI |
| Microsoft Edge speech | While it is the selected voice (the default) | A connection at start; the text being spoken |
| OpenAI, ElevenLabs, Deepgram, Google | When selected for voice | Text to speak, or audio |
| GitHub, Hugging Face | Once, at first start | Download of whisper.cpp and its model, checked by SHA-256 |
| ipwho.is, Open-Meteo | About every 30 minutes, for the weather | Your public IP address if no city is set; the location or city |
| DuckDuckGo, Wikipedia | `web_search` | The query |
| Any website | `fetch_page`, `open_url` | The address, from your IP |
| Telegram, Microsoft, your mail server, MCP servers | After you connect them | Messages, mail, or the arguments of the tool being called |

## What is stored

All lasting data is under `%USERPROFILE%\.netron`; see [the list of files](docs/ARCHITECTURE.md#11-where-data-is-stored). Uninstalling does not delete it, nor the keys saved as `netron` in Credential Manager.
