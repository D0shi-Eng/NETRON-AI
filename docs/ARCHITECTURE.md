# NETRON architecture

[README](../README.md) · [العربية](../README.ar.md) · [Security](../SECURITY.md) · [Contributing](../CONTRIBUTING.md)

NETRON is one Windows process. A Rust kernel does the work, a Tauri 2 shell exposes it, and a React interface shows it. There is no NETRON server.

1. [System architecture](#1-system-architecture)
2. [Frontend and backend communication](#2-frontend-and-backend-communication)
3. [Agent runtime and lifecycle](#3-agent-runtime-and-lifecycle)
4. [Multi-agent orchestration](#4-multi-agent-orchestration)
5. [Task execution pipeline](#5-task-execution-pipeline)
6. [Model routing](#6-model-routing)
7. [Tools and skills](#7-tools-and-skills)
8. [Memory and context](#8-memory-and-context)
9. [Permission and security boundaries](#9-permission-and-security-boundaries)
10. [Voice pipeline](#10-voice-pipeline)
11. [Where data is stored](#11-where-data-is-stored)

![NETRON system overview](assets/system.svg)

## 1. System architecture

```mermaid
flowchart TB
  subgraph UI["Interface: apps/desktop/src (React, Three.js, WebView2)"]
    V["Command center · Conversation · Tasks · Routines · Agents and skills · Models<br/>Memory · Projects · Voice · System · Activity · Extensions · Settings"]
  end
  subgraph SH["Shell: apps/desktop/src-tauri (Tauri 2)"]
    CMD["Command handlers"]
    GRD["guard.rs: path checks"]
    BG["Tray · hotkey · scheduler · Telegram loop"]
  end
  subgraph CORE["Kernel: crates/netron-core"]
    RT["runtime: conversations, jobs, approvals, live voice, mail, MCP"]
    AG["agent: tool loop, budget, compaction"]
    SW["swarm: worker board"]
    PR["providers and cli_llm"]
    TL["tools: 28 built in"]
    PM["permissions and blast: risk"]
    ME["memory · skills"]
    DX["duplex: voice"]
    EX["mcp · email · telegram"]
    SE["secrets"]
  end
  V <-->|commands and events| CMD
  CMD --> GRD
  CMD --> RT
  BG --> RT
  RT --> AG
  AG --> PR
  AG --> TL
  AG --> ME
  AG --> SW
  SW --> AG
  TL --> PM
  TL --> EX
  RT <--> DX
  PR --> SE
  EX --> SE
```

| Path | Responsibility |
|---|---|
| `crates/netron-core/src/runtime*` | Owns state. Starts, tracks and cancels every turn, task and routine. |
| `crates/netron-core/src/agent.rs` | One turn: ask the model, run tools, stop with a reason. |
| `crates/netron-core/src/providers*`, `cli_llm*` | Request formats, retries, context windows, installed CLIs as models. |
| `crates/netron-core/src/tools/` | Tools and the single `allow` gate they all pass. |
| `crates/netron-core/src/duplex/` | Microphone, echo cancellation, speech detection, Gemini Live. |
| `apps/desktop/src-tauri` | Window, tray, hotkey, command handlers and their guards. |
| `apps/desktop/src` | Views, state hooks and translations. |

## 2. Frontend and backend communication

The interface never touches files, keys or the network services. It calls named commands and listens for events. Every chat event carries the id of the request that caused it, so parallel conversations do not mix.

```mermaid
sequenceDiagram
  participant UI as Interface
  participant SH as Tauri shell
  participant RT as Runtime
  UI->>SH: invoke bootstrap
  SH->>RT: bootstrap
  RT-->>UI: settings, tasks, memories, pending approvals
  UI->>SH: invoke chat_send (message, requestId)
  SH->>RT: tracked turn
  loop while the turn runs
    RT-->>UI: event chat: text, tool, approval (requestId)
    UI->>SH: invoke approval_resolve (id, allow)
    SH->>RT: resolve
  end
  RT-->>UI: event chat: done or stopped
  UI->>SH: invoke turn_cancel (requestId)
  Note over UI,RT: turn_cancel can arrive at any time
```

| Event | Content |
|---|---|
| `chat` | Text, tool activity, approvals and the end of a turn |
| `sensors` | CPU, memory, disk, network, about every 2 s |
| `hearing` | Wake word, clap or a spoken command |
| `agent` | Background work: tasks, routines and their approvals |
| `wake` | The hotkey was pressed |
| `window-visible` | The window was hidden or shown, so drawing pauses |
| `voice-status` | Speech recognition is preparing, ready or failed |

The capability file grants the window only Tauri's core defaults, its own window controls and events. Autostart and the hotkey are handled in Rust. The content security policy allows scripts from the app only.

## 3. Agent runtime and lifecycle

```mermaid
stateDiagram-v2
  [*] --> Prepare
  Prepare --> AskModel: prompt, history, memories and the tools that fit the window
  AskModel --> CheckCalls: tool calls
  AskModel --> Review: final text
  CheckCalls --> Gate
  Gate --> RunTool: allowed or approved
  Gate --> Record: refused or timed out
  RunTool --> Record: result or error
  Record --> AskModel: steps left
  Record --> Limit: no steps left or a loop
  Review --> AskModel: open plan or work not done yet
  Review --> Normal
  Normal --> [*]
  Limit --> [*]
  AskModel --> Failure: model unavailable
  Failure --> [*]
  AskModel --> Cancelled: user stops
  RunTool --> Cancelled: user stops
  Cancelled --> [*]
```

- **Steps.** 16 by default. Tasks, routines and tasks given by voice get at least 24. A turn that is making progress may be extended up to three times, never past 96 steps.
- **Loops.** Three identical calls, or an alternating pair repeated three times, end the turn.
- **Honest endings.** Every turn records why it stopped. A task is *done* only when it ended normally, at least one real action succeeded and the agent did not report itself blocked.
- **Stopping.** The stop button cancels one turn. Emergency stop cancels all turns, tasks, routines, workers and live voice, and refuses pending approvals.

## 4. Multi-agent orchestration

```mermaid
flowchart TB
  L["Lead agent"] -->|spawn: task, label, steps| B[("Worker board")]
  B --> W1["Worker 1"]
  B --> W2["Worker 2"]
  B --> WN["Worker n"]
  W1 & W2 & WN -->|share, message| B
  W1 & W2 & WN -->|report| B
  B -->|await, status, summary| L
  L -->|message, stop| B
  W1 & W2 & WN -.->|same permission gate| P["Approvals"]
```

- One level only: workers cannot create workers.
- 32 workers run at once by default. The limit is a setting; the absolute cap is 1,000 per turn.
- A worker inherits the project folder, model, tool policy and memory scope of its lead. It has its own plan, message history and undo history.
- Worker states are *spawned, running, completed, failed, stopped*. A worker that runs out of steps is not reported as completed.
- When the lead's turn ends or is cancelled, its remaining workers are stopped.

## 5. Task execution pipeline

```mermaid
stateDiagram-v2
  [*] --> todo: added by the user, the agent or voice
  todo --> doing: run
  doing --> done: finished normally with real work
  doing --> blocked: failed, out of steps, refused or stopped
  blocked --> doing: run again
  doing --> todo: the app closed while it ran
  todo --> blocked: interrupted three times
  done --> [*]
```

```mermaid
flowchart LR
  G["Goal"] --> C["Own conversation and project folder"] --> R["Agent turn"] --> J{"Judge the ending"}
  J -->|normal, action succeeded| D["done + report"]
  J -->|anything else| X["blocked + reason"]
  T["Routine: daily, workdays, every N minutes"] --> G
```

An interrupted task resumes in its own conversation, which already holds the steps it completed. After three interruptions it is blocked instead.

The scheduler looks for due routines every 30 seconds. A slot missed by more than 12 hours is skipped.

## 6. Model routing

```mermaid
flowchart TB
  Q["Request"] --> I{"Simple 'open X'?"}
  I -->|yes| O["Run directly, no model"]
  I -->|no| V{"From voice, with its own task brain?"}
  V -->|yes| VB["Voice task brain"]
  V -->|no| S{"Provider selected?"}
  S -->|yes, available| P["That provider and model"]
  S -->|yes, unavailable| E["Clear error, no silent switch"]
  S -->|no| L["First local server that answers:<br/>Ollama, LM Studio, llama.cpp"]
  L -->|none| N["Offline replies and a hint to choose a model"]
  VB --> K{"Kind"}
  P --> K
  K -->|cloud API| A["OpenAI · Anthropic · Gemini · Groq · DeepSeek<br/>xAI · OpenRouter · Nous · any compatible server"]
  K -->|local server| M["OpenAI-compatible request"]
  K -->|installed CLI| X["Claude Code · Codex · Gemini CLI · Hermes"]
```

An installed CLI is used as a *model*: it runs in an empty folder with its own tools switched off and answers with tool requests that NETRON executes through its own gate. `coding_agent` is the exception by design. It starts Claude Code or Codex with their own tools in the project folder and always asks first.

## 7. Tools and skills

```mermaid
flowchart LR
  M["Model"] -->|tool call| H{"Hook before the tool?"}
  H -->|refused, failed or timed out| R["Refused"]
  H -->|none or accepted| D["Tool"]
  D --> A["allow: risk, policy, mode"]
  A -->|approved| X["Execute"]
  A -->|not approved| R
  X --> U["Undo copy for file writes"]
  X --> O["Result, at most 16,000 characters"]
  O --> M
  R --> M
  S["skill: search, load"] --> K[("SKILL.md files")]
  K --> M
```

| Group | Tools |
|---|---|
| Files | `read_file` `write_file` `edit_file` `list_dir` `search_files` `project_overview` `create_document` `undo` |
| System | `shell` `system` `notify` |
| Desktop | `computer` `see_screen` `media` |
| Web | `web_search` `fetch_page` `open_url` |
| Mail | `email` `compose_email` `send_email` |
| Agent | `todo` `batch` `swarm` `coding_agent` `skill` |
| Records | `memory` `tasks` `routines` |

- Connected MCP servers add tools named `mcp_<server>__<tool>`.
- When the model's context window is small, only the most useful tools are offered. Tool descriptions take at most 35% of the window, and tools named by the user stay in.
- `batch` runs up to 8 read-only calls in parallel.
- Skills are plain `SKILL.md` instructions. The prompt holds a short index; the text is loaded when needed. A skill grants no permission.

## 8. Memory and context

```mermaid
flowchart LR
  subgraph Store["On this computer"]
    G[("Memory graph<br/>source, scope, supersedes")]
    H[("Conversation history<br/>and summary")]
  end
  Q["Message"] --> RC["Recall by words<br/>optional local-model check"]
  G --> RC
  RC --> P["Prompt"]
  H --> F["Fit to the model's window"]
  F --> P
  P --> M["Model"]
  M -->|memory tool| G
  M --> H
  H -->|long conversation| Z["Summarise older turns"] --> H
```

- Memories are global or belong to one project. A project's memories are not recalled elsewhere.
- Replacing a memory links to the one it supersedes. Forgetting deletes the text.
- History, prompt and tools together use at most 75% of the model's window. Old tool output is shortened first, then older turns are replaced by a summary.

## 9. Permission and security boundaries

```mermaid
flowchart TB
  T["Tool call"] --> C{"Risk"}
  C -->|catastrophic| N["Always refused"]
  C -->|other| PD{"Policy: deny?"}
  PD -->|yes| N
  PD -->|no| ST{"Strict mode, and dangerous,<br/>shell or computer?"}
  ST -->|yes| N
  ST -->|no| DG{"Dangerous, or a read-only<br/>task about to act?"}
  DG -->|yes| ASK["Ask: full command, path or text"]
  DG -->|no| PA{"Safe, or policy: allow?"}
  PA -->|yes| RUN["Run"]
  PA -->|no| ASK
  ASK -->|Allow| RUN
  ASK -->|Deny, or 300 s| NO["Not run"]
```

```mermaid
flowchart LR
  subgraph Trusted["Your Windows account"]
    K["Kernel"]
    CM["Credential Manager / DPAPI"]
    F["Files and programs"]
  end
  W["Web view"] -->|commands, checked paths| K
  K --> CM
  K -->|gate| F
  X["Untrusted text: web pages, mail, MCP results, downloaded files"] -->|marked as data| K
  K -->|only what the request needs| P["Model provider you chose"]
```

- *Catastrophic*: wiping a drive, a profile folder, system folders or credentials. No setting opens it.
- Two settings lower the guard on purpose: *Allow dangerous shell without an extra confirm* together with `shell` set to *allow*, and `privacy.mode: relaxed`, which approves ordinary actions without asking.
- *Dangerous*: recursive deletes, secret files, NETRON's own folder, clicking and typing, running another coding agent.
- Reads outside the working folder, inside AppData, of secret files, with content wildcards, or of network shares ask.
- `fetch_page` refuses private addresses inside the connection itself, so DNS rebinding and redirects do not reach the local network. After an agent has read private files, visiting an unfamiliar site asks.
- This is defence in depth, **not a sandbox**. An approved program has your account's rights.

## 10. Voice pipeline

```mermaid
flowchart LR
  subgraph Local["Hands-free, on this computer"]
    M1["Microphone<br/>16 kHz mono"] --> CL["Double clap"]
    M1 --> VAD["Silero VAD"]
    VAD --> WH["whisper.cpp"]
    WH --> WW["Wake word and<br/>noise filter"]
  end
  WW --> AG["Agent or task brain"]
  CL --> AG
  AG --> TTS["Speech: Edge · OpenAI<br/>ElevenLabs · Windows"]
  TTS --> SP["Speaker<br/>microphone muted"]
```

```mermaid
flowchart LR
  subgraph PC["This computer"]
    M2["Microphone"] --> AEC["Echo cancellation<br/>AEC3"]
    SP2["Speaker"] -.->|reference| AEC
    SCR["Screen, only while shared"]
    LT["Live tasks"] --> GATE["Agent and permission gate"]
    LG["Live guard: no invented results"]
  end
  AEC --> GL["Gemini Live"]
  SCR --> GL
  GL -->|voice| LG --> SP2
  GL -->|task request| LT
  GATE -->|real result| GL
```

- Hands-free listening is on by default and stays local unless you choose OpenAI or Deepgram for recognition.
- Gemini Live is a cloud conversation you start yourself. A watchdog reconnects a stalled session and repeats the unanswered speech.
- The live voice cannot execute anything itself. It hands work to the agent, and `live_guard` checks what it says about results.

## 11. Where data is stored

All lasting data is in `%USERPROFILE%\.netron`, or in the folder named by `NETRON_HOME`.

| File | Content |
|---|---|
| `settings.json` | Settings, including hooks |
| `sessions.json` | Conversations |
| `memory.json`, `tasks.json` | Memories and the task board |
| `audit.json` | Activity log, last 1,000 events, with keys removed |
| `routines.json`, `workspaces.json` | Routines and project folders |
| `email.json`, `telegram-chats.json` | Connected mailboxes and Telegram conversations, without passwords |
| `mcp.json` | Connected MCP servers, without their tokens |
| `secrets.enc`, `secret.key` | Used only when Windows Credential Manager is unavailable: AES-256-GCM, key protected by DPAPI |
| `skills\` | Skills you add |
| `models\`, `bin\` | Speech model and whisper.cpp |
| `captures\` | Microphone clips while they are being recognised |

Small marker files, such as the active skill, are there too. When an installed CLI is the model, its requests pass through a private temporary folder. Files are replaced atomically. A file that cannot be read is kept as `.corrupt-<time>` and never overwritten.
