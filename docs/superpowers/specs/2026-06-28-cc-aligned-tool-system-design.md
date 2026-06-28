# CC-Aligned Unified Tool System Design

## Goal

Replace the current lightweight, split tool implementation with one tool runtime shared by every real provider and aligned with the practical behavior described for Claude Code. The result must preserve existing local tools, Plan Mode, Auto Mode, sub-agents, the QueryEngine transcript, and Android presentation while adding a secure permission boundary, MCP discovery, structured results, progress, concurrency, and result budgeting.

## Decisions

- Every real provider uses the embedded Rust QueryEngine. The Android direct OpenAI-compatible runtime is removed as an execution path.
- Default permission mode is `default`: read-only operations run automatically; write, destructive, command, network, and external-side-effect operations return an approval request.
- Approval supports one-time allow, session allow, persisted allow, one-time deny, and persisted deny.
- Auto Mode remains opt-in and may decide only within the same policy kernel. It cannot bypass hard denies, workspace containment, or destructive-operation rules.
- MCP tools are first-class tools in the same registry. Rust supports Streamable HTTP and stdio transports. Android exposes remote HTTP configuration; stdio entries that cannot run on the platform are reported as unavailable.
- Migration uses compatibility adapters so existing tools remain usable while their implementations are hardened.

## Non-goals

- Reproducing Anthropic-private server behavior or proprietary client attestation.
- Implementing every Claude Code built-in tool in this change.
- Allowing arbitrary filesystem or shell access outside an explicitly configured workspace grant.
- Treating MCP server-provided metadata as trusted policy.

## Architecture

### Tool contract

The new `Tool` contract exposes a stable `ToolSpec` and an execution method. `ToolSpec` contains:

- canonical name, aliases, static model description, and activity description;
- JSON input schema and optional JSON output schema;
- source (`builtin`, `mcp`, `plugin`, or `internal`);
- availability and deferred-loading flags;
- access classification (`read_only`, `write`, `destructive`, `network`, `external_side_effect`, or `internal`);
- concurrency classification and interruption behavior;
- path extraction rules for permission matching;
- result character budget and rendering kind.

Existing tools receive an adapter with conservative defaults. A tool without an explicit access classification is treated as `destructive`, not `write`.

### Unified registry and discovery

`UnifiedToolRegistry` owns descriptors and executors from built-ins, Plan Mode, sub-agents, coordinator tools, MCP servers, and later plugins. Registration rejects canonical-name and alias collisions. Every model turn requests a snapshot filtered by availability, permission rules, Plan/Coordinator mode, and deferred-loading state.

Deferred tools are found through a `tool_search` internal tool. Essential tools and mode-transition tools are always loaded. MCP names are normalized as `mcp__<server>__<tool>` while retaining their original server and tool names for transport calls and policy matching.

### Validation and workspace sandbox

The execution pipeline is fixed and cannot be skipped by individual callers:

1. Resolve the canonical tool and alias.
2. Validate input against JSON Schema.
3. Extract and normalize declared filesystem paths.
4. Canonicalize the nearest existing ancestor and reject traversal, symlink escape, alternate separators, and absolute paths outside granted roots.
5. Build a permission request from tool source, access class, normalized input, paths, command, and side-effect destination.
6. Apply hard policy, persisted rules, session rules, Plan Mode, and Auto Mode.
7. Ask the user when the decision is `Ask`.
8. Execute with cancellation, progress, timeout, and concurrency controls.
9. Validate and budget the output.
10. Emit a structured tool result and transcript events.

Workspace-relative paths continue to be accepted. Read access may be granted for additional roots; write grants are separate. `execute_command` always receives an approved working directory and cannot rely on string normalization alone. The quick path uses the same validator and policy kernel rather than its own security implementation.

### Permission state machine

A pending approval suspends the run without losing the model turn or tool call. The bridge exposes approval-list and approval-decision endpoints. Android renders an approval sheet with tool, activity description, normalized paths or destination, command preview, risk class, and rule options.

Approval decisions are persisted as transcript events before execution. On process restart, an unresolved approval returns to `awaiting_approval`; it is never auto-approved. Denial becomes a normal tool result so the model can choose another action.

Rule precedence is:

1. hard deny and sandbox boundary;
2. Plan Mode restrictions;
3. persisted deny;
4. session deny;
5. exact one-time decision;
6. persisted allow;
7. session allow;
8. Auto Mode decision when active;
9. read-only default allow;
10. default ask.

### Execution, concurrency, and progress

The slow and quick paths share `ToolExecutor`. Calls are grouped only when every member is concurrency-safe and has no dependency or conflicting write path. Writes to the same canonical path are serialized. Destructive and external-side-effect calls are sequential.

Tools receive an execution context containing workspace grants, cancellation, event sink, result store, run/session IDs, and provider-independent metadata. Progress events are throttled and persisted as summaries; final results remain authoritative. Interrupt behavior is either cancel or block, declared by the tool.

### Result storage and rendering

`ToolResult` is structured: status, content blocks, typed data, error code, metadata, and optional artifact references. Text keeps original newlines. Each tool declares a result budget. Oversized results are stored under the QueryEngine session artifact directory; the model receives a bounded preview, size/hash metadata, and a tool-readable artifact path.

The Android bridge transports rendering kind and structured blocks. Initial specialized renderers cover command output, file read, file edit diff, search matches, sub-agent status, and generic JSON/text fallback. Progress and final result are separate events.

### MCP integration

The existing MCP server scaffold remains available but is no longer confused with the agent's MCP client role. A new MCP client manager owns configured connections, performs initialize/list-tools, converts remote schemas into `ToolSpec`, and registers remote executors in `UnifiedToolRegistry`.

Connection changes rebuild the registry snapshot without restarting a conversation. Remote tools pass through local validation, permission, result-budget, cancellation, and transcript handling. Server claims about read-only behavior are advisory; local policy may classify a tool more strictly. Secrets in MCP configuration remain outside prompts and transcript payloads.

### Provider unification

Android routes OpenAI-compatible, OpenRouter, Gemini-compatible, and Anthropic-native settings through `EmbeddedRustAgentRuntime`. Provider differences remain inside `ApiClient`; QueryEngine, tools, permissions, transcripts, and UI events are shared. Fake Provider remains a test-only UI fixture.

Existing stored `OPENAI_COMPATIBLE` settings migrate to the embedded runtime provider selection without deleting endpoint, key, model, or system prompt values.

### Error handling

- Invalid model arguments return `invalid_tool_input` with schema diagnostics.
- Unknown or unavailable tools return a structured result and refresh hint.
- Permission denial and approval timeout are tool results, not run failures.
- Sandbox violations are hard denials and cannot be overridden.
- Tool process failure, timeout, cancellation, output-schema failure, and MCP disconnect use distinct error codes.
- Infrastructure failure before a valid tool result is persisted fails the run with a resumable transcript boundary.

## Delivery slices

1. ToolSpec, schema validation, workspace sandbox, unified execution pipeline, and adapters for all current local tools.
2. Permission rules, pending-approval persistence, bridge endpoints, and Android approval UI.
3. Structured result store, progress, concurrency rules, artifact reads, and specialized Android rendering.
4. MCP client transports, dynamic registration, deferred tools, aliases, and tool search.
5. Provider-path unification and removal of the direct Android OpenAI execution path.
6. Migrate every built-in tool to explicit descriptors, remove compatibility paths, and run cross-provider regression coverage.

Each slice must leave the repository buildable and the previous slice's tests green. Compatibility adapters are removed only in slice 6.

## Testing

- Unit tests for schema validation, alias collisions, access defaults, rule precedence, command matching, path traversal, symlink escape, output validation, and result budgeting.
- State-machine tests for approve, deny, restart while pending, cancellation, and approval timeout.
- Integration tests covering model tool call to tool result to next model turn for OpenAI-compatible and Anthropic-native serialization.
- MCP contract tests for discovery, calls, disconnect/reconnect, invalid schemas, oversized results, and malicious metadata.
- Concurrency tests proving safe parallel reads, serialized conflicting writes, and cancellation propagation.
- Android repository/ViewModel/reducer tests for pending approvals, decision submission, progress, artifacts, and provider migration.
- End-to-end tests asserting every real provider uses Embedded Rust Agent and cannot bypass permission or workspace policy.

## Acceptance criteria

- No real provider uses the direct Android chat-completions execution path.
- Every tool call passes the same validation, sandbox, permission, execution, and result pipeline.
- A default-mode write cannot execute without an explicit matching allow decision.
- No filesystem tool can escape configured roots through absolute paths, traversal, or symlinks.
- Oversized output remains recoverable through an artifact while the model receives a bounded preview.
- Local and MCP tools appear in one filtered registry snapshot and use the same policy.
- Slow-path safe calls can run concurrently; unsafe or conflicting calls cannot.
- Android can display and resolve pending approvals after process restart.
- Existing Plan Mode, Auto Mode, sub-agent, coordinator, transcript, compaction, and quick-path tests remain green.
