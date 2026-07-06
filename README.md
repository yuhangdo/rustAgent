# RustAgent

RustAgent 是一个以 Android 为主要产品入口、以 Rust Agent Runtime 为核心的多端智能代理项目。它提供统一的模型网关、上下文管理、工具执行、权限审批、MCP、Subagent、会话持久化和扩展机制，并支持 CLI、Desktop、Marketplace/Web、Mobile Bridge 与 WASM 等入口。

当前 Rust 实现位于 `native/claude-code-rust`，采用 Ports & Adapters 多-crate workspace。核心原则是：入口只负责适配，Session 负责编排与持久化，Runtime 只运行 Agent Loop，Provider、工具、MCP 和 Subagent 都通过 port 注入。

## 主要能力

- Provider：Anthropic Native、OpenAI-compatible、OpenRouter、Gemini OpenAI-compatible。
- Agent Loop：流式文本与 reasoning、工具循环、Quick Path、step limit、取消和明确终止原因。
- Context：结构化 `PromptSection`、token budget、memory selection、Micro/Session/Full 三级压缩。
- Memory：本地 SQLite/FTS5、可选向量融合、时序更新、低置信拒绝、episode 深度检索和 Markdown 投影。
- Policy：Plan、Auto、Coordinator 模式，权限优先级和 Quick/Slow routing。
- Tools：文件读写与编辑、搜索、命令、Git、任务、笔记、计划和 artifact 存储。
- MCP：stdio 与 Streamable HTTP client/server，以及远端工具适配。
- Subagent：同步与后台运行、stop/restart、mailbox 通知和 sidechain transcript。
- Session：事件 transcript、审批挂起/恢复、显式 schema version 和可恢复迁移。
- Extensions：Skills、Plugins、Hooks 和扩展工具注册。
- Android：Compose UI、Room 持久化、嵌入式 Rust Mobile Bridge、arm64-v8a 与 x86_64 构建。

## 产品入口

| 入口 | 位置 | 说明 |
| --- | --- | --- |
| Android App | `app/` | Compose 客户端，默认产品入口 |
| CLI | `native/claude-code-rust/apps/cli` | 交互式与单次 Query |
| Desktop | `native/claude-code-rust/apps/desktop` | egui/eframe 桌面入口 |
| Marketplace | `native/claude-code-rust/apps/marketplace` | Web 与插件市场入口 |
| Mobile Bridge | `native/claude-code-rust/apps/mobile-bridge` | 本地 HTTP bridge |
| WASM | `native/claude-code-rust/apps/wasm` | 浏览器适配层 |
| Android FFI | `native/claude-code-rust/ffi/mobile-bridge-cdylib` | JNI `cdylib` 包装 |

## 整体架构

一次 Query 的主路径如下：

```text
Input Adapter
      ↓
agent-session
      ↓
agent-runtime
      ↓
Context / Policy / Tool / Model ports
      ↑
Gateway / Builtin Tools / MCP / Subagent adapters
```

13 个核心 crate 的职责：

| Crate | 职责 |
| --- | --- |
| `agent-protocol` | 强类型 ID、Message、Query/Run 事件、结果、错误和底层 port |
| `agent-config` | Provider、MCP、安全与运行配置 |
| `agent-gateway` | Provider client、wire DTO 和流式事件归一化 |
| `agent-context` | Prompt 装配、预算、memory selection 和三级 compact |
| `agent-policy` | 模式、权限与路由决策；不执行副作用 |
| `agent-tool-kernel` | Tool contract、Registry、Schema、WorkspaceGrant、Executor 和 Artifact port |
| `agent-memory` | episodic/semantic/procedural/core memory、SQLite/FTS5、混合召回和 Markdown 投影 |
| `agent-tools` | 内置工具与文件系统 artifact adapter |
| `agent-mcp` | MCP transport、server contract 和远端 Tool adapter |
| `agent-runtime` | 无持久化、无具体 Provider 的 Agent Loop |
| `agent-subagent` | 子代理定义、生命周期、后台任务和 mailbox |
| `agent-session` | Query application service、transcript、审批和迁移 |
| `agent-extensions` | Skills、Plugins、Hooks 和扩展工具 |

详细依赖边界、Query 生命周期与持久化设计见 [Agent workspace architecture](docs/multi-crate-architecture.md)。

## 目录结构

```text
rustAgent/
├─ app/                              # Android Compose App
├─ native/claude-code-rust/
│  ├─ apps/                          # CLI/Desktop/Web/Mobile/WASM adapters
│  ├─ crates/                        # 13 个核心领域 crate
│  ├─ ffi/mobile-bridge-cdylib/      # Android JNI wrapper
│  └─ src/                           # 迁移期兼容库
├─ docs/                             # 架构与设计文档
├─ scripts/                          # 构建与架构检查
├─ gradlew / gradlew.bat
└─ settings.gradle.kts
```

`native/claude-code-rust/src` 当前保留为旧入口行为的兼容层；新领域能力必须进入对应 `agent-*` crate，不能继续堆入兼容层。

## 环境要求

- Rust stable toolchain。
- JDK 17。
- Android SDK；构建嵌入式 Rust 时需要项目脚本可识别的 Android NDK。
- Windows 使用 PowerShell/`gradlew.bat`；macOS/Linux 使用 shell/`gradlew`。
- 至少一个支持的模型 API key。

## 快速开始

### 构建并测试 Android

Windows：

```powershell
./gradlew.bat :app:testDebugUnitTest :app:assembleDebug --no-daemon
```

macOS/Linux：

```bash
./gradlew :app:testDebugUnitTest :app:assembleDebug --no-daemon
```

构建过程会生成 arm64-v8a 与 x86_64 的嵌入式 Rust 动态库。Debug APK 位于：

```text
app/build/outputs/apk/debug/app-debug.apk
```

也可以直接用 Android Studio 打开仓库根目录运行 `app`。

### 构建 Rust workspace

```powershell
cd native/claude-code-rust
cargo build --workspace
```

### 配置 Provider

Provider URL 使用 `API_BASE_URL`。API key 会根据 URL 自动选择对应环境变量：

| Provider | Base URL 示例 | API key 环境变量 |
| --- | --- | --- |
| Anthropic | `https://api.anthropic.com` | `ANTHROPIC_API_KEY` |
| OpenRouter | `https://openrouter.ai/api/v1` | `OPENROUTER_API_KEY` |
| Gemini | `https://generativelanguage.googleapis.com/v1beta/openai` | `GEMINI_API_KEY` |
| OpenAI-compatible | Provider 的 `/v1` 地址 | `OPENAI_API_KEY`，或对应 Provider key |

PowerShell 示例：

```powershell
$env:API_BASE_URL = "https://openrouter.ai/api/v1"
$env:OPENROUTER_API_KEY = "your-api-key"
cd native/claude-code-rust
cargo run -p agent-cli -- --model "anthropic/claude-sonnet-4" query --prompt "分析当前项目架构"
```

输出 reasoning：

```powershell
cargo run -p agent-cli -- query --prompt "检查这个项目" --think --reasoning-effort high
```

也可以通过 CLI 写入 `~/.claude-code/settings.json`：

```powershell
cargo run -p agent-cli -- config set base_url "https://openrouter.ai/api/v1"
cargo run -p agent-cli -- config set model "anthropic/claude-sonnet-4"
```

API key 建议放在环境变量中，不要提交到仓库。

## Query 与工具语义

1. Input Adapter 创建 `QueryCommand`。
2. Session 在任何模型 I/O 前持久化用户消息。
3. Runtime 每轮调用 Context 生成 `PreparedContext`，再通过 `ModelGateway` 获取统一 `ModelEvent`。
4. ToolCall 先经过 Schema、WorkspaceGrant 和 `ToolAuthorizer`。
5. `Ask` 会先持久化审批事件，再返回 `Suspended`。
6. Tool 拒绝、超时、取消和执行错误会形成普通 `ToolResult`，不会直接杀死 Run。
7. 超大工具输出写入 artifact，模型只接收有界摘要和 artifact 引用。
8. 最终回答、Quick Path、取消、step limit、context blocked 与基础设施错误均有独立 outcome。

## 数据与迁移

- Rust Session 当前 schema 为 v2；manifest 和 transcript envelope 都包含 `schema_version`。
- v1→v2 迁移使用 migration lock、临时文件、`.v1.bak` 备份和原子替换。
- 未知或损坏事件会在替换旧数据前中止迁移。
- Android Room 当前 schema 为 v4，提供显式 `1→2`、`2→3`、`3→4` migration。
- Android 数据库不使用 destructive migration fallback。

## 开发与验证

在 `native/claude-code-rust` 下运行：

```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
```

在仓库根目录运行架构约束：

```powershell
./scripts/check-rust-architecture.ps1
```

该检查读取 `cargo metadata`，并阻止：

- Runtime 反向依赖 Session/Subagent。
- Tool Kernel 依赖 Subagent。
- Context 依赖 Gateway implementation。
- 核心 crate 使用 `anyhow`。
- `reqwest` 泄漏到 Gateway/MCP 之外。
- UI/FFI 依赖进入核心 crate。
- 核心 Rust 源文件超过 800 行。

完整验收：

```powershell
cd native/claude-code-rust
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
cd ../..
./gradlew.bat :app:testDebugUnitTest :app:assembleDebug --no-daemon
```

## 相关文档

- [多-crate 架构](docs/multi-crate-architecture.md)
- [混合记忆系统设计](docs/superpowers/specs/2026-07-06-hybrid-agent-memory-design.md)
- [混合记忆系统实现](docs/agent-memory-implementation.md)
- [统一 Tool Runtime](docs/unified-tool-runtime.md)
- [Rust/Android 集成](native/claude-code-rust/RUST_AGENT_INTEGRATION.md)
- [Rust Runtime README](native/claude-code-rust/README.md)

## 当前状态

多-crate 核心、独立入口 crate、Session/Subagent、Rust/Room 数据迁移、artifact 和架构检查均已落地。为保持现有 Android、CLI、GUI、Web 与 WASM 行为，根 Rust package 仍保留迁移期兼容模块；后续切换必须保持 `apps → session → runtime → ports` 的依赖方向，并逐步删除兼容实现。
