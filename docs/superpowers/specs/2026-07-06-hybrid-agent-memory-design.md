# Hybrid Agent Memory Design

## Status

Approved for implementation on 2026-07-06. This document turns the accepted local-first memory proposal into concrete Rust boundaries for RustAgent.

## Goals

- Preserve every session, model, tool, approval, and outcome event as immutable episodic history.
- Store durable facts, preferences, procedures, gotchas, and core constraints with scope, provenance, confidence, and validity time.
- Retrieve compact evidence through lexical and optional vector paths, fuse the results, reject low-confidence recall, and honor a strict token budget.
- Keep memory inspectable through Markdown projections and explicit tools.
- Keep `agent-runtime` independent of storage, extraction models, and memory implementations.
- Support local-first desktop, CLI, Android bridge, and future WASM adapters through ports.

## Non-goals

- Persisting hidden chain-of-thought.
- Treating recalled memory as an authorization or policy mechanism.
- Replacing source code, Git history, or current workspace inspection with stale summaries.
- Requiring a graph database in the first implementation.
- Deleting raw history when a derived memory is superseded or forgotten.

## Architecture

The workspace gains a thirteenth core crate, `agent-memory`.

```text
apps / adapters
      |
agent-session ---------> agent-memory
      |                       |
      v                       v
agent-runtime            SQLite + FTS5
      |
agent-context
```

Dependency rules:

- `agent-memory -> agent-protocol`
- `agent-session -> agent-memory + agent-protocol`
- `agent-tools -> agent-memory + agent-tool-kernel`
- `agent-runtime` does not depend on `agent-memory`.
- `agent-context` does not depend on `agent-memory`.
- Provider-specific embedding and extraction adapters remain outside `agent-memory`.

Session recalls memory before constructing `RunRequest`. The request carries provider-independent `MemoryEvidence` values defined in `agent-protocol`. Runtime renders the evidence as a soft user-context message with source and time metadata; it never promotes memory to policy or required system instructions.

## Memory model

### Working memory

Current messages, plans, mailbox events, and tool results. It is context-resident and not copied into the long-term memory table.

### Episodic memory

Append-only `MemoryEpisode` records retain the source payload and timestamp. Session transcripts remain authoritative; the memory database stores searchable episode references and bounded payloads for deep recall.

### Semantic memory

Atomic facts and preferences. Every record includes:

- `MemoryId`
- `MemoryScope` (`user`, `project`, `agent`, or `team`)
- `MemoryKind` (`fact`, `preference`, `procedure`, `gotcha`, or `core`)
- content and tags
- `valid_from`, `valid_to`, and `recorded_at`
- confidence and importance
- source event references
- superseded record IDs
- optional embedding

### Procedural memory

Procedures and gotchas use the same record model but are projected into human-readable runbook Markdown. They must contain evidence of an observed outcome or an explicit user instruction.

### Core memory

Small, explicit, high-importance constraints. Core memories participate in recall but still obey scope, validity, and provenance rules. They are context, not permission policy.

## Write path

1. Session synchronously persists the user event before model I/O.
2. Session appends a bounded `MemoryEpisode` after a query reaches a terminal outcome.
3. Explicit `memory_write` calls validate scope, confidence, time ranges, and secret-like content before upsert.
4. A background `MemoryFormationService` accepts a provider-independent `MemoryExtractor` port. It extracts candidates from episodes and upserts them transactionally.
5. If a new record supersedes older records, the transaction closes their validity interval and marks them superseded; it never deletes provenance.
6. Projection refresh is atomic and derived from active records.

Automatic formation must reject secrets, hidden reasoning, empty content, transient status, and facts that are directly derivable from the current repository. Provider adapters may add stronger classifiers, but the core enforces structural validation.

## Retrieval path

`MemoryService::recall` receives a `RecallQuery` containing scopes, kinds, query text, optional subqueries, optional embedding, `as_of`, result limit, token budget, and minimum score.

Retrieval performs:

1. FTS5 lexical recall for the query and subqueries.
2. Optional cosine recall across records with compatible embeddings.
3. Scope, kind, status, and bi-temporal validity filtering.
4. Reciprocal-rank fusion of lexical and vector ranks.
5. Re-ranking with similarity, confidence, importance, and recency.
6. Content-similarity deduplication without collapsing distinct facts merely because tags match.
7. Low-confidence rejection. Empty evidence is a valid successful result.
8. Score-based selection under the token budget, followed by chronological presentation.

The output is a `RecallBundle` of evidence with IDs, content, score, confidence, time, and source references. Runtime wraps it in `<memory-evidence>` and instructs the model to verify current workspace state.

## Agentic deep recall

`memory_search`, `memory_get`, `memory_write`, and `memory_forget` tools expose the same service. A normal query uses fast recall. When evidence is absent or insufficient, the model can explicitly search memory and episodes using the tools instead of receiving an unconditional extra selector-model call.

## Storage

The default adapter is `SqliteMemoryStore` using bundled SQLite and FTS5.

Tables:

- `memory_records`: current and superseded structured records.
- `memory_fts`: lexical index maintained in the same transaction.
- `memory_episodes`: append-only searchable episode payloads.
- `memory_schema`: schema version.

Embeddings are optional JSON-encoded float arrays in v1. `VectorIndex` remains a port so an HNSW, sqlite-vec, or hosted adapter can replace the scan without changing session or runtime.

Markdown projection creates:

```text
memory/
|- MEMORY.md
|- facts.md
|- preferences.md
|- procedures.md
|- gotchas.md
`- core.md
```

`MEMORY.md` is capped at 200 lines and 25 KiB. Projection files are audit views, not the only copy of data.

## Failure handling

- Failure to append the authoritative session event fails the query as it does today.
- Recall failure is reported through a store error and does not silently fabricate evidence.
- Empty or low-confidence recall returns an empty bundle.
- Failure to append the post-run episode is observable but does not rewrite the completed model outcome.
- A failed projection refresh leaves the previous files intact.
- A failed formation batch leaves its source episodes and previous records untouched.

## Privacy and safety

- Memory is namespaced by scope and cannot be searched across undeclared scopes.
- Secret-like input is rejected by default.
- Forget is a soft-delete with audit metadata; a separate administrative purge can be added later.
- Evidence always carries provenance.
- Memory cannot grant tool permissions or override recent user instructions.

## Evaluation

Unit and contract tests cover:

- SQLite persistence and schema re-open.
- FTS lexical recall.
- vector/lexical fusion and deterministic ordering.
- temporal supersession and as-of recall.
- scope isolation.
- low-confidence rejection and token budgets.
- formation transaction behavior.
- atomic Markdown projection.
- memory tools and session-to-runtime evidence injection.
- architecture dependency rules.

The long-term benchmark plan tracks Recall@5, MRR, temporal update accuracy, abstention precision, stale-conflict rate, evidence token count, and p95 retrieval latency. LongMemEval and LongMemEval-V2 fixtures can be added as non-blocking benchmark targets after the core contract is stable.

## Migration

- Existing JSONL transcripts remain unchanged and authoritative.
- Existing project `MEMORY.md` and topic files remain readable by the compatibility prompt builder.
- The unused legacy `MemoryManager` is not deleted in the first migration; new code must not depend on it.
- Importing legacy Markdown or JSON memory is an explicit adapter operation, not an implicit startup mutation.
- README and architecture checks are updated from 12 to 13 core crates.

