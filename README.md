# AGIOS — Agent General-purpose Input/Output System

A Rust-powered agent platform with a web UI, terminal UI (ratatui), and CLI. Provides a streaming Plan→Execute→Compile dispatch pipeline backed by any OpenAI-compatible LLM.

## Quick Start

```bash
# Initialize (or use `agios llm add` for multi-provider)
agios init

# Start the web UI
agios web --port 9090

# Or use the terminal UI
agios tui

# Run a one-shot task via CLI
agios run "explain how Rust's borrow checker works"
```

## Build

```bash
cargo build --release
./target/release/agios web
```

## Features

- **Web UI** — Chat interface with session management, file/project management, skill marketplace, GitHub push/pull, Supabase sync
- **Streaming Dispatch** — Plan → Execute (AgentRuntime with tools) → Compile, streamed as NDJSON
- **Provider Management** — Multiple OpenAI-compatible LLM providers with dynamic model switching
- **Skills System** — Curated skills embedded in binary, extensible via JSON, installable from registry/URL
- **Session Checkpoints** — SQLite-backed, resume any session
- **File Watching** — Watch files/directories and react to changes
- **WeChat Integration** — WeChat Official Account and personal account support

## Commands

| Command | Description |
|---------|-------------|
| `agios run <prompt>` | Run an agent session (CLI) |
| `agios web` | Start the web UI |
| `agios tui` | Terminal UI (ratatui) |
| `agios llm list/add/remove/default` | Manage LLM providers |
| `agios skill list/search/install` | Manage skills |
| `agios status` | Show system status |
| `agios watch` | Watch files and react |
| `agios init` | Initialize configuration |

## Project & File Management

AGIOS provides a full project system in the web UI: create projects, manage files with version history, sync with GitHub (push/pull), and sync with Supabase for off-device storage.

## API Endpoints

- `POST /api/dispatch/stream` — Streaming agent dispatch (NDJSON)
- `POST /api/chat/simple` — Direct LLM call
- `GET/POST /api/providers` — Provider CRUD
- `GET/POST /api/skills` — Skill management
- `GET /api/sessions` — Session history
- `GET/POST /api/projects` — Project management
- `POST /api/github/push` — Push file to GitHub
- `POST /api/github/pull` — Pull file from GitHub
- `POST /api/supabase/sync` — Sync with Supabase

## Configuration

Stored in `~/.agios/`:

```
~/.agios/
├── config.json          # Legacy single-provider config
├── providers.json       # Multi-provider config
├── skills/              # Custom skills (*.json)
├── data/
│   └── agios.db         # SQLite sessions database
```

## Tech Stack

- **Runtime**: Rust + tokio + axum
- **LLM**: OpenAI-compatible API (any provider)
- **Storage**: SQLite (rusqlite)
- **UI**: axum + server-rendered HTML/JS (web), ratatui + crossterm (tui)
