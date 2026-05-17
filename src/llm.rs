use anyhow::Result;
use async_trait::async_trait;

use crate::provider::ProviderOptions;
use crate::types::*;

#[async_trait]
pub trait LLMProvider: Send + Sync {
    async fn chat(&self, messages: &[Message], tools: &[ToolDef]) -> Result<LLMResponse>;
    fn model_name(&self) -> &str;
    fn provider_name(&self) -> &str;
}

pub struct OpenAIProvider {
    pub api_key: String,
    pub model: String,
    pub base_url: String,
    pub name: String,
    pub options: ProviderOptions,
}

impl OpenAIProvider {
    pub fn new(api_key: String, model: String, base_url: String, name: String, options: ProviderOptions) -> Self {
        Self { api_key, model, base_url, name, options }
    }

    fn prepare_messages(&self, messages: &[Message]) -> Vec<Message> {
        if !self.options.fake_cc_system_prompt {
            return messages.to_vec();
        }
        let mut system_content = String::new();
        let mut rest: Vec<Message> = Vec::new();
        for m in messages {
            if m.role == "system" {
                if !system_content.is_empty() {
                    system_content.push('\n');
                }
                system_content.push_str(&m.content);
            } else {
                rest.push(m.clone());
            }
        }
        if !system_content.is_empty() {
            if let Some(first) = rest.first_mut() {
                first.content = format!("{}\n\n{}", system_content, first.content);
            } else {
                rest.insert(0, Message::user(system_content));
            }
        }
        rest
    }

    async fn send_with_retry(&self, url: &str, body: &serde_json::Value) -> Result<serde_json::Value> {
        let max_retries = self.options.max_retries;
        let timeout_secs = self.options.read_timeout;
        let mut last_err: Option<anyhow::Error> = None;
        for attempt in 0..=max_retries {
            if attempt > 0 {
                tokio::time::sleep(std::time::Duration::from_secs(2u64.pow(attempt as u32 - 1))).await;
            }
            let client = reqwest::Client::builder()
                .timeout(std::time::Duration::from_secs(timeout_secs))
                .build()?;
            let mut req = client.post(url).header("Authorization", format!("Bearer {}", self.api_key));
            req = req.json(body);
            match req.send().await {
                Ok(resp) => {
                    if !resp.status().is_success() {
                        let status = resp.status();
                        let err_text = resp.text().await.unwrap_or_default();
                        let err = anyhow::anyhow!("LLM API error ({}): {}", status, err_text);
                        if attempt < max_retries && status.as_u16() >= 500 {
                            last_err = Some(err);
                            continue;
                        }
                        return Err(err);
                    }
                    return Ok(resp.json().await?);
                }
                Err(e) => {
                    let err = anyhow::anyhow!("Request failed: {}", e);
                    if attempt < max_retries && (e.is_timeout() || e.is_connect()) {
                        last_err = Some(err);
                        continue;
                    }
                    return Err(err);
                }
            }
        }
        Err(last_err.unwrap_or_else(|| anyhow::anyhow!("Request failed after {} retries", max_retries)))
    }
}

#[async_trait]
impl LLMProvider for OpenAIProvider {
    async fn chat(&self, messages: &[Message], tools: &[ToolDef]) -> Result<LLMResponse> {
        let url = format!("{}/chat/completions", self.base_url.trim_end_matches('/'));
        let processed = self.prepare_messages(messages);
        let mut body = serde_json::json!({
            "model": self.model,
            "messages": processed,
        });
        if !tools.is_empty() {
            body["tools"] = serde_json::to_value(tools)?;
            body["tool_choice"] = serde_json::json!("auto");
        }
        if let Some(tt) = &self.options.thinking_type {
            body["thinking_type"] = serde_json::json!(tt);
        }
        let data = self.send_with_retry(&url, &body).await?;
        let choice = &data["choices"][0];
        let message = &choice["message"];
        let content = message["content"].as_str().map(|s| s.to_string());
        let tool_calls = message["tool_calls"].as_array().map(|arr| {
            arr.iter()
                .map(|tc| ToolCall {
                    id: tc["id"].as_str().unwrap_or("").to_string(),
                    call_type: tc["type"].as_str().unwrap_or("function").to_string(),
                    function: ToolFunction {
                        name: tc["function"]["name"].as_str().unwrap_or("").to_string(),
                        arguments: tc["function"]["arguments"].as_str().unwrap_or("{}").to_string(),
                    },
                })
                .collect()
        });
        let usage_data = &data["usage"];
        let usage = TokenUsage {
            prompt_tokens: usage_data["prompt_tokens"].as_u64().unwrap_or(0) as u32,
            completion_tokens: usage_data["completion_tokens"].as_u64().unwrap_or(0) as u32,
            total_tokens: usage_data["total_tokens"].as_u64().unwrap_or(0) as u32,
        };
        Ok(LLMResponse { content, tool_calls, usage })
    }

    fn model_name(&self) -> &str {
        &self.model
    }

    fn provider_name(&self) -> &str {
        &self.name
    }
}
