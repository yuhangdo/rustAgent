# CC-Aligned Unified Tool System Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Route every real provider through one secure, extensible Rust tool runtime with approvals, workspace containment, structured results, MCP discovery, concurrency/progress, and Android presentation.

**Architecture:** Extend the existing tool trait through conservative default descriptors, then route both slow and quick paths through a single execution kernel. Persist permission and result state in QueryEngine sessions, expose approval/artifact APIs through the mobile bridge, and migrate Android away from its direct OpenAI runtime.

**Tech Stack:** Rust 2021, Tokio, Serde/serde_json, Axum, Reqwest, Kotlin, Coroutines/Flow, Jetpack Compose, JUnit, Cargo tests.

---

### Task 1: Tool descriptors, JSON validation, and workspace containment

**Files:**
- Create: `native/claude-code-rust/src/tools/contracts.rs`
- Create: `native/claude-code-rust/src/tools/schema.rs`
- Create: `native/claude-code-rust/src/tools/workspace.rs`
- Modify: `native/claude-code-rust/src/tools/mod.rs`
- Test: `native/claude-code-rust/tests/tool_kernel_test.rs`

- [ ] **Step 1: Write failing descriptor and containment tests**

```rust
#[test]
fn unknown_access_defaults_to_destructive() {
    assert_eq!(ToolSpec::compat("legacy", json!({})).access, ToolAccess::Destructive);
}

#[test]
fn workspace_rejects_parent_and_symlink_escape() {
    let grant = WorkspaceGrant::new(workspace.path());
    assert!(grant.resolve_write("../outside.txt").is_err());
    assert!(grant.resolve_write("escape/secret.txt").is_err());
}
```

- [ ] **Step 2: Run `cargo test --test tool_kernel_test` and verify missing types fail compilation**

- [ ] **Step 3: Add `ToolSpec`, source/access/concurrency/interrupt/render enums, path field declarations, the supported JSON-Schema subset validator, and nearest-existing-ancestor canonicalization**

```rust
pub struct ToolSpec {
    pub name: String,
    pub aliases: Vec<String>,
    pub description: String,
    pub input_schema: Value,
    pub output_schema: Option<Value>,
    pub source: ToolSource,
    pub access: ToolAccess,
    pub concurrency: ToolConcurrency,
    pub interrupt: InterruptBehavior,
    pub path_fields: Vec<ToolPathField>,
    pub max_result_chars: usize,
    pub render_kind: ToolRenderKind,
    pub deferred: bool,
    pub always_load: bool,
}
```

- [ ] **Step 4: Run the focused test, then `cargo test --test tools_test --test fast_path_test`**

- [ ] **Step 5: Commit `feat(tools): add descriptors validation and workspace containment`**

### Task 2: Unified registry, permission rules, and pending approvals

**Files:**
- Create: `native/claude-code-rust/src/tools/permission.rs`
- Create: `native/claude-code-rust/src/tools/registry.rs`
- Modify: `native/claude-code-rust/src/tools/mod.rs`
- Modify: `native/claude-code-rust/src/config/mod.rs`
- Test: `native/claude-code-rust/tests/tool_permission_test.rs`

- [ ] **Step 1: Write failing tests for aliases, collisions, rule precedence, and default Ask**

```rust
#[test]
fn write_defaults_to_ask_and_hard_deny_wins() {
    let policy = PermissionPolicy::default();
    assert_eq!(policy.decide(&request(ToolAccess::Write)), PermissionDecision::Ask);
    assert_eq!(policy.with_hard_deny("file_write").decide(&request(ToolAccess::Write)), PermissionDecision::Deny);
}
```

- [ ] **Step 2: Run `cargo test --test tool_permission_test` and verify the missing policy failure**

- [ ] **Step 3: Implement canonical/alias registration, collision rejection, persisted and session rules, permission requests, and serializable pending approvals**

```rust
pub enum PermissionDecision { Allow, Ask, Deny }
pub enum PermissionRuleScope { Once, Session, Persisted }
pub struct PendingToolApproval { pub id: String, pub tool_call_id: String, pub request: ToolPermissionRequest }
```

- [ ] **Step 4: Run focused tests and configuration serialization tests**

- [ ] **Step 5: Commit `feat(tools): add unified registry and permission policy`**

### Task 3: Structured results, artifacts, progress, and shared executor

**Files:**
- Create: `native/claude-code-rust/src/tools/result.rs`
- Create: `native/claude-code-rust/src/tools/runtime.rs`
- Modify: `native/claude-code-rust/src/query_engine/mod.rs`
- Modify: `native/claude-code-rust/src/query_engine/transcript.rs`
- Test: `native/claude-code-rust/tests/tool_runtime_test.rs`

- [ ] **Step 1: Write failing tests proving newlines survive, oversized output becomes an artifact, and conflicting writes serialize**

```rust
#[tokio::test]
async fn oversized_result_preserves_preview_and_artifact() {
    let result = store.budget("a\nb\n".repeat(10_000), 128).await.unwrap();
    assert!(result.preview.contains('\n'));
    assert!(result.artifact.is_some());
}
```

- [ ] **Step 2: Run `cargo test --test tool_runtime_test` and verify missing result store failure**

- [ ] **Step 3: Implement `ToolResult`, `ToolContentBlock`, session artifact storage with SHA-256 metadata, throttled progress, cancellation, timeouts, and per-path locking**

```rust
pub enum ToolExecutionOutcome {
    Completed(ToolResult),
    AwaitingApproval(PendingToolApproval),
}
```

- [ ] **Step 4: Run focused tests and transcript replay tests**

- [ ] **Step 5: Commit `feat(tools): add shared execution and result runtime`**

### Task 4: Route slow path and quick path through the kernel

**Files:**
- Modify: `native/claude-code-rust/src/agent_runtime.rs`
- Modify: `native/claude-code-rust/src/fast_path/mod.rs`
- Modify: `native/claude-code-rust/src/query_engine/mod.rs`
- Test: `native/claude-code-rust/tests/fast_path_test.rs`
- Test: `native/claude-code-rust/tests/query_engine_tool_test.rs`

- [ ] **Step 1: Add failing tests showing slow-path traversal is denied, write becomes pending, denial is returned to the model, and safe reads may batch**

- [ ] **Step 2: Run both focused tests and verify direct `ToolRegistry::execute` bypasses the new expectations**

- [ ] **Step 3: Replace direct execution and duplicate quick-path validators with `ToolRuntime::execute`; expose only filtered registry snapshots to providers**

```rust
match tool_runtime.execute(invocation).await? {
    ToolExecutionOutcome::Completed(result) => append_tool_result(result),
    ToolExecutionOutcome::AwaitingApproval(approval) => return Ok(AgentExecutionOutcome::AwaitingApproval(approval)),
}
```

- [ ] **Step 4: Run agent, quick-path, Plan Mode, Auto Mode, and sub-agent tests**

- [ ] **Step 5: Commit `refactor(agent): route tool calls through unified kernel`**

### Task 5: Persist approvals and expose mobile bridge APIs

**Files:**
- Modify: `native/claude-code-rust/src/agent_runtime.rs`
- Modify: `native/claude-code-rust/src/query_engine/session.rs`
- Modify: `native/claude-code-rust/src/query_engine/transcript.rs`
- Modify: `native/claude-code-rust/src/mobile_bridge/mod.rs`
- Test: `native/claude-code-rust/tests/query_engine_approval_test.rs`

- [ ] **Step 1: Write failing restart, allow, deny, and cancel tests around a pending tool call**

- [ ] **Step 2: Run the focused test and verify pending runs currently cannot resume**

- [ ] **Step 3: Add `AwaitingApproval` outcomes/status/events and bridge routes**

```text
GET  /api/runs/:run_id/approvals
POST /api/runs/:run_id/approvals/:approval_id
GET  /api/runs/:run_id/artifacts/:artifact_id
```

Decision payload is `{ "decision": "allow|deny", "scope": "once|session|persisted" }`. Persist the decision before resuming the exact saved tool call.

- [ ] **Step 4: Run focused tests and `cargo test --features mobile-bridge mobile_bridge`**

- [ ] **Step 5: Commit `feat(bridge): add resumable tool approvals and artifacts`**

### Task 6: MCP client adapters and dynamic tool discovery

**Files:**
- Create: `native/claude-code-rust/src/mcp/client.rs`
- Create: `native/claude-code-rust/src/mcp/tool_adapter.rs`
- Modify: `native/claude-code-rust/src/mcp/mod.rs`
- Modify: `native/claude-code-rust/src/config/mcp_config.rs`
- Modify: `native/claude-code-rust/src/tools/registry.rs`
- Test: `native/claude-code-rust/tests/mcp_tool_runtime_test.rs`

- [ ] **Step 1: Write failing in-process protocol tests for initialize, tools/list, tools/call, reconnect, invalid schema, and result budgeting**

- [ ] **Step 2: Run the focused test and verify MCP tools are absent from the agent registry**

- [ ] **Step 3: Implement Streamable HTTP and stdio client transports, namespaced adapters, connection-state refresh, conservative remote access classification, and `tool_search` deferred discovery**

```rust
let canonical = format!("mcp__{}__{}", sanitize(server), sanitize(tool.name));
registry.register(Arc::new(McpToolAdapter::new(canonical, server, tool, client)))?;
```

- [ ] **Step 4: Run MCP, registry, agent-loop, and prompt-cache tests**

- [ ] **Step 5: Commit `feat(mcp): expose remote tools through unified runtime`**

### Task 7: Android approvals, progress, artifacts, and specialized rendering

**Files:**
- Modify: `app/src/main/java/com/yuhangdo/rustagent/model/AppModels.kt`
- Modify: `app/src/main/java/com/yuhangdo/rustagent/data/runtime/AgentRuntime.kt`
- Modify: `app/src/main/java/com/yuhangdo/rustagent/data/runtime/AgentRuntimes.kt`
- Modify: `app/src/main/java/com/yuhangdo/rustagent/feature/chat/ChatContract.kt`
- Modify: `app/src/main/java/com/yuhangdo/rustagent/feature/chat/ChatReducer.kt`
- Modify: `app/src/main/java/com/yuhangdo/rustagent/feature/chat/ChatViewModel.kt`
- Modify: `app/src/main/java/com/yuhangdo/rustagent/feature/chat/ChatScreen.kt`
- Create: `app/src/main/java/com/yuhangdo/rustagent/feature/chat/components/ToolApprovalSheet.kt`
- Create: `app/src/main/java/com/yuhangdo/rustagent/feature/chat/components/ToolResultCard.kt`
- Test: `app/src/test/java/com/yuhangdo/rustagent/feature/chat/ChatReducerTest.kt`
- Test: `app/src/test/java/com/yuhangdo/rustagent/feature/chat/ChatViewModelTest.kt`

- [ ] **Step 1: Write failing reducer/ViewModel tests for approval display, allow/deny submission, restored pending approval, progress, and artifact opening**

- [ ] **Step 2: Run `./gradlew.bat :app:testDebugUnitTest` and verify new intents/state fail compilation**

- [ ] **Step 3: Add models, polling/decision APIs, approval sheet, and rendering kinds for command, file, diff, search, agent, JSON, and text**

```kotlin
data class PendingToolApprovalPresentation(
    val id: String,
    val toolName: String,
    val activity: String,
    val risk: String,
    val inputPreview: String,
)
```

- [ ] **Step 4: Run Android unit tests and debug compilation**

- [ ] **Step 5: Commit `feat(android): add tool approvals and structured results`**

### Task 8: Unify providers and remove the direct Android path

**Files:**
- Modify: `app/src/main/java/com/yuhangdo/rustagent/model/AppModels.kt`
- Modify: `app/src/main/java/com/yuhangdo/rustagent/data/runtime/AgentRuntimes.kt`
- Modify: `app/src/main/java/com/yuhangdo/rustagent/data/provider/ChatProviders.kt`
- Modify: `app/src/main/java/com/yuhangdo/rustagent/data/repository/AppRepositories.kt`
- Modify: `native/claude-code-rust/src/mobile_bridge/mod.rs`
- Test: `app/src/test/java/com/yuhangdo/rustagent/data/repository/RunRepositoryTest.kt`

- [ ] **Step 1: Write a failing resolver test asserting every non-fake provider resolves to `EmbeddedRustAgentRuntime` and stored OpenAI settings retain endpoint/key/model/prompt**

- [ ] **Step 2: Run the focused Android tests and verify OpenAI still selects the direct runtime**

- [ ] **Step 3: Migrate provider settings, route real providers through the bridge, and delete `OpenAiCompatibleAgentRuntime` plus unused direct chat code**

- [ ] **Step 4: Run repository, runtime, settings, and chat tests**

- [ ] **Step 5: Commit `refactor(android): unify providers on embedded agent runtime`**

### Task 9: Migrate built-ins and close compatibility gaps

**Files:**
- Modify: every file under `native/claude-code-rust/src/tools/`
- Modify: `native/claude-code-rust/src/plan_mode/mod.rs`
- Modify: `native/claude-code-rust/src/sub_agents/mod.rs`
- Modify: `native/claude-code-rust/src/orchestration/mod.rs`
- Test: `native/claude-code-rust/tests/tools_test.rs`

- [ ] **Step 1: Add failing descriptor coverage requiring every registered tool to declare access, path fields, concurrency, interrupt behavior, result budget, and render kind**

- [ ] **Step 2: Run the focused test and list every legacy descriptor failure**

- [ ] **Step 3: Migrate each tool, implement `search.file_pattern`, use atomic file writes where applicable, classify Git operations per invocation, and remove the destructive compatibility fallback**

- [ ] **Step 4: Run all Rust tests and `cargo clippy --all-targets --all-features -- -D warnings`**

- [ ] **Step 5: Commit `refactor(tools): complete unified descriptor migration`**

### Task 10: Full verification and documentation

**Files:**
- Modify: `README.md`
- Modify: `native/claude-code-rust/RUST_AGENT_INTEGRATION.md`
- Modify: `native/claude-code-rust/README.md`

- [ ] **Step 1: Run `cargo fmt --all -- --check`**
- [ ] **Step 2: Run `cargo test --all-targets --all-features`**
- [ ] **Step 3: Run `./gradlew.bat :app:testDebugUnitTest :app:assembleDebug`**
- [ ] **Step 4: Verify no direct real-provider runtime remains with `rg "OpenAiCompatibleAgentRuntime|okHttpClient.newCall\(httpRequest\)" app/src/main/java`**
- [ ] **Step 5: Verify no direct tool execution bypass remains with `rg "tool_registry\.execute" native/claude-code-rust/src` and allow only the unified runtime plus MCP server implementation**
- [ ] **Step 6: Document provider routing, permission modes, workspace grants, MCP transport support, approval API, artifacts, and tool descriptor extension points**
- [ ] **Step 7: Commit `docs: document unified tool runtime`**
