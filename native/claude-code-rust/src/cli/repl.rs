//! REPL Module - Interactive Read-Eval-Print Loop
//!
//! Beautiful REPL interface matching the original Claude Code aesthetic.

use crate::api::{ApiClient, ChatMessage};
use crate::cli::ui;
use crate::state::AppState;
use crate::ultraplan::{process_ultraplan_input, UltraplanCommandHandler, UltraplanInputAction};
use colored::Colorize;
use std::io::{self, BufRead, Write};

pub struct Repl {
    state: AppState,
    conversation_history: Vec<ChatMessage>,
}

impl Repl {
    pub fn new(state: AppState) -> Self {
        ui::init_terminal();
        Self {
            state,
            conversation_history: Vec::new(),
        }
    }

    pub async fn start(&mut self, initial_prompt: Option<String>) -> anyhow::Result<()> {
        ui::print_welcome();

        if let Some(prompt) = initial_prompt {
            self.process_input(&prompt).await?;
        }

        let stdin = io::stdin();
        let mut stdout = io::stdout();

        loop {
            ui::print_prompt();
            stdout.flush()?;

            let mut input = String::new();
            stdin.lock().read_line(&mut input)?;
            let input = input.trim();

            if input.is_empty() {
                continue;
            }

            if self.maybe_process_ultraplan(input).await? {
                continue;
            }

            match input {
                "exit" | "quit" | ".exit" | ":q" => {
                    println!(
                        "\n  {} {}\n",
                        "👋".yellow(),
                        "Goodbye!".truecolor(255, 140, 66).bold()
                    );
                    break;
                }
                "help" | ".help" | ":h" => ui::print_help(),
                "status" | ".status" => self.print_status(),
                "clear" | ".clear" | ":c" => ui::clear_screen(),
                "history" | ".history" => self.print_history(),
                "reset" | ".reset" => self.reset_conversation(),
                "config" | ".config" => self.print_config(),
                _ => self.process_input(input).await?,
            }
        }

        Ok(())
    }

    async fn process_input(&mut self, input: &str) -> anyhow::Result<()> {
        ui::print_user_message(input);

        let client = ApiClient::new(self.state.settings.clone());
        if client.get_api_key().is_none() {
            ui::print_error("API key not configured\n\nSet it with an environment variable such as GEMINI_API_KEY or OPENROUTER_API_KEY, or run:\n  claude-code config set api_key \"your-api-key\"");
            return Ok(());
        }

        self.conversation_history.push(ChatMessage::user(input));
        ui::print_typing_indicator();

        let messages = self.conversation_history.clone();
        let max_tokens = self.state.settings.api.max_tokens;

        match client
            .chat_with_overrides(messages, None, None, Some(max_tokens), Some(0.7))
            .await
        {
            Ok(response) => {
                if let Some(choice) = response.choices.first() {
                    if let Some(content) = choice.message.content.as_deref() {
                        ui::print_claude_message(content);
                        self.conversation_history
                            .push(ChatMessage::assistant(content.to_string()));
                    }
                }

                if let Some(usage) = response.usage {
                    println!(
                        "  {} {} prompt · {} generated · {} total",
                        "◦".truecolor(100, 100, 100),
                        usage.prompt_tokens.to_string().truecolor(150, 150, 150),
                        usage.completion_tokens.to_string().truecolor(150, 150, 150),
                        usage.total_tokens.to_string().truecolor(180, 180, 180)
                    );
                }
            }
            Err(e) => {
                ui::print_error(&format!("Request failed: {}", e));
            }
        }

        Ok(())
    }

    async fn maybe_process_ultraplan(&mut self, input: &str) -> anyhow::Result<bool> {
        let decision = process_ultraplan_input(input);
        let UltraplanInputAction::Route(route) = decision.action else {
            return Ok(false);
        };

        let session =
            crate::plan_mode::PlanModeSession::new(self.state.settings.working_dir.clone());
        let handler = UltraplanCommandHandler::new(session);
        let result = handler.execute(route.clone()).await?;
        ui::print_success(&format!(
            "Ultraplan {} mode active",
            result.launch_mode.as_str()
        ));

        let enhanced_prompt = format!(
            "{}\n\nUser request: {}",
            result.system_prompt.trim(),
            route.cleaned_prompt
        );
        self.process_input(&enhanced_prompt).await?;
        Ok(true)
    }

    fn print_status(&self) {
        let status = ui::StatusInfo {
            model: self.state.settings.model.clone(),
            api_base: self.state.settings.api.base_url.clone(),
            max_tokens: self.state.settings.api.max_tokens.to_string(),
            timeout: self.state.settings.api.timeout,
            streaming: self.state.settings.api.streaming,
            message_count: self.conversation_history.len(),
            api_key_set: self.state.settings.api.get_api_key().is_some(),
        };
        ui::print_status(&status);
    }

    fn print_history(&self) {
        println!();
        if self.conversation_history.is_empty() {
            println!(
                "  {} {}",
                "◦".truecolor(100, 100, 100),
                "No conversation history".bright_black()
            );
        } else {
            println!(
                "  {} {}",
                "◦".truecolor(147, 112, 219),
                format!(
                    "Conversation history ({} messages)",
                    self.conversation_history.len()
                )
                .truecolor(147, 112, 219)
                .bold()
            );
            println!();

            for (i, msg) in self.conversation_history.iter().enumerate() {
                let role_label = match msg.role.as_str() {
                    "user" => "You".truecolor(255, 180, 100),
                    "assistant" => "Claude".truecolor(200, 150, 255),
                    _ => "Unknown".bright_black(),
                };

                let content = msg.content.as_deref().unwrap_or("");
                let preview: String = content.chars().take(50).collect();
                let suffix = if content.len() > 50 { "..." } else { "" };

                println!(
                    "  {}. {}  {}{}",
                    (i + 1).to_string().truecolor(100, 100, 100),
                    role_label,
                    preview.bright_white(),
                    suffix.bright_black()
                );
            }
        }
        println!();
    }

    fn print_config(&self) {
        println!();
        println!(
            "  {} {}",
            "⚙".truecolor(147, 112, 219),
            "Configuration".truecolor(147, 112, 219).bold()
        );
        println!();

        match serde_json::to_string_pretty(&self.state.settings.redacted_for_display()) {
            Ok(json) => {
                for line in json.lines() {
                    println!("  {}", line.bright_white());
                }
            }
            Err(_) => {
                ui::print_error("Failed to serialize configuration");
            }
        }
        println!();
    }

    fn reset_conversation(&mut self) {
        self.conversation_history.clear();
        ui::print_success("Conversation reset");
        println!();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Settings;
    use futures::FutureExt;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::thread;

    #[test]
    fn test_repl_creation() {
        let state = AppState::default();
        let repl = Repl::new(state);
        assert!(repl.conversation_history.is_empty());
    }

    #[tokio::test]
    async fn process_input_uses_async_http_inside_tokio_runtime() {
        let response_body = r#"{
            "id": "chatcmpl-test",
            "object": "chat.completion",
            "created": 0,
            "model": "test-model",
            "choices": [{
                "index": 0,
                "message": {"role": "assistant", "content": "pong"},
                "finish_reason": "stop"
            }],
            "usage": {
                "prompt_tokens": 1,
                "completion_tokens": 1,
                "total_tokens": 2
            }
        }"#;
        let base_url = spawn_openai_chat_server(response_body);
        let mut settings = Settings::default();
        settings.api.api_key = Some("test-key".to_string());
        settings.api.base_url = base_url;
        settings.api.proxy_url = None;
        settings.model = "test-model".to_string();

        let mut repl = Repl::new(AppState::new(settings));
        let result = std::panic::AssertUnwindSafe(repl.process_input("ping"))
            .catch_unwind()
            .await;

        assert!(result.is_ok(), "REPL input should not panic inside Tokio");
        result.unwrap().expect("input processing should complete");
        assert_eq!(repl.conversation_history.len(), 2);
        assert_eq!(
            repl.conversation_history[1].content.as_deref(),
            Some("pong")
        );
    }

    fn spawn_openai_chat_server(response_body: &'static str) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind test server");
        let address = listener.local_addr().expect("test server address");

        thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("accept request");
            let mut buffer = [0_u8; 4096];
            let _ = stream.read(&mut buffer);
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                response_body.len(),
                response_body
            );
            stream
                .write_all(response.as_bytes())
                .expect("write response");
        });

        format!("http://{}", address)
    }
}
