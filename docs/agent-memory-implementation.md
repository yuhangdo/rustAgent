# Agent memory implementation

This document describes the implementation shipped in `agent-memory` and its
integration with Session, Runtime and built-in tools. The approved architecture
and trade-offs are recorded in
[`Hybrid Agent Memory Design`](superpowers/specs/2026-07-06-hybrid-agent-memory-design.md).

## Boundaries

`agent-memory` is the thirteenth core crate. It depends only on
`agent-protocol` among project crates. The allowed integration edges are:

```text
agent-session -> agent-memory -> agent-protocol
agent-tools   -> agent-memory -> agent-protocol
agent-runtime -> agent-protocol::MemoryEvidence
agent-context -> agent-protocol::MemoryEvidence (indirectly through Message)
```

Runtime and Context deliberately have no storage dependency. Session recalls
evidence before a run and passes it through `RunRequest.memory`. Runtime renders
that evidence as a leading user-context message marked as untrusted and
fallible; memory therefore cannot grant permissions or override the current
request.

## Data model

The long-term model has four layers:

- Working memory remains in Context and the current transcript.
- `MemoryEpisode` is append-only searchable query history.
- `MemoryRecord` stores fact, preference, procedure, gotcha and core memories.
- Markdown files are bounded projections for inspection, not source data.

Every durable record has a strong ID, explicit user/project/agent/team scope,
kind, content, tags, confidence, importance, provenance, recorded time,
validity interval, superseded IDs, optional embedding and active/superseded/
forgotten status. Empty scope/content, invalid confidence or time ranges,
non-finite embeddings and common secret-shaped payloads are rejected before a
write.

## SQLite schema

`SqliteMemoryStore` uses bundled SQLite and initializes schema version 1:

| Object | Purpose |
| --- | --- |
| `memory_schema` | Database schema version |
| `memory_records` | Structured active, superseded and forgotten records |
| `memory_scope_status_idx` | Scope/status filtering |
| `memory_validity_idx` | as-of validity filtering |
| `memory_fts` | FTS5 index over content and tags |
| `memory_episodes` | Append-only terminal query payloads |
| `episode_fts` | FTS5 index over episode payloads |

Batch writes, FTS updates and supersession run in one transaction. A new record
may supersede only IDs in the same scope; the previous record is closed at the
new validity time and retained for as-of recall. Forget is a soft delete with a
reason and removal from the live FTS index.

## Retrieval

`MemoryService::recall` receives explicit scopes and supports kind filters,
subqueries, an optional query embedding, as-of time, result count, minimum
score and token budget.

The implementation performs FTS5 retrieval for each lexical path, optional
cosine retrieval for compatible stored vectors, then reciprocal-rank fusion.
The final score is:

```text
0.35 * fused rank
+ 0.25 * lexical strength
+ 0.20 * vector similarity
+ 0.12 * confidence
+ 0.06 * importance
+ 0.02 * 30-day half-life recency
```

Candidates are filtered by scope, kind, active status and validity before
ranking. Results below `min_score`, duplicate normalized content and items that
exceed the token budget are rejected. Selection is score-first; accepted
evidence is presented chronologically. Empty recall is a successful result.

Default configuration is eight items, minimum relevance `0.35` and a 4,000
token evidence budget. The vector path is optional: v1 stores vectors as float
arrays and scans eligible records, leaving room for an HNSW or sqlite-vec
adapter without changing Session or Runtime contracts.

## Write and formation paths

Session first persists authoritative transcript events. After a terminal query
it appends a bounded episode containing the user input and outcome. A memory
database failure does not fabricate evidence or rewrite a completed model
outcome.

`MemoryFormationService` accepts a provider-independent `MemoryExtractor`.
It validates every candidate, rejects secret-like or malformed candidates,
writes accepted records as one batch, then optionally refreshes the Markdown
projection. Extractor failure stores no partial batch.

`MarkdownMemoryProjection` writes `MEMORY.md`, `facts.md`, `preferences.md`,
`procedures.md`, `gotchas.md` and `core.md`. Only active records are projected.
The index is capped at 200 lines and 25 KiB, individual lines are bounded, and
temporary/backup replacement prevents a failed refresh from truncating the
previous view.

## Built-in tools

`register_memory_tools` adds four tools to an existing `ToolRegistry`:

| Tool | Access | Behavior |
| --- | --- | --- |
| `memory_search` | read-only | Scoped structured recall plus matching episodes |
| `memory_get` | read-only | Fetch one record, including provenance/status |
| `memory_write` | write, serial | Validate and write/supersede a record |
| `memory_forget` | write, serial | Soft-delete with an audit reason |

Write and forget therefore pass through the existing `ToolAuthorizer` and
approval flow. All calls require explicit scope or ID; no tool can search every
scope implicitly.

## Configuration

`agent-config::MemorySettings` contains:

```text
enabled
database_path              # old JSON key `path` remains a serde alias
auto_memory_directory      # compatibility projection/import location
consolidation_interval
max_memories
recall_limit               # default 8
min_relevance              # default 0.35
evidence_token_budget      # default 4000
projection_enabled         # default true
```

Old settings files receive defaults per field. A legacy `path` value is kept
verbatim rather than silently moving user data. New defaults use
`~/.claude-code/memory.db`.

## Tests and operational limits

Contract tests cover model validation, schema re-open, scope isolation,
append-only episodes, supersession/as-of recall, soft forget, lexical/vector
fusion, subqueries, low-confidence rejection, budgets, transactional
formation, atomic projections, tool access, Session recall and Runtime
rendering. Workspace architecture tests forbid `agent-runtime -> agent-memory`
and `agent-context -> agent-memory`.

Current intentional limits:

- Embedding generation is an adapter concern; the core accepts optional vectors.
- v1 uses a bounded vector scan rather than an ANN index.
- Automatic formation scheduling is owned by an application adapter; the core
  provides the deterministic formation service.
- Legacy Markdown import is explicit and is not performed during startup.
- Hard administrative purge and encryption-at-rest can be added as separate
  audited adapters without weakening soft-delete semantics.
