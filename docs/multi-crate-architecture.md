# Agent workspace architecture

The Rust implementation is a Ports & Adapters workspace rooted at
`native/claude-code-rust`. A query travels in one direction:

```text
CLI / Desktop / Marketplace / Mobile / WASM
                    |
                    v
             agent-session
               /         \
              v           v
       agent-memory   agent-runtime
          /      |       |       \
 agent-context policy protocol tool-kernel
          ^                         ^
          |                         |
 agent-gateway       agent-tools / agent-mcp / agent-subagent
                              |
                              v
                         agent-memory
```

## Core crates

| Crate | Owns | Must not own |
| --- | --- | --- |
| `agent-protocol` | IDs, messages, query/run events and bottom-level ports | I/O, provider DTOs, UI |
| `agent-config` | Versioned provider, MCP, safety and runtime configuration | Runtime construction |
| `agent-gateway` | Provider clients, wire DTOs and stream normalization | Context or session state |
| `agent-context` | Prompt sections, budgets and three-level compaction | Provider implementations |
| `agent-policy` | Modes, permission precedence and quick/slow routing | Tool execution |
| `agent-tool-kernel` | Tool contracts, registry, schema, workspace grants and executor | Built-in or subagent implementations |
| `agent-memory` | Episodic and durable memory, SQLite/FTS5, hybrid recall, formation and Markdown projection | Provider clients, policy or runtime control flow |
| `agent-tools` | File, search, command, Git, task, note and plan adapters | Runtime control flow |
| `agent-mcp` | stdio/Streamable HTTP MCP and remote tool adapters | Session persistence |
| `agent-runtime` | Provider-independent model/tool loop and termination | Settings, storage or subagent implementation |
| `agent-subagent` | Definitions, lifecycle, background tasks, mailbox and sidechain events | Parent runtime internals |
| `agent-session` | Query service, transcript, approvals and v1→v2 migration | Provider wire types |
| `agent-extensions` | Skills, plugins, hooks and extension tools | Runtime ownership |

Application entry points live under `apps/`; JNI packaging lives under `ffi/`.
The root `claude_code_rs` library is a compatibility adapter for entry behavior
that has not yet moved to a dedicated app crate; new domain code must not be
added there.

## Query lifecycle

1. An input adapter creates a `QueryCommand` with strong session/run IDs.
2. `agent-session` persists `QueryStarted` and the user message before model I/O.
3. `agent-session` recalls scoped evidence through `agent-memory` and adds provider-independent `MemoryEvidence` to `RunRequest`.
4. The application assembler injects Gateway, Context, Policy, Tool and cancellation ports.
5. `agent-runtime` renders memory as untrusted user context, prepares context every turn and consumes normalized `ModelEvent`s.
6. Tool calls pass schema validation, workspace normalization and `ToolAuthorizer`.
7. `Ask` is persisted as `ApprovalRequested` before `Suspended` is returned.
8. Tool errors, denial, timeout and cancellation become `ToolResult` and return to the loop.
9. Terminal queries append searchable episodic history; final answer, quick path, step limit, context blocked, cancellation and infrastructure failure remain distinct outcomes.

Subagents use `RuntimeFactory`; background completion returns through
`RuntimeMailbox`. Runtime never references the subagent implementation.

## Persistence

Session v2 stores `schema_version` in the manifest and transcript envelopes.
Opening v1 takes a migration lock, validates every event, writes temporary v2
files, preserves `.v1.bak` copies and atomically renames indexes. Unknown or
corrupt events abort before replacement. Artifact paths and bytes are unchanged.

Android Room stays at v4 with explicit `MIGRATION_1_2`, `MIGRATION_2_3` and
`MIGRATION_3_4`; destructive fallback is prohibited.

Long-term memory uses a separate versioned SQLite database. `memory_records`
stores active, superseded and forgotten facts with provenance and validity;
`memory_episodes` is append-only. FTS5 indexes are updated in the same
transaction. Markdown files are bounded, atomic projections and are never the
authoritative store.

## Enforced boundaries

Run `scripts/check-rust-architecture.ps1`. It reads `cargo metadata` and rejects
reverse dependencies, `anyhow` in core, `reqwest` outside Gateway/MCP, UI/FFI
dependencies in core, and core source files above 800 lines.

In particular, Runtime and Context may consume `agent-protocol::MemoryEvidence`
but must not depend on `agent-memory`. Session and built-in memory tools own the
memory port integration.
