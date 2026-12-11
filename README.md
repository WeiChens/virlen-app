<div align="center">
  <img src="public/logo.png" alt="Virlen Logo" width="120" height="120">
  <h1 align="center">Virlen</h1>
</div>

[中文](./README-CN.md) | **English**

![Tauri](https://img.shields.io/badge/Tauri-2.x-purple)![Rust](https://img.shields.io/badge/Rust-core-000000)![React](https://img.shields.io/badge/React-19-61DAFB)

## Introduction

Virlen is an **all-in-one AI agent desktop client**. It is not a chat wrapper around one vendor's API — it is a local
agent runtime with a keyboard-friendly workspace around it.

Give it a goal. It reads your files, runs commands in a real sandbox, looks at screenshots with a vision model that
never leaves your machine, and keeps working when you close the window. Providers are pluggable, tools are 39 and
native, and the whole agent loop if you want it lives in Rust next to your data.

> **Status:** v1.1.74, actively developed. Windows is the primary target; macOS and Linux builds share the same core.

## Features

- **Multi-provider, one conversation** — OpenAI-compatible endpoints, Anthropic Messages, Gemini. Custom base URL,
  headers, per-model reasoning effort. Switch models mid-session.
- **39 native tools, not a JS bridge** — file I/O with hash-checked edits, document parsing (PDF/Word/Excel/PPT),
  ripgrep search, command execution, background services, MCP resources, knowledge base, long-term memory. One tool is
  one Rust function call.
- **On-device vision** — UI element detection, OCR (CN/EN), 254 object classes, 81 icons. Brought to you by
  [Quasivision](https://crates.io/crates/quasivision), running on ONNX Runtime with DirectML / CoreML. A text-only
  model still "sees" your screenshots, because the image is analysed locally and replaced with text before the request
  leaves the machine.
- **Real OS-level sandbox** — every command runs inside a write-isolated boundary enforced by the kernel:
  restricted token + NTFS ACL + Job Object on Windows, Landlock on Linux, Seatbelt on macOS. Three-state permissions
  (`allow` / `ask` / `deny`) per tool, plus risk classification of every command.
- **Pause anywhere, resume exactly there** — a run is a snapshot: if a tool call is waiting for your approval, the
  session is persisted. Close the app, reopen it, and the agent continues from the exact step — it never re-runs a step
  that already produced a result.
- **Compaction that keeps the cache** — long conversations are summarised by the model itself; the summary request is
  shaped to match the chat request so prefix caching still hits (measured 54% → 98%+). A zero-cost local mode is the
  fallback.
- **Extensible without a rebuild** — Skills (Markdown expertise), Hooks (TypeScript plugins at 6 lifecycle points),
  MCP servers (stdio / SSE), search providers (Tavily / Bocha / SearXNG), and a discovery plaza for importing shared
  skills as a ZIP.
- **Workspace, not just chat** — the right-hand panel is a tabbed workspace: text editor and file previews, your own
  interactive terminal, background service consoles, a browser, and a workspace file tree. Chat and trajectory are two
  views of the same messages.
- **Sessions that survive the UI** — messages, settings, and agent configs are written to one local SQLite database by
  the Rust engine (WAL, single writer). A stalled WebView never costs you a conversation.
- **Headless mode** — the same engine, same database, no window: a CLI for scripting and a `chat` command for the
  terminal.
- **Bilingual UI** — Chinese and English, light and dark, configurable typography.

## Preview

> Screenshots are not bundled in the repository yet. The app name and logo are in `public/`; drop captures into
> `docs/images/` and reference them here.

## Why the architecture looks like this

Most "AI desktop apps" are a WebView over a remote API. That shape breaks in three places, and Virlen is built around
those three:

**1. The agent must outlive the window.**
The agent loop, tool execution, and persistence live in `virlen-core` — a Rust crate with **zero `tauri::` dependency**.
The GUI and the CLI are two thin shells over the same core, the same sandbox, and the same `virlen.db`. A run is a
snapshot; state is on disk before it is on screen.

**2. Commands need a boundary the agent cannot argue with.**
Prompt-level guardrails are a suggestion. Virlen enforces write isolation in the OS: child processes physically cannot
write outside the workspace, temp directory, and explicitly granted roots — and even inside them, `.git`, `.agents` and
similar paths stay protected. Approval is a policy layer *above* that boundary, not a replacement for it.

**3. Everything expensive should happen once.**
Rendering a 20,000-message conversation, re-parsing a streaming Markdown reply every frame, re-counting tokens on every
request — each of those is a visible stutter. So the message list is virtualised with an anchor that survives history
prepends, streaming replies are rendered block-by-block with closed blocks reused by reference, and usage is recorded by
the engine rather than inferred by the UI.

Read the deep notes in [`docs/agents/`](./docs/agents/) — the pitfalls file is where every one of those decisions is
argued, with the failure it was written to prevent.

## Getting started

### Prerequisites

| Dependency                          | Version | Notes                        |
| ----------------------------------- | ------- | ---------------------------- |
| [Node.js](https://nodejs.org/)      | ≥ 18    | frontend build               |
| [pnpm](https://pnpm.io/)            | ≥ 8     | package manager              |
| [Rust](https://www.rust-lang.org/)  | ≥ 1.78  | agent core                   |
| [Tauri CLI](https://v2.tauri.app/)  | ≥ 2.0   | desktop shell                |
| [LLVM / libclang](https://releases.llvm.org/) | ≥ 15 | **build-time only** |

> Why is libclang needed? A JS sandbox rule engine (QuickJS) is embedded in the core, and `bindgen` generates its FFI
> bindings at build time. `clang-sys` only probes `LIBCLANG_PATH` and `llvm-config.exe` — it **never scans `PATH`**.
> On Windows, install LLVM and set `LIBCLANG_PATH=<LLVM>\bin` as a **persistent user variable**, then reopen your
> terminal: a `$env:LIBCLANG_PATH` set in one shell does not reach the shell `tauri dev` spawns. The symptom is
> "`cargo build` works, `pnpm tauri dev` fails with *Unable to find libclang*".

### Install and run

```bash
pnpm install          # frontend dependencies
pnpm tauri dev        # desktop app in dev mode (frontend + Rust)
```

```bash
pnpm dev              # browser-only frontend (no native features)
pnpm tauri build      # production build & installers
```

On first launch, a short setup flow asks for one provider (API key + base URL, or pick an OpenAI-compatible endpoint).
Everything is stored locally; no account is required.

## Using it

The desktop app is designed to be driven from the keyboard and to stay out of the way:

| Action | Shortcut |
| ------ | -------- |
| Search all sessions | `Ctrl` + `P` |
| New conversation | `Ctrl` + `N` |
| Stop the current run | `Esc` |
| Approve / deny a pending tool call | inline card, or answer in the right panel |
| Jump to a message | session anchor dots on the right edge |

The agent proposes, you decide. Anything that writes outside the workspace, escapes the sandbox, or matches a
"dangerous" command pattern stops at an approval card and tells you exactly what it wants to do and why.

## Configuration

Settings are grouped by concern, and each group lives in the same local database as the conversations:

| Group | What you configure |
| ----- | ------------------ |
| **Providers** | endpoints, keys, model lists, reasoning effort, custom headers |
| **Agents** | system prompt, tool whitelist (three-state), skills, workspace |
| **Security** | path allow/deny lists, sandbox-bypass rules, per-tool permissions |
| **Search** | Tavily / Bocha / SearXNG, default engine |
| **MCP** | servers (stdio / SSE), tool & resource exposure |
| **Hooks** | TypeScript plugins bound to 6 lifecycle points |
| **Knowledge base** | local RAG collections, embedding provider |
| **Memory** | long-term memory: consolidation, recall tuning, export |
| **Phone control** | pair a phone over WebRTC, per-action audit log |
| **General / Chat / Editor / Browser / Code display** | appearance, behaviour, typography |

## Supported providers

| Provider | Protocol | Notes |
| -------- | -------- | ----- |
| **OpenAI-compatible** | `/v1/chat/completions`, `/v1/responses` | any compatible service, including self-hosted gateways |
| **Anthropic** | Messages API | Claude family, tool use, streaming, prefix caching |
| **Gemini** | Gemini API | provided by the JS bridge rather than the native core |

Tool definitions are emitted per platform variant (Windows / macOS / Linux), so the model sees shell syntax that
actually exists on your machine.

## Built-in tools

39 tools, all executed natively in Rust:

| Group | Tools |
| ----- | ----- |
| **Files** | `read_file` · `write_file` · `edit_file` · `delete_file` · `copy_move_file` · `list_files` · `file_info` · `mkdir` · `parse_document` · `present` |
| **Search** | `search_files_by_name` · `search_text_in_files` (ripgrep, respects `.gitignore`) |
| **Execution** | `execute_command` · `execute_script` · `start_background_service` · `get_background_service` · `kill_background_service` · `list_background_services` |
| **Web** | `web_search` · `web_fetch` (HTML → Markdown) |
| **Vision** | `vision_analyze` (on-device) |
| **Knowledge base** | `list_knowledge_bases` · `search_knowledge_base` · `write_to_knowledge_base` · `list_knowledge_base_documents` · `get_knowledge_base_document` · `delete_knowledge_base_document` |
| **Memory** | `memory_search` · `memory_recall` · `memory_write` |
| **Skills** | `list_skills` · `read_skill_source` |
| **MCP** | `list_mcp_resources` · `read_mcp_resource` |
| **Planning & interaction** | `todo_write` · `user_choice` · `get_current_time` |
| **History** | `list_messages` · `read_messages` (read back what compaction hid) |

`edit_file` refuses to write if the file changed since it was read (hash conflict detection). `present` declares an
**existing** file or `http(s)` URL as a deliverable — it stays pinned in the right panel instead of being replaced by
the next file you preview — and refuses anything the panel cannot render, rather than opening an unviewable tab.

## Extending

**Skills** are folders with a `SKILL.md` and any supporting files. They are plain Markdown instructions, loaded on
demand and visible to the model only when relevant — so 20 installed skills cost almost nothing until one is used.
Skills can be imported from a ZIP or installed from the plaza.

**Hooks** are TypeScript files stored under `<data dir>/hooks/`, bound to six points in the lifecycle:

| Hook | Runs | Can |
| ---- | ---- | --- |
| `request.before` | before a request is sent | rewrite the system prompt / headers, block the request |
| `message.before` | before the latest message | inspect or block it |
| `tool.before` | before a tool runs | rewrite arguments, deny the call |
| `tool.after` | after a tool returns | rewrite the result text |
| `response.after` | after the model answers | rewrite the final text |
| `session.before` | before a conversation turn | block it, or append to this turn's system prompt |

Plugins never receive your API key — only provider facts (type, base URL, name, config id). A failing plugin's policy is
explicit: `continue` or `block`.

**MCP** servers run as separate processes (stdio) or connect over SSE; their tools and resources appear alongside the
native ones.

## Project layout

```
virlen-app/
├── src/                    # frontend (React 19 + MobX + Sass, hexagonal)
│   ├── domain/             # pure business logic — no I/O
│   ├── infrastructure/     # adapters: providers, tools, repos
│   ├── services/           # application workflows
│   ├── ui/                 # chat, settings, workspace panel
│   └── tests/              # Vitest suite across domain / infra / services / ui
├── src-tauri/
│   ├── virlen-core/        # the engine — zero tauri:: dependency
│   │   ├── agent/          # chat loop, native tools, compression, memory, hooks, MCP
│   │   ├── sandbox/        # OS write isolation (Win / Linux / macOS)
│   │   ├── security/       # rule engine (text / regex / embedded QuickJS)
│   │   ├── rag/            # local knowledge base + vector store
│   │   ├── session_db/     # SQLite persistence (WAL, single writer)
│   │   └── vision/         # on-device vision (Quasivision)
│   ├── virlen-cli/         # headless CLI + terminal UI
│   └── src/                # GUI shell: windows, tray, commands
│       └── resources/      # vision models, tokenizer, bundled assets
├── docs/                   # architecture notes & decision log
└── public/                 # logo and static assets
```

Three crates, one direction: `virlen-core` ← `virlen-cli` ← `virlen-app`. The core never depends on Tauri; that is what
makes headless mode possible without a second implementation.

## Headless CLI

The CLI shares the app's database and settings, so `config set` changes what the desktop app reads:

```bash
pnpm cli config get                     # print all settings as JSON
pnpm cli config set defaultSelectModel gpt-4o
pnpm cli run "explain this repo"        # one agent turn; stdout = answer, stderr = tool progress
pnpm cli run --session <id> "continue"  # resume an existing session
pnpm cli chat                           # interactive TUI
pnpm cli list-session --json            # sessions / agents
pnpm virlen-cli memory list             # long-term memory: list, redistill, export, integrity check
```

Notes for scripts: non-TTY stdin means pending approvals are **denied** (fail-closed), and redirecting only
stdout/stderr leaves stdin attached — redirect stdin too (`< NUL` / `< /dev/null`) or the process will look stuck.
Providers implemented only in the JS bridge (Gemini) are unavailable here.

## Deployment

The app is distributed as platform installers (Tauri bundles: MSI/NSIS on Windows, DMG on macOS, AppImage/deb on Linux)
built by `.github/workflows/build-{windows,macos,linux}.yml`. The CLI ships as a ZIP with the vision models next to the
binary, so it runs after unzipping. A version tag (`v*`) runs the full quality gate — `tsc`, `vitest`, `cargo test
--workspace` — and a failing check blocks the release.

## Development

| Command | Description |
| ------- | ----------- |
| `pnpm dev` | frontend dev server |
| `pnpm tauri dev` | desktop app in dev mode |
| `pnpm test` | Vitest suite |
| `pnpm test:watch` / `pnpm test:ui` | watch mode / UI panel |
| `pnpm build` | type-check + production frontend build |
| `pnpm tauri build` | installers |
| `pnpm cli` | run the headless CLI from source |
| `pnpm build:cli` | release CLI binary |
| `pnpm update` | bump the version across all manifests |

Before touching the agent loop, the sandbox, or the message list, read the relevant section of
[`docs/agents/06-pitfalls-toolchain.md`](./docs/agents/06-pitfalls-toolchain.md). It records the real failures behind
each design decision, and a change that "looks simpler" is usually the one that was already tried.

## Contributing

Issues and pull requests are welcome — [open an issue](https://github.com/WeiChens/virlen-app/issues) or:

1. Fork the repo, branch from `main` (`git checkout -b feat/thing`).
2. Keep the three gates green: `npx tsc --noEmit`, `pnpm test`, `cargo test --workspace`.
3. Commit with a conventional prefix (`feat:`, `fix:`, `perf:`, `refactor:`, `docs:`, `chore:`).
4. Open the pull request and describe the failure you were seeing, not just the code you changed.

## Star History

[![Star History Chart](https://api.star-history.com/svg?repos=weichens%2Fvirlen-app&type=Date)](https://star-history.com/#weichens/virlen-app&Date)

## License

[MIT License](./LICENSE) © 2025 JianweiChen

<div align="center">
  <sub>Built with Rust, React and a strong dislike of mystery latency.</sub>
</div>
