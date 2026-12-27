<p align="center"><img src="docs/assets/cover.svg" alt="NETRON" width="100%"></p>

<p align="center">
  <a href="https://github.com/D0shi-Eng/NETRON-AI/releases/latest"><img src="https://img.shields.io/badge/Download_for_Windows-x64_installer-1fb8e0?style=for-the-badge&logo=windows11&logoColor=white" alt="Download for Windows"></a>
</p>

<p align="center">
  <a href="https://github.com/D0shi-Eng/NETRON-AI/releases/latest"><img src="https://img.shields.io/github/v/release/D0shi-Eng/NETRON-AI?label=release&color=1fb8e0" alt="Latest release"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-Apache--2.0-1fb8e0" alt="License: Apache-2.0"></a>
  <a href="https://github.com/D0shi-Eng/NETRON-AI/actions/workflows/ci.yml"><img src="https://github.com/D0shi-Eng/NETRON-AI/actions/workflows/ci.yml/badge.svg?branch=main" alt="Tests"></a>
  <img src="https://img.shields.io/badge/platform-Windows_10%20%7C%2011-0a6f96" alt="Platform: Windows 10 and 11">
</p>

<p align="center"><b>English</b> · <a href="README.ar.md">العربية</a> · <a href="docs/ARCHITECTURE.md">Architecture</a> · <a href="SECURITY.md">Security</a> · <a href="CONTRIBUTING.md">Contributing</a></p>

# NETRON

**An AI agent that lives on your Windows desktop, works with the model you choose, and asks before it acts.**

NETRON reads and writes files, runs commands, controls apps, searches the web, handles mail, and talks with you in Arabic or English. It runs on your computer. Use it with a local model and no account, with your own API key, or through a coding CLI you already have. There is no NETRON server and no telemetry.

![NETRON command center](docs/assets/screenshots/command-center.jpg)

| | |
|---|---|
| ![Approval card](docs/assets/screenshots/approval.jpg) | ![Choosing a model](docs/assets/screenshots/models.jpg) |
| *It shows exactly what it wants to do, and waits* | *Local servers are found by themselves and checked before use* |

<sub>Screenshots of the installed app on a computer without a graphics processor, using a local model. With one, the core is an animated 3D scene.</sub>

## Contents

[Install](#install) · [First steps](#first-steps) · [What it can do](#what-it-can-do) · [Models](#models) · [Agents](#agents) · [Tools, skills and memory](#tools-skills-and-memory) · [Voice](#voice) · [Desktop control](#desktop-control) · [Privacy and security](#privacy-and-security) · [Command line](#command-line) · [Build from source](#build-from-source) · [Known limits](#known-limits) · [Troubleshooting](#troubleshooting) · [License](#license)

## Install

1. Open the [latest release](https://github.com/D0shi-Eng/NETRON-AI/releases/latest).
2. Download **`NETRON_…_x64-setup.exe`** and run it. It installs for your account and needs no administrator rights.
3. Start **NETRON** from the Start menu.

| File | For |
|---|---|
| `…_x64-setup.exe` | Most people |
| `…_x64_en-US.msi` | Installing for all users, or by an administrator |
| `…_x64_portable.zip` | Running without installing. Your data still goes to `%USERPROFILE%\.netron`. |
| `SHA256SUMS.txt` | Checking a download |

**The installers are not code-signed.** Windows SmartScreen may warn; *More info → Run anyway* continues. To check the file first, compare the output of this command with `SHA256SUMS.txt`:

```powershell
Get-FileHash .\NETRON_1.10.0_x64-setup.exe
```

**You need** Windows 10 or 11, 64-bit, and the WebView2 runtime. Windows 11 has it; the installer adds it when it is missing. Local models have their own memory needs. The first start downloads whisper.cpp and its speech model, about 150 MB.

**Update** by running the newer installer. Your data stays. Use one kind of installer, not both.

**Uninstall** from Windows Settings. Your data stays in `%USERPROFILE%\.netron`, and saved keys stay in Windows Credential Manager under `netron`. Delete both to remove everything.

## First steps

1. **Choose a model.** Open *Models*. If Ollama, LM Studio or llama.cpp is running it is found by itself; press *Use*. For a cloud model, paste its API key first. NETRON sends one word to check that the model answers.
2. **Ask for something.** Open *Conversation* and type, for example, *Create notes.txt on my desktop with three ideas for dinner*.
3. **Answer the card.** NETRON shows the full command, path or text. *Allow* runs it. *Deny* does not.
4. **Work in a project.** *Add project folder* gives a conversation its own folder, memory and instructions.

*Stop* ends a reply or a task. *Emergency stop* on the command center ends everything that is running.

## What it can do

| Area | What you get |
|---|---|
| Conversation | One history per project, images, search, a step-by-step view of the tools used, stop at any time |
| Tasks | A board the agent works on. A card is *done* only when the work really finished |
| Routines | Instructions that run daily, on workdays (Sunday to Thursday) or every few minutes |
| Agents | Parallel workers for large jobs, with a shared board and reports |
| Files and documents | Read, search, write and edit, with undo. PDF, Word and Markdown, including Arabic |
| Desktop | Open apps, click, type, read windows, take a look at the screen |
| Web and mail | Search and read pages. Read and send mail through IMAP, Outlook or a draft |
| Voice | Wake word, double clap, hotkey, local speech recognition, Gemini Live conversation |
| Extensions | Over 100 ready MCP connections, or any MCP server you add |
| Telegram | Ask and approve from your phone, for the accounts you list |

## Models

| Kind | Supported | What you need |
|---|---|---|
| Local servers | Ollama, LM Studio, llama.cpp | The server running. No key, no internet |
| Cloud APIs | OpenAI, Anthropic, Google Gemini, DeepSeek, xAI, Groq, OpenRouter, Nous, and any OpenAI-compatible address | Your API key. The provider may charge you |
| Installed CLIs | Claude Code, Codex, Gemini CLI, Hermes | The CLI installed and signed in |

- A model that supports tool calls and has 8,000 tokens of context or more works best. Small models follow long tasks poorly.
- With Ollama, raise the context length (`OLLAMA_CONTEXT_LENGTH`). The default is small, so NETRON offers fewer tools.
- An installed CLI acts as a model only. Its own tools are switched off and every action goes through NETRON's gate.
- If the chosen model is unavailable, NETRON says so. It does not switch to another one. The exception is Codex, which falls back to a model your account supports.

## Agents

| Role | Does | Limits |
|---|---|---|
| **Lead agent** | Plans, uses tools, answers you | 16 steps by default, 24 or more for tasks, never past 96 |
| **Workers** | Take parts of a large job in parallel and report back | One level only. 32 at once by default, adjustable |
| **Voice task brain** | Carries out what you ask by voice | The same tools and the same gate |
| **Coding agent** | Hands a job to Claude Code or Codex *with their own tools* | Always asks first |

Workers share a board, can exchange messages, and inherit the project folder and tool rules of their lead. They stop when the lead stops. Details: [orchestration](docs/ARCHITECTURE.md#4-multi-agent-orchestration), [lifecycle](docs/ARCHITECTURE.md#3-agent-runtime-and-lifecycle).

## Tools, skills and memory

- **28 built-in tools** for files, shell, desktop, web, mail, documents, planning and records. The full list is in the [architecture guide](docs/ARCHITECTURE.md#7-tools-and-skills). Set each one to *default*, *allow*, *ask* or *deny* under *Agents & skills*.
- **Skills** are `SKILL.md` instruction files in `%USERPROFILE%\.netron\skills`, or `.netron\skills` and `.claude\skills` in a project. The agent finds and loads the one it needs. Add a collection with `netron skills-install <folder>`.
- **Memory** keeps facts you or the agent save, for everything or for one project. You can search and delete them. Forgetting removes the text.
- **Context** is managed for you: old tool output is shortened, then older messages are summarised to fit the model.

## Voice

- **Hands-free.** Say "NETRON", clap twice or press <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>Space</kbd>. Listening and recognition run on your computer.
- **Replies** use Microsoft Edge voices by default (needs internet), or OpenAI, ElevenLabs or Windows voices.
- **Gemini Live** is a natural two-way conversation through Google, with your key. You can share your screen with it.
- Arabic and English are both on. Change the reply languages in *Settings → Language*.

> **The microphone is on from the first start**, because the wake word and the double clap are on. Turn both off in *Settings → Wake* to close it.

## Desktop control

NETRON finds buttons and fields by their visible name (UI Automation), and can also click, type and press keys. Looking at the screen sends a picture to your model, so it asks. Clicking and typing always ask, whatever the tool's setting.

## Privacy and security

- **Asks first** for commands, writes, sending, reading outside the project and anything that touches secrets. Reading inside the project and ordinary web pages do not ask.
- **Always refuses** to wipe a drive, your profile, system folders or credentials.
- **Keys** are kept in Windows Credential Manager.
- **Your data** (conversations, memory, tasks, activity log) stays in `%USERPROFILE%\.netron`. Turn off *Store transcripts on this machine* in *Settings → Privacy* to keep no text in the history and log.
- **What is sent out** is what your chosen model or service needs. Every destination is listed in [SECURITY.md](SECURITY.md#what-leaves-your-computer).

The gate reduces risk; it is **not a sandbox**. An approved command has your account's rights. Read before you allow.

## Command line

The same program is a command-line tool:

```text
netron doctor                              status of models, keys and voice
netron providers | models [provider] | use <provider> <model>
netron probe <provider> <model> [--tool]   check that a model answers
netron keys set <account>                  reads the key from standard input
netron chat <message>
netron task <provider> <model> <goal>      asks y/N for each approval
netron memory <action> | clis | skills-install <folder>
```

It is at `%LOCALAPPDATA%\NETRON\netron.exe`. `netron --help` lists everything.

## Build from source

You need Git, Node.js 22+, Rust 1.92+ (`x86_64-pc-windows-msvc`) and Visual Studio Build Tools with the C++ workload.

```powershell
git clone https://github.com/D0shi-Eng/NETRON-AI.git
cd NETRON-AI
npm ci --prefix apps/desktop
npm run dev                          # run it
npm run build                        # build the installers into target-new\release\bundle
```

Tests:

```powershell
npm run build --prefix apps/desktop  # the UI is embedded at compile time
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
npm test --prefix apps/desktop
npm run typecheck --prefix apps/desktop
```

| Folder | Content |
|---|---|
| `apps/desktop` | React interface and Tauri shell |
| `crates/netron-core` | The kernel: agents, providers, tools, permissions, memory, voice, MCP, mail |
| `skills` | Built-in skills |
| `docs` | [Architecture](docs/ARCHITECTURE.md) and images |
| `scripts` | License notices and Windows release tests |

How to help: [CONTRIBUTING.md](CONTRIBUTING.md).

## Known limits

- Windows only. The core compiles on Linux for development; the app is not supported there.
- The installers are not code-signed, and there is no automatic update.
- Results depend on the model. Small local models make mistakes and may ignore instructions.
- Hands-free listening pauses while NETRON speaks. Only Gemini Live can be interrupted.
- PDF output supports Arabic and Latin scripts. Use Word or Markdown for others.
- Extension addresses come from their vendors and can change. Signing in is done on the vendor's page.
- Undo covers files written in the current session, up to 2 MB each. Shell commands cannot be undone.

## Troubleshooting

| Problem | Try |
|---|---|
| "No model linked" | Start your local server, or save a key in *Models*, then press *Use* |
| The model talks but does not act | Use a model with tool support and a larger context window |
| It does not hear you | Allow desktop apps to use the microphone in Windows privacy settings, then check *Voice → Microphones* |
| Speech recognition is not ready | The first download may have been interrupted. Press *Download now* on the *Voice* page to resume it |
| The hotkey does nothing | Another app uses it. Choose another in *Settings → Wake* |
| The window is gone | Closing it keeps NETRON in the tray so routines continue. Click the tray icon, or choose *Quit* there |
| Something else | Run `netron doctor`, then [open an issue](https://github.com/D0shi-Eng/NETRON-AI/issues) without keys or private text |

## License

[Apache License 2.0](LICENSE). Copyright 2026 Abdulrahman Al-Doshi and the NETRON team.

Third-party components keep their own licenses: [NOTICE](NOTICE), [THIRD_PARTY_NOTICES.txt](THIRD_PARTY_NOTICES.txt). The agent design is inspired by [jcode](https://github.com/1jehuang/jcode) by Jeremy Huang (MIT). NETRON is not affiliated with the "Netron" neural-network viewer.

Created by Eng. Abdulrahman Al-Doshi · [D0shi-Eng](https://github.com/D0shi-Eng)
