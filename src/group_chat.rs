use std::sync::Arc;
use serde::Serialize;
use tokio::sync::mpsc;
use crate::llm::{LLMProvider, OpenAIProvider};
use crate::provider::ProviderOptions;
use crate::types::*;

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum GroupChatEvent {
    RouterThinking,
    RouterResult { selected: Vec<String>, reasoning: String },
    AgentStart { agent: String },
    AgentToken { agent: String, token: String },
    AgentDone { agent: String, content: String },
    Error { agent: String, message: String },
    DoneAll,
}

pub struct AgentGroupChat {
    api_key: String,
    model: String,
    base_url: String,
    provider_name: String,
    options: ProviderOptions,
    storage: Arc<crate::storage::Storage>,
}

impl AgentGroupChat {
    pub fn new(
        api_key: String, model: String, base_url: String,
        provider_name: String, options: ProviderOptions,
        storage: Arc<crate::storage::Storage>,
    ) -> Self {
        Self { api_key, model, base_url, provider_name, options, storage }
    }

    pub async fn run(
        &self,
        message: &str,
        agents: &[String],
        tx: mpsc::Sender<GroupChatEvent>,
    ) {
        // Step 1: Route — determine which agent(s) should handle this
        tx.send(GroupChatEvent::RouterThinking).await.ok();
        let selected = self.route(message, agents).await;
        tx.send(GroupChatEvent::RouterResult {
            selected: selected.clone(),
            reasoning: String::new(),
        }).await.ok();

        if selected.is_empty() {
            tx.send(GroupChatEvent::DoneAll).await.ok();
            return;
        }

        // Step 2: Run only the selected agents
        let mut handles = Vec::new();
        for agent_name in &selected {
            let name = agent_name.clone();
            let msg = message.to_string();
            let api_key = self.api_key.clone();
            let model = self.model.clone();
            let base_url = self.base_url.clone();
            let provider_name = self.provider_name.clone();
            let options = ProviderOptions { ..self.options.clone() };
            let tx = tx.clone();

            handles.push(tokio::spawn(async move {
                tx.send(GroupChatEvent::AgentStart { agent: name.clone() }).await.ok();

                let instructions = crate::agent::get_agent_instructions(&name);

                let provider = OpenAIProvider::new(
                    api_key, model, base_url, provider_name, options,
                );
                let system = if instructions.is_empty() {
                    "You are a helpful assistant. Respond conversationally and concisely.".to_string()
                } else {
                    format!("[Role: {}]\n\nRespond based on your role.", instructions)
                };

                let messages = vec![
                    Message::system(&system),
                    Message::user(&msg),
                ];

                match provider.chat(&messages, &[]).await {
                    Ok(resp) => {
                        let content = resp.content.unwrap_or_default();
                        tx.send(GroupChatEvent::AgentDone { agent: name, content }).await.ok();
                    }
                    Err(e) => {
                        tx.send(GroupChatEvent::Error { agent: name, message: format!("Error: {}", e) }).await.ok();
                    }
                }
            }));
        }

        for h in handles {
            h.await.ok();
        }
        tx.send(GroupChatEvent::DoneAll).await.ok();
    }

    async fn route(&self, message: &str, agents: &[String]) -> Vec<String> {
        // Build a list of available agents with their descriptions
        let mut agent_list = String::new();
        for name in agents {
            let desc = crate::agent::load_agent(name)
                .ok()
                .map(|a| {
                    let skill_list = a.skills.join(", ");
                    if skill_list.is_empty() {
                        a.description
                    } else {
                        format!("{} (skills: {})", a.description, skill_list)
                    }
                })
                .or_else(|| {
                    crate::skill::load_skill(name).ok().map(|s| s.description)
                })
                .unwrap_or_default();
            agent_list.push_str(&format!("- {}: {}\n", name, desc));
        }

        let provider = OpenAIProvider::new(
            self.api_key.clone(), self.model.clone(),
            self.base_url.clone(), self.provider_name.clone(),
            ProviderOptions { ..self.options.clone() },
        );

        let router_prompt = format!(
            "You are a router. Analyze the user's request and select the single most appropriate agent to handle it.\n\n\
             Available agents:\n{}\n\n\
             Rules:\n\
             - Pick the ONE agent whose expertise best matches the request\n\
             - If the request is about writing code/tests -> test-writer\n\
             - If the request is about debugging/fixing errors -> debug\n\
             - If the request is about HTML/CSS/JS/frontend -> web-dev\n\
             - If the request is about Python/backend -> python-dev\n\
             - If the request is about shell/terminal/commands -> shell-master\n\
             - If the request is about Git/version control -> git-workflow\n\
             - If the request is about security/auditing -> security-audit\n\
             - If the request is about data analysis/stats -> data-science\n\
             - If the request is about writing documentation -> document\n\
             - If the request is about refactoring/improving code -> refactor\n\
             - If the request is about code review -> code-review\n\n\
             Respond with ONLY the agent name (e.g., \"web-dev\"). If none match, respond with \"none\".\n\n\
             User message: {}",
            agent_list, message
        );

        let messages = vec![
            Message::user(&router_prompt),
        ];

        match provider.chat(&messages, &[]).await {
            Ok(resp) => {
                let content = resp.content.unwrap_or_default().trim().to_lowercase();
                if content == "none" {
                    vec![]
                } else {
                    // Find which agent name appears in the response
                    let matched: Vec<String> = agents.iter()
                        .filter(|a| content.contains(&a.to_lowercase()))
                        .cloned()
                        .collect();
                    if matched.is_empty() {
                        // Try direct match on the first word
                        agents.iter()
                            .find(|a| content.starts_with(&a.to_lowercase()))
                            .cloned()
                            .map(|a| vec![a])
                            .unwrap_or_default()
                    } else {
                        matched
                    }
                }
            }
            Err(_) => vec![] // fallback: no agent selected
        }
    }
}
