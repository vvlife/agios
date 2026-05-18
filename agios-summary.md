# AGIOS - Agent Web UI

## What it is
A Rust + axum web server providing a chat-driven Plan→Build→Compile dispatch pipeline with streaming execution, plus provider/model/skill management UI.

## Build & Run
```
cargo build
cargo run -- web --port 9090
```

## Key Endpoints
- `POST /api/dispatch/stream` — streaming plan→execute→compile (NDJSON)
- `POST /api/chat/simple` — direct LLM call (no runtime)
- `GET/POST /api/providers` — provider CRUD; `POST /api/provider` — switch active
- `GET/POST/PUT/DELETE /api/skills` — skill CRUD; search/install/import
- `GET /api/sessions` — session history; `GET /api/sessions/:id` — messages

## Architecture
- **Dispatch Pipeline**: Planner (no tools) → Executor (AgentRuntime per step, chained context) → Compiler (synthesises final answer)
- **AgentRuntime**: LLM think-act-observe loop with tools (read/write file, run_command, web_fetch, think)
- **Skills**: 12 curated skills embedded in binary (no network for install), stored in `~/.agios/skills/*.json`
- **Sessions**: Checkpoint-based, stored in SQLite `~/.agios/data/agios.db`
- **Streaming**: NDJSON (`application/x-ndjson`), one JSON object per line

## Recent Changes (May 17)
1. **Live progress visualization**: Dispatch steps now emit `thinking` events with tool name + args preview during execution, shown in real-time per step in the UI
2. **Skills fix**: All 12 curated skills have full instructions embedded in binary; `install_by_name()` uses embedded content first, no network needed
3. **UI improvements**: Marketplace redesign with curated chip grid, search results styling, installed indicators
4. **Back-to-skills fix**: `renderSkills()` now rebuilds tab pane if DOM was replaced by Marketplace view
