# OpenRouter / Gemini 本地运行 Provider 最终实现设计

## 目标

让本地 Rust Agent 可以直接通过 OpenAI-compatible 协议调用 Gemini 或 OpenRouter，同时避免把 API key 写入仓库。Gemini 适合当前已有 key 的最快本地启动；OpenRouter 适合后续通过单一入口切换多模型。

## Provider 配置

- Gemini profile 使用 Google 官方 OpenAI-compatible endpoint：`https://generativelanguage.googleapis.com/v1beta/openai`。
- OpenRouter profile 使用 OpenRouter 官方 endpoint：`https://openrouter.ai/api/v1`。
- `config gemini` 和 `config openrouter` 只写入 `base_url`、`model` 以及非敏感 attribution 配置，不写入 API key。
- API key 优先从环境变量读取：Gemini 使用 `GEMINI_API_KEY`，OpenRouter 使用 `OPENROUTER_API_KEY`。
- 命令行网络需要代理时，可写入非敏感的 `proxy_url` / `api.proxy_url`，或临时使用 `CLAUDE_CODE_PROXY_URL`、`HTTPS_PROXY`、`HTTP_PROXY` 环境变量。
- 通用 `api_key` 仍保留作为兼容旧配置的兜底，但 `config show` 会把它显示为 `[redacted]`。

## 请求路径

- `ApiClient` 统一处理 OpenAI-compatible provider，避免 `query` 命令和 REPL 分别手写 HTTP 请求导致行为分叉。
- OpenRouter 请求自动附带可选 attribution headers：`HTTP-Referer` 和 `X-Title`。
- `HTTP-Referer` / `X-Title` 可由环境变量覆盖本地配置，便于 CI 或临时运行。
- Gemini 的 `/v1beta/openai` base URL 会正确拼接为 `/chat/completions`，不会错误追加 `/v1/chat/completions`。

## 本地使用

PowerShell 临时运行 Gemini：

```powershell
.\target\debug\claude-code.exe config gemini --model gemini-2.5-flash
.\target\debug\claude-code.exe config set proxy_url "http://127.0.0.1:9674"
$env:GEMINI_API_KEY = "your-gemini-key"
.\target\debug\claude-code.exe query --prompt "只回答 OK"
```

PowerShell 临时运行 OpenRouter：

```powershell
.\target\debug\claude-code.exe config openrouter --model openrouter/auto --title "rustAgent local"
$env:OPENROUTER_API_KEY = "your-openrouter-key"
.\target\debug\claude-code.exe query --prompt "只回答 OK"
```

## 安全边界

- 根 `.gitignore` 明确忽略 `.env` 和 `.env.*`，并允许提交 `.env.example`。
- 单测验证 profile 配置不会保留 API key。
- 单测验证代理配置不会改写或暴露 API key。
- 单测验证 OpenRouter attribution headers 只在 OpenRouter base URL 下发送。
- 单测验证 Gemini / OpenRouter 的 provider 识别与 endpoint 拼接。
