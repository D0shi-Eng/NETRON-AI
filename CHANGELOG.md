# Changelog

This project follows [Semantic Versioning](https://semver.org).

## 1.10.0 - 2026-12-27

The first public release of NETRON: an AI agent for the Windows desktop that works with the model you choose and asks before it acts.

### Download

- **`NETRON_1.10.0_x64-setup.exe`**: most people. Installs for your account.
- `NETRON_1.10.0_x64_en-US.msi`: for all users, or by an administrator.
- `NETRON_1.10.0_x64_portable.zip`: runs without installing.

Windows 10 or 11, 64-bit. **The files are not code-signed**, so SmartScreen may warn; compare them with `SHA256SUMS.txt`. The SBOM files list every dependency.

### Highlights

- Local models (Ollama, LM Studio, llama.cpp), cloud APIs, or an installed CLI as the model.
- 28 built-in tools behind one permission gate, MCP extensions, skills, memory, tasks, routines and parallel workers.
- Hands-free voice recognised on your computer, and Gemini Live conversation.
- Arabic and English, with right-to-left layout.

### Changed

- *Stop* ends a reply or task, and *Emergency stop* ends all running work, including workers and live voice.
- Approval cards appear on every page and show the full command, path or text.
- A task is marked done only when it ended normally and really did something.
- Closing the window keeps NETRON in the tray so routines continue.
- Git commands run through the shell tool now ask first.
- Gemini Live sees the screen only while you share it.

### Fixed

- Generated PDF files were blank. They now contain real, searchable Arabic and Latin text.
- Unplugging the microphone used a full processor core and ended listening until a restart.
- A damaged data file is kept aside instead of being overwritten, and an invalid setting no longer resets all others.
- Frequent routines no longer push your own conversations out of the history.
- Decorative motion is off on computers without a graphics processor, where it slowed local models.
- The window stays responsive at startup, and no console window opens beside it.
- The global hotkey works and can be changed.
- Errors, cut-off answers and refusals from a model are shown as what they are.
- Telegram keeps the conversation and can answer approvals.

### Security

- Commands hidden behind typographic quotes, wildcards, network paths or PowerShell drives are recognised before they run.
- Opening a hostile project folder can no longer make git run a program.
- Extension sign-in accepts only web addresses from the server, and keys are sent only over HTTPS or to this computer.
- Speech through Windows voices can no longer be turned into a command.
- Keys are removed completely from the activity log.
