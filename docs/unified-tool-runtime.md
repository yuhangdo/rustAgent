# 统一上下文、终止条件与工具运行时

本项目的所有真实 Provider（OpenAI-compatible、OpenRouter、Gemini-compatible、Anthropic native 与 Embedded 配置）现在都进入同一个 Rust `QueryEngine -> AgentRuntime -> ToolExecutor` 路径。`Fake` 只保留为 UI 测试夹具。

## 一次模型上下文

每次模型调用由以下部分按顺序组装：

1. 基础 system prompt 与 Agent 身份/安全模式说明；
2. Plan Mode、Auto Mode、Coordinator 等运行模式追加段；
3. 项目记忆、自动记忆以及调用方提供的 system/user context sections；
4. QueryEngine 从 JSONL transcript 重放出的对话消息、reasoning、tool call 与 tool result；
5. 当前可见工具的名称、静态描述和 JSON Schema；
6. prompt-cache 断点与 token budget 元数据。

工具输出、审批决定、压缩结果和模式切换先写 transcript，再进入后续模型上下文。超预算时依次尝试 micro compact、session-memory compact 与 full compact；仍超过阻断阈值则终止本次运行并保留可恢复边界。

这与 Claude Code 的概念结构一致：system instructions、项目上下文、会话历史、工具定义和工具结果共同构成下一轮请求。区别是本项目使用公开、Provider-independent 的 `ChatMessage`/`PromptSection` 结构和本地 JSONL transcript；Claude Code 的完整内部 system prompt、服务端策略与缓存实现不是公开兼容面，因此不会逐字节相同。

## 源码级终止条件

`AgentRuntime` 明确区分完成、暂停、取消和失败：

- 模型返回非空最终文本且没有 tool call：`Completed(FinalAnswer)`；
- quick path 完成只读计划并生成答案：`Completed(QuickPathAnswer)`；
- `exit_plan_mode` 提交可编辑计划：`Completed(PlanAwaitingApproval)`；
- 工具策略返回 `Ask`：`AwaitingApproval`，保存完整 run/tool-call/input 后暂停；
- 用户取消或 cancellation token 生效：`Cancelled`；
- 达到最大 agent 迭代数：以 `step limit` 失败，不伪造最终答案；
- token budget 压缩后仍超过阻断线、Provider/协议错误或不可恢复基础设施错误：`RunFailed`；
- 工具拒绝、工具超时和工具自身失败是结构化 tool result，模型可以改用其他方案，不直接杀死 agent loop。

审批决定必须先写 transcript。进程在审批期间重启时，session 恢复为 `AwaitingApproval`；已决定但尚未完成工具执行时恢复为 `Interrupted`，不会静默自动批准。

## 工具体系

每个工具暴露 `ToolSpec`：canonical name、aliases、活动描述、输入/输出 Schema、source、access、concurrency、interrupt、path fields、result budget、render kind、availability 与 deferred-loading 标记。

统一执行管线固定为：

1. canonical/alias 解析与碰撞检查；
2. JSON Schema 输入校验；
3. 声明式路径提取；
4. 最近存在祖先 canonicalize，拒绝 `..`、绝对路径和 symlink 越界；
5. 生成包含工具、风险、路径、命令和目标的 permission request；
6. 应用 hard deny、Plan Mode、persisted/session/once rules、Auto Mode 与默认策略；
7. 必要时持久化并展示审批；
8. 按 concurrency/timeout/cancellation 执行；
9. 校验输出并应用字符预算；
10. 超长结果写入带 SHA-256 的 artifact，向模型发送有界预览。

默认策略与 Claude Code 的日常行为对齐：read-only 自动执行；write、destructive、command、network 和 external side effect 默认询问。一次、会话、持久允许以及一次、持久拒绝都使用同一优先级内核，Auto Mode 不能绕过 hard deny 或 workspace boundary。

slow path 与 quick path 不再各自维护安全白名单；两者都调用 `ToolExecutor`。文件工具声明路径读写规则，Git/任务/笔记等多操作工具会按本次输入细化风险等级。文件写入使用同目录临时文件替换，搜索工具实际应用 `file_pattern`。

## MCP

MCP 客户端支持 stdio 和 Streamable HTTP，执行 `initialize`、`notifications/initialized`、分页 `tools/list` 与 `tools/call`。远端工具规范化为 `mcp__<server>__<tool>`，通过 `tool_search` 延迟加载，并与内置工具共享 Schema、权限、超时、artifact 和 transcript 管线。

Android 的所有真实 Provider 配置都可持久化 MCP JSON，并随每次 run 传给 Rust。配置支持 stdio 的 `command/args/env/cwd`，以及 Streamable HTTP 的 `url/headers`；HTTP headers 不进入 prompt 或 transcript。

远端的 `readOnlyHint` 只影响并发提示；网络边界仍按 `network` 在本地默认询问。Android 支持 Streamable HTTP；stdio 配置会明确报告平台不可用。HTTP headers/API secrets 不进入 prompt 或 transcript。

## Android bridge

- `POST /api/runs`
- `GET /api/runs/{runId}`
- `POST /api/runs/{runId}/cancel`
- `GET /api/runs/{runId}/approvals`
- `POST /api/runs/{runId}/approvals/{approvalId}`
- `GET /api/runs/{runId}/artifacts/{artifactId}`

审批 payload 为 `{ "decision": "allow|deny", "scope": "once|session|persisted" }`。Android 对 command、file、diff、search、agent、JSON 和 text 使用不同结果标签；结果被截断时显示 artifact 大小与 ID，点击即可通过受控 artifact API 查看完整内容。
