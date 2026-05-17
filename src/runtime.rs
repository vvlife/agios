use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use anyhow::Result;
use tokio::sync::mpsc;
use tracing::info;
use uuid::Uuid;

use crate::llm::LLMProvider;
use crate::storage::Storage;
use crate::types::*;

type ToolHandler = Arc<dyn Fn(String) -> Pin<Box<dyn Future<Output = Result<String>> + Send>> + Send + Sync>;

pub struct AgentRuntime {
    pub config: AgentConfig,
    pub provider: Box<dyn LLMProvider>,
    pub storage: Arc<Storage>,
    tools: Vec<ToolDef>,
    tool_handlers: HashMap<String, ToolHandler>,
    pub messages: Vec<Message>,
    pub session_id: String,
    pub step: u32,
    total_prompt_tokens: u32,
    total_completion_tokens: u32,
    progress_tx: Option<mpsc::Sender<String>>,
}

impl AgentRuntime {
    pub fn new(config: AgentConfig, provider: Box<dyn LLMProvider>, storage: Arc<Storage>) -> Self {
        let session_id = Uuid::new_v4().to_string();
        let mut rt = Self {
            config,
            provider,
            storage,
            tools: Vec::new(),
            tool_handlers: HashMap::new(),
            messages: Vec::new(),
            session_id,
            step: 0,
            total_prompt_tokens: 0,
            total_completion_tokens: 0,
            progress_tx: None,
        };
        rt.register_default_tools();
        rt
    }

    pub fn with_progress(mut self, tx: mpsc::Sender<String>) -> Self {
        self.progress_tx = Some(tx);
        self
    }

    fn register_tool(&mut self, def: ToolDef, handler: ToolHandler) {
        let name = def.function.name.clone();
        self.tools.push(def);
        self.tool_handlers.insert(name, handler);
    }

    fn register_default_tools(&mut self) {
        self.register_tool(
            ToolDef::new("read_file", "Read the contents of a file at the given path",
                serde_json::json!({"type":"object","properties":{"path":{"type":"string","description":"Absolute path to the file"}},"required":["path"]})),
            Arc::new(|args| Box::pin(async move {
                let v: serde_json::Value = serde_json::from_str(&args)?;
                let path = v["path"].as_str().ok_or_else(|| anyhow::anyhow!("missing path"))?;
                let content = std::fs::read_to_string(path)?;
                Ok(content)
            })),
        );
        self.register_tool(
            ToolDef::new("write_file", "Write content to a file at the given path",
                serde_json::json!({"type":"object","properties":{"path":{"type":"string","description":"Absolute path to the file"},"content":{"type":"string","description":"Content to write"}},"required":["path","content"]})),
            Arc::new(|args| Box::pin(async move {
                let v: serde_json::Value = serde_json::from_str(&args)?;
                let path = v["path"].as_str().ok_or_else(|| anyhow::anyhow!("missing path"))?;
                let content = v["content"].as_str().ok_or_else(|| anyhow::anyhow!("missing content"))?;
                std::fs::write(path, content)?;
                Ok(format!("Wrote {} bytes to {}", content.len(), path))
            })),
        );
        self.register_tool(
            ToolDef::new("run_command", "Execute a shell command and return its output",
                serde_json::json!({"type":"object","properties":{"command":{"type":"string","description":"Shell command to run"}},"required":["command"]})),
            Arc::new(|args| Box::pin(async move {
                let v: serde_json::Value = serde_json::from_str(&args)?;
                let cmd = v["command"].as_str().ok_or_else(|| anyhow::anyhow!("missing command"))?;
                let output = tokio::process::Command::new("sh").arg("-c").arg(cmd).output().await?;
                let stdout = String::from_utf8_lossy(&output.stdout);
                let stderr = String::from_utf8_lossy(&output.stderr);
                let mut result = String::new();
                if !stdout.is_empty() { result.push_str(&stdout); }
                if !stderr.is_empty() { if !result.is_empty() { result.push('\n'); } result.push_str("stderr: "); result.push_str(&stderr); }
                if !output.status.success() { result.push_str(&format!("\nExit code: {}", output.status.code().unwrap_or(-1))); }
                Ok(result)
            })),
        );
        self.register_tool(
            ToolDef::new("web_fetch", "Fetch a URL and return its content as text",
                serde_json::json!({"type":"object","properties":{"url":{"type":"string","description":"URL to fetch"}},"required":["url"]})),
            Arc::new(|args| Box::pin(async move {
                let v: serde_json::Value = serde_json::from_str(&args)?;
                let url = v["url"].as_str().ok_or_else(|| anyhow::anyhow!("missing url"))?;
                let client = reqwest::Client::builder().timeout(std::time::Duration::from_secs(30)).build()?;
                let resp = client.get(url).send().await?;
                let text = resp.text().await?;
                Ok(text)
            })),
        );
        self.register_tool(
            ToolDef::new("think", "Use this to reason through a problem step by step without producing output.",
                serde_json::json!({"type":"object","properties":{"thought":{"type":"string","description":"Your reasoning"}},"required":["thought"]})),
            Arc::new(|args| Box::pin(async move {
                let v: serde_json::Value = serde_json::from_str(&args)?;
                info!("Agent thought: {}", v["thought"].as_str().unwrap_or(""));
                Ok("Thought recorded.".into())
            })),
        );
    }

    pub fn from_checkpoint(
        config: AgentConfig,
        provider: Box<dyn LLMProvider>,
        storage: Arc<Storage>,
        session_id: &str,
        messages: Vec<Message>,
        step: u32,
    ) -> Self {
        let mut rt = Self {
            config,
            provider,
            storage,
            tools: Vec::new(),
            tool_handlers: HashMap::new(),
            messages,
            session_id: session_id.to_string(),
            step,
            total_prompt_tokens: 0,
            total_completion_tokens: 0,
            progress_tx: None,
        };
        rt.register_default_tools();
        rt
    }

    pub async fn run(&mut self, input: &str) -> Result<String> {
        self.messages.push(Message::user(input));
        let mut final_content = String::new();
        loop {
            if self.step >= self.config.max_steps {
                let msg = format!("\n⚠ Max steps reached ({})", self.config.max_steps);
                eprintln!("{}", msg);
                final_content.push_str(&msg);
                break;
            }
            show_spinner(true);
            self.send_progress("💭 Thinking...").await;
            let response = self.provider.chat(&self.messages, &self.tools).await;
            show_spinner(false);
            let response = response?;
            self.total_prompt_tokens += response.usage.prompt_tokens;
            self.total_completion_tokens += response.usage.completion_tokens;
            let tool_calls = response.tool_calls.clone();
            self.messages.push(Message::assistant(
                response.content.clone().unwrap_or_default(),
                response.tool_calls,
            ));
            let cp_data = serde_json::to_vec(&self.messages)?;
            self.storage.save_checkpoint(
                None,
                &self.config.name,
                &self.session_id,
                self.step,
                &cp_data,
            )?;
            if let Some(tcalls) = tool_calls {
                for tc in tcalls {
                    if self.step >= self.config.max_steps {
                        break;
                    }
                    info!("Tool call: {} ({})", tc.function.name, tc.id);
                    let args_preview: String = serde_json::from_str::<serde_json::Value>(&tc.function.arguments)
                        .ok()
                        .and_then(|v| {
                            let s = match v.get("path").or_else(|| v.get("command")).or_else(|| v.get("url")).or_else(|| v.get("thought")) {
                                Some(val) => val.as_str().unwrap_or("").to_string(),
                                None => v.to_string(),
                            };
                            Some(s)
                        })
                        .unwrap_or_default();
                    let preview = if args_preview.len() > 80 {
                        format!("{}…", &args_preview[..80])
                    } else {
                        args_preview
                    };
                    self.send_progress(&format!("🛠  {}: {}", tc.function.name, preview)).await;
                    let result = match self.execute_tool(&tc).await {
                        Ok(r) => r,
                        Err(e) => format!("Error: {}", e),
                    };
                    let result_len = result.len();
                    self.send_progress(&format!("✅ {} → {} chars", tc.function.name, result_len)).await;
                    self.messages.push(Message::tool(
                        result,
                        tc.id.clone(),
                        tc.function.name.clone(),
                    ));
                    self.step += 1;
                }
                let cp_data = serde_json::to_vec(&self.messages)?;
                self.storage.save_checkpoint(
                    None,
                    &self.config.name,
                    &self.session_id,
                    self.step,
                    &cp_data,
                )?;
                continue;
            }
            if let Some(content) = response.content {
                if !content.is_empty() {
                    final_content = content;
                }
            }
            break;
        }
        Ok(final_content)
    }

    async fn execute_tool(&self, call: &ToolCall) -> Result<String> {
        let handler = self.tool_handlers.get(&call.function.name).ok_or_else(|| {
            anyhow::anyhow!("Unknown tool: {}", call.function.name)
        })?;
        handler(call.function.arguments.clone()).await
    }

    async fn send_progress(&self, msg: &str) {
        if let Some(tx) = &self.progress_tx {
            tx.send(msg.to_string()).await.ok();
        }
    }

    pub fn stats(&self) -> serde_json::Value {
        serde_json::json!({
            "session_id": self.session_id,
            "agent": self.config.name,
            "provider": self.provider.provider_name(),
            "model": self.provider.model_name(),
            "steps": self.step,
            "messages": self.messages.len(),
            "tokens": {
                "prompt": self.total_prompt_tokens,
                "completion": self.total_completion_tokens,
                "total": self.total_prompt_tokens + self.total_completion_tokens,
            }
        })
    }
}

fn show_spinner(on: bool) {
    use std::io::Write;
    if on {
        print!("\r🤔 ");
    } else {
        print!("\r   \r");
    }
    std::io::stdout().flush().ok();
}
