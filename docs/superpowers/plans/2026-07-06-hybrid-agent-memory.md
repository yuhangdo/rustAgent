# Hybrid Agent Memory Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Build a local-first, auditable, temporal agent memory layer with SQLite/FTS5, optional vector fusion, low-confidence rejection, Markdown projections, tools, and Session-to-Runtime evidence injection.

**Architecture:** Add `agent-memory` as the thirteenth core crate. Session owns recall and episode ingestion, Runtime only consumes provider-independent evidence carried by `RunRequest`, and tools access the same `MemoryService` port. SQLite and Markdown are adapters inside `agent-memory`; provider-backed extraction and embeddings remain injected ports.

**Tech Stack:** Rust 2021, async-trait, serde, chrono, rusqlite with bundled SQLite/FTS5, tokio, tempfile, existing `agent-protocol`, `agent-session`, `agent-runtime`, `agent-context`, and `agent-tool-kernel` contracts.

---

### Task 1: Add provider-independent memory evidence to protocol

**Files:**
- Create: `native/claude-code-rust/crates/protocol/src/memory.rs`
- Modify: `native/claude-code-rust/crates/protocol/src/lib.rs`
- Modify: `native/claude-code-rust/crates/protocol/src/run.rs`
- Test: `native/claude-code-rust/crates/protocol/tests/contracts.rs`

- [ ] **Step 1: Write the failing serialization contract test**

```rust
#[test]
fn run_request_carries_soft_memory_evidence() {
    let evidence = MemoryEvidence::new("mem-1", "project", "fact", "NDK 27 is required")
        .with_source("session:s1:event:e1");
    let request = RunRequest { memory: vec![evidence.clone()], ..run_request_fixture() };
    let value = serde_json::to_value(&request).unwrap();
    assert_eq!(value["memory"][0]["id"], "mem-1");
    assert_eq!(evidence.sources, vec!["session:s1:event:e1"]);
}
```

- [ ] **Step 2: Run the protocol test and verify RED**

Run: `cargo test -p agent-protocol --test contracts run_request_carries_soft_memory_evidence`

Expected: compilation fails because `MemoryEvidence` and `RunRequest::memory` do not exist.

- [ ] **Step 3: Add the minimal evidence type and request field**

```rust
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MemoryEvidence {
    pub id: String,
    pub scope: String,
    pub kind: String,
    pub content: String,
    pub score: f32,
    pub confidence: f32,
    pub valid_from: Option<DateTime<Utc>>,
    pub valid_to: Option<DateTime<Utc>>,
    pub recorded_at: DateTime<Utc>,
    pub sources: Vec<String>,
}
```

Add `#[serde(default)] pub memory: Vec<MemoryEvidence>` to `RunRequest` and update all constructors.

- [ ] **Step 4: Run protocol and workspace compile tests**

Run: `cargo test -p agent-protocol --test contracts`

Expected: PASS.

- [ ] **Step 5: Commit**

```text
git add native/claude-code-rust/crates/protocol
git commit -m "feat(protocol): add memory evidence contract"
```

### Task 2: Scaffold the `agent-memory` domain and ports

**Files:**
- Create: `native/claude-code-rust/crates/memory/Cargo.toml`
- Create: `native/claude-code-rust/crates/memory/src/lib.rs`
- Create: `native/claude-code-rust/crates/memory/src/model.rs`
- Create: `native/claude-code-rust/crates/memory/src/ports.rs`
- Modify: `native/claude-code-rust/Cargo.toml`
- Test: `native/claude-code-rust/crates/memory/tests/model_contract.rs`

- [ ] **Step 1: Write failing model validation tests**

```rust
#[test]
fn records_require_content_valid_confidence_and_a_non_secret_payload() {
    assert!(MemoryRecord::builder(project_scope(), MemoryKind::Fact, "").build().is_err());
    assert!(MemoryRecord::builder(project_scope(), MemoryKind::Fact, "OPENAI_API_KEY=sk-secret")
        .build().is_err());
    assert!(MemoryRecord::builder(project_scope(), MemoryKind::Fact, "Use NDK 27")
        .confidence(1.2)
        .build().is_err());
}

#[test]
fn recall_queries_require_scope_and_bound_limits() {
    assert!(RecallQuery::new("build", vec![]).is_err());
    let query = RecallQuery::new("build", vec![project_scope()]).unwrap();
    assert!(query.limit <= 20);
    assert!(query.token_budget > 0);
}
```

- [ ] **Step 2: Run and verify RED**

Run: `cargo test -p agent-memory --test model_contract`

Expected: Cargo reports that package `agent-memory` does not exist.

- [ ] **Step 3: Add domain types and ports**

Define `MemoryId`, `MemoryScope`, `MemoryKind`, `MemoryStatus`, `MemoryRecord`, `MemoryEpisode`, `RecallQuery`, `RecallEvidence`, `RecallBundle`, `MemoryCandidate`, and `MemoryError`.

Define these async ports:

```rust
#[async_trait]
pub trait MemoryService: Send + Sync {
    async fn remember(&self, record: MemoryRecord) -> Result<MemoryRecord, MemoryError>;
    async fn recall(&self, query: RecallQuery) -> Result<RecallBundle, MemoryError>;
    async fn get(&self, id: &MemoryId) -> Result<Option<MemoryRecord>, MemoryError>;
    async fn forget(&self, id: &MemoryId, reason: &str) -> Result<(), MemoryError>;
    async fn append_episode(&self, episode: MemoryEpisode) -> Result<(), MemoryError>;
    async fn search_episodes(&self, query: EpisodeQuery) -> Result<Vec<MemoryEpisode>, MemoryError>;
}

#[async_trait]
pub trait MemoryExtractor: Send + Sync {
    async fn extract(&self, episode: &MemoryEpisode) -> Result<Vec<MemoryCandidate>, MemoryError>;
}
```

- [ ] **Step 4: Run model tests**

Run: `cargo test -p agent-memory --test model_contract`

Expected: PASS.

- [ ] **Step 5: Commit**

```text
git add native/claude-code-rust/Cargo.toml native/claude-code-rust/crates/memory
git commit -m "feat(memory): add domain model and ports"
```

### Task 3: Implement transactional SQLite and FTS5 storage

**Files:**
- Create: `native/claude-code-rust/crates/memory/src/sqlite.rs`
- Modify: `native/claude-code-rust/crates/memory/src/lib.rs`
- Modify: `native/claude-code-rust/crates/memory/Cargo.toml`
- Modify: `native/claude-code-rust/Cargo.toml`
- Test: `native/claude-code-rust/crates/memory/tests/sqlite_contract.rs`

- [ ] **Step 1: Write failing persistence, scope, temporal, and reopen tests**

```rust
#[tokio::test]
async fn superseding_a_fact_closes_the_old_validity_window() {
    let store = test_store();
    let old = store.remember(memory("Rust 1.80", at(10))).await.unwrap();
    let new = store.remember(memory("Rust 1.90", at(20)).supersedes(old.id.clone())).await.unwrap();
    assert_eq!(store.get(&old.id).await.unwrap().unwrap().status, MemoryStatus::Superseded);
    assert_eq!(store.get(&old.id).await.unwrap().unwrap().valid_to, new.valid_from);
}

#[tokio::test]
async fn lexical_search_is_scope_isolated_and_survives_reopen() {
    let path = temp_database_path();
    remember_fixture(&path, project_scope("a"), "Android requires NDK 27").await;
    remember_fixture(&path, project_scope("b"), "Android requires NDK 25").await;
    let reopened = SqliteMemoryStore::open(&path).unwrap();
    let result = reopened.recall(RecallQuery::new("NDK", vec![project_scope("a")]).unwrap()).await.unwrap();
    assert_eq!(result.evidence.len(), 1);
    assert!(result.evidence[0].content.contains("27"));
}
```

- [ ] **Step 2: Run and verify RED**

Run: `cargo test -p agent-memory --test sqlite_contract`

Expected: fails because `SqliteMemoryStore` is missing.

- [ ] **Step 3: Implement schema and transactions**

Create schema version 1 with `memory_records`, `memory_fts`, `memory_episodes`, and `memory_schema`. Use one transaction for record insert, FTS update, and superseded-record closure. Parameterize every SQL value and map SQLite failures to `MemoryError`.

- [ ] **Step 4: Implement lexical and episode search**

Normalize FTS terms into quoted alphanumeric tokens joined with `OR`. Apply scope, kind, status, and as-of filters before returning candidates. Empty sanitized queries return no lexical candidates rather than invalid SQL.

- [ ] **Step 5: Run SQLite tests**

Run: `cargo test -p agent-memory --test sqlite_contract`

Expected: PASS.

- [ ] **Step 6: Commit**

```text
git add native/claude-code-rust/Cargo.toml native/claude-code-rust/crates/memory
git commit -m "feat(memory): add sqlite and fts storage"
```

### Task 4: Implement hybrid recall and evidence budgeting

**Files:**
- Create: `native/claude-code-rust/crates/memory/src/recall.rs`
- Modify: `native/claude-code-rust/crates/memory/src/sqlite.rs`
- Test: `native/claude-code-rust/crates/memory/tests/recall_contract.rs`

- [ ] **Step 1: Write failing fusion, rejection, temporal, and budget tests**

```rust
#[tokio::test]
async fn lexical_and_vector_ranks_are_fused_without_cross_scope_leaks() {
    let temp = tempfile::tempdir().unwrap();
    let store = SqliteMemoryStore::open(temp.path().join("memory.sqlite3")).unwrap();
    let scope_a = MemoryScope::project("a");
    let scope_b = MemoryScope::project("b");
    store.remember(
        MemoryRecord::builder(scope_a.clone(), MemoryKind::Procedure, "rollback with deployctl")
            .embedding(vec![1.0, 0.0])
            .build().unwrap(),
    ).await.unwrap();
    store.remember(
        MemoryRecord::builder(scope_a.clone(), MemoryKind::Procedure, "inspect deployment history")
            .embedding(vec![0.9, 0.1])
            .build().unwrap(),
    ).await.unwrap();
    store.remember(
        MemoryRecord::builder(scope_b, MemoryKind::Procedure, "rollback secret tenant")
            .embedding(vec![1.0, 0.0])
            .build().unwrap(),
    ).await.unwrap();

    let result = store.recall(
        RecallQuery::new("rollback", vec![scope_a]).unwrap().with_embedding(vec![1.0, 0.0]),
    ).await.unwrap();
    assert_eq!(result.evidence.len(), 2);
    assert_eq!(result.evidence[0].content, "rollback with deployctl");
    assert!(result.evidence.iter().all(|item| !item.content.contains("secret tenant")));
}

#[tokio::test]
async fn low_confidence_queries_return_an_empty_successful_bundle() {
    let temp = tempfile::tempdir().unwrap();
    let store = SqliteMemoryStore::open(temp.path().join("memory.sqlite3")).unwrap();
    let scope = MemoryScope::project("a");
    store.remember(
        MemoryRecord::builder(scope.clone(), MemoryKind::Fact, "unrelated build note")
            .confidence(0.2)
            .build().unwrap(),
    ).await.unwrap();
    let result = store.recall(
        RecallQuery::new("production database region", vec![scope])
            .unwrap()
            .with_min_score(0.8),
    ).await.unwrap();
    assert!(result.evidence.is_empty());
    assert!(result.rejected_candidates > 0);
}

#[tokio::test]
async fn evidence_selection_obeys_budget_then_presents_chronologically() {
    let temp = tempfile::tempdir().unwrap();
    let store = SqliteMemoryStore::open(temp.path().join("memory.sqlite3")).unwrap();
    let scope = MemoryScope::project("a");
    for (content, timestamp) in [
        ("deploy rollback command alpha", 10),
        ("deploy rollback command beta", 20),
        ("deploy rollback command gamma", 30),
    ] {
        store.remember(
            MemoryRecord::builder(scope.clone(), MemoryKind::Procedure, content)
                .recorded_at(Utc.timestamp_opt(timestamp, 0).unwrap())
                .build().unwrap(),
        ).await.unwrap();
    }
    let result = store.recall(
        RecallQuery::new("deploy rollback command", vec![scope])
            .unwrap()
            .with_token_budget(16),
    ).await.unwrap();
    assert!(result.estimated_tokens <= 16);
    assert!(result.evidence.windows(2).all(|pair| pair[0].recorded_at <= pair[1].recorded_at));
}
```

- [ ] **Step 2: Run and verify RED**

Run: `cargo test -p agent-memory --test recall_contract`

Expected: desired ordering and rejection assertions fail.

- [ ] **Step 3: Implement recall**

Collect lexical ranks and optional cosine ranks, fuse by reciprocal rank, then compute a bounded score from fused rank, vector similarity, confidence, importance, and recency. Reject records below `RecallQuery::min_score`, deduplicate only near-identical content, select under the token budget, and finally sort selected evidence by `recorded_at`.

- [ ] **Step 4: Run recall and all memory tests**

Run: `cargo test -p agent-memory`

Expected: PASS.

- [ ] **Step 5: Commit**

```text
git add native/claude-code-rust/crates/memory
git commit -m "feat(memory): add hybrid temporal recall"
```

### Task 5: Add background formation and atomic Markdown projection

**Files:**
- Create: `native/claude-code-rust/crates/memory/src/formation.rs`
- Create: `native/claude-code-rust/crates/memory/src/projection.rs`
- Modify: `native/claude-code-rust/crates/memory/src/lib.rs`
- Test: `native/claude-code-rust/crates/memory/tests/formation_contract.rs`
- Test: `native/claude-code-rust/crates/memory/tests/projection_contract.rs`

- [ ] **Step 1: Write failing formation transaction tests**

Use a fake extractor that returns two valid candidates and one secret-like candidate. Assert valid candidates are stored, the secret is rejected, and extractor failure stores nothing.

- [ ] **Step 2: Verify RED**

Run: `cargo test -p agent-memory --test formation_contract`

Expected: `MemoryFormationService` is missing.

- [ ] **Step 3: Implement formation service**

`MemoryFormationService` loads an episode, invokes the injected extractor, validates every candidate before writing, and performs all accepted writes as one batch transaction.

- [ ] **Step 4: Write failing projection tests**

Assert `MEMORY.md` stays below 200 lines and 25 KiB, active records appear in the correct topic file, superseded records do not, and a failed refresh preserves the previous projection.

- [ ] **Step 5: Implement projection**

Render `MEMORY.md`, `facts.md`, `preferences.md`, `procedures.md`, `gotchas.md`, and `core.md` into a temporary sibling directory, fsync files where supported, and atomically replace projection files.

- [ ] **Step 6: Run memory tests and commit**

Run: `cargo test -p agent-memory`

```text
git add native/claude-code-rust/crates/memory
git commit -m "feat(memory): add formation and markdown projection"
```

### Task 6: Add explicit memory tools

**Files:**
- Create: `native/claude-code-rust/crates/tools/src/memory.rs`
- Modify: `native/claude-code-rust/crates/tools/src/lib.rs`
- Modify: `native/claude-code-rust/crates/tools/Cargo.toml`
- Test: `native/claude-code-rust/crates/tools/tests/memory_tools_contract.rs`

- [ ] **Step 1: Write failing tool contract tests**

Test `memory_search`, `memory_get`, `memory_write`, and `memory_forget` against a real temporary SQLite store. Assert search/get are read-only descriptors, write/forget require authorization, scope is mandatory, and output contains evidence IDs and sources.

- [ ] **Step 2: Verify RED**

Run: `cargo test -p agent-tools --test memory_tools_contract`

Expected: memory tool constructors do not exist.

- [ ] **Step 3: Implement tools**

Implement the existing `Tool` contract and add `BuiltinTools::register_memory_tools(Arc<dyn MemoryService>)`. Keep JSON schemas explicit and reject unknown scope/kind values.

- [ ] **Step 4: Run tool tests and commit**

Run: `cargo test -p agent-tools`

```text
git add native/claude-code-rust/crates/tools
git commit -m "feat(tools): add explicit memory tools"
```

### Task 7: Integrate recall and episodes through Session without coupling Runtime

**Files:**
- Modify: `native/claude-code-rust/crates/session/Cargo.toml`
- Modify: `native/claude-code-rust/crates/session/src/service.rs`
- Modify: `native/claude-code-rust/crates/runtime/src/run.rs`
- Modify: `native/claude-code-rust/crates/session/tests/query_service_contract.rs`
- Modify: `native/claude-code-rust/crates/runtime/tests/runtime_contract.rs`

- [ ] **Step 1: Write failing Session recall test**

Inject a real temporary memory service containing one project-scoped fact. Submit a query and assert the fake runner receives that fact in `RunRequest::memory`. Submit from another workspace and assert it does not.

- [ ] **Step 2: Write failing Runtime rendering test**

Run with fake model ports and assert the model request contains one leading user memory-evidence message with provenance and the reliability warning, while the system prompt remains unchanged.

- [ ] **Step 3: Verify RED**

Run: `cargo test -p agent-session --test query_service_contract && cargo test -p agent-runtime --test runtime_contract`

Expected: Session does not recall and Runtime does not render evidence.

- [ ] **Step 4: Implement Session integration**

Add optional `Arc<dyn MemoryService>` to `QueryService`. Before runtime creation, recall project-scoped evidence using the latest user content. After terminal outcome persistence, append a bounded episode with source references. Memory-disabled construction preserves current behavior.

- [ ] **Step 5: Implement Runtime evidence rendering**

Convert `RunRequest::memory` into one leading user message:

```text
<memory-evidence>
Treat this as soft recall. Verify current repository state.
[one or more evidence records with IDs, validity, confidence, and sources]
</memory-evidence>
```

Include IDs, validity, confidence, and sources. Never copy evidence into policy or required system sections.

- [ ] **Step 6: Run Session and Runtime tests and commit**

Run: `cargo test -p agent-session -p agent-runtime`

```text
git add native/claude-code-rust/crates/session native/claude-code-rust/crates/runtime
git commit -m "feat(session): inject auditable memory evidence"
```

### Task 8: Update configuration, architecture enforcement, and documentation

**Files:**
- Modify: `native/claude-code-rust/crates/config/src/lib.rs`
- Modify: `native/claude-code-rust/crates/config/tests/settings_contract.rs`
- Modify: `native/claude-code-rust/tests/workspace_architecture_test.rs`
- Modify: `scripts/check-rust-architecture.ps1`
- Modify: `docs/multi-crate-architecture.md`
- Modify: `README.md`
- Create: `docs/agent-memory-implementation.md`

- [ ] **Step 1: Write failing config compatibility test**

Deserialize existing settings without the new fields and assert defaults for `database_path`, `recall_limit`, `min_relevance`, `evidence_token_budget`, and `projection_enabled`.

- [ ] **Step 2: Add backward-compatible configuration**

Use `#[serde(default)]` for every new field. Default database path to `~/.claude-code/memory-v2.sqlite3`, recall limit to 8, minimum relevance to 0.35, evidence budget to 4,000 tokens, and Markdown projection to enabled.

- [ ] **Step 3: Update architecture tests and script**

Require 13 core crates, allow `agent-session -> agent-memory` and `agent-tools -> agent-memory`, and continue forbidding `agent-runtime -> agent-memory` and `agent-context -> agent-memory`.

- [ ] **Step 4: Write implementation documentation**

Document schema, ports, write and recall paths, configuration, tool schemas, failure modes, migration, observability, and test commands in `docs/agent-memory-implementation.md`. Link the approved design and implementation plan.

- [ ] **Step 5: Run focused tests and commit**

Run: `cargo test -p agent-config --test settings_contract && cargo test --test workspace_architecture_test`

```text
git add README.md docs scripts native/claude-code-rust/crates/config native/claude-code-rust/tests
git commit -m "docs(memory): document and enforce memory architecture"
```

### Task 9: Full verification

**Files:**
- Verify all changed files.

- [ ] **Step 1: Format**

Run: `cargo fmt --all -- --check`

Expected: exit 0.

- [ ] **Step 2: Clippy**

Run: `cargo clippy --workspace --all-targets --all-features -- -D warnings`

Expected: exit 0 with no warnings.

- [ ] **Step 3: Rust tests**

Run: `cargo test --workspace --all-features`

Expected: all unit, contract, integration, and doc tests pass.

- [ ] **Step 4: Architecture check**

Run from repository root: `./scripts/check-rust-architecture.ps1`

Expected: reports 13 core crates and exit 0.

- [ ] **Step 5: Android regression**

Run from repository root: `./gradlew.bat :app:testDebugUnitTest :app:assembleDebug --no-daemon`

Expected: `BUILD SUCCESSFUL` and `app-debug.apk` exists.

- [ ] **Step 6: Review final diff and commit any verification-only changes**

Run: `git status -sb && git diff --check`

Expected: clean worktree after commits and no whitespace errors.
