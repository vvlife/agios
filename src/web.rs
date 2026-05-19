use std::path::PathBuf;
use std::sync::Arc;

use anyhow::Result;
use axum::body::{Body, Bytes};
use axum::extract::Query;
use axum::extract::State;
use axum::http::{HeaderValue, Method};
use axum::response::Html;
use axum::response::Redirect;
use axum::response::Response;
use axum::routing::{delete, get, post, put};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use std::convert::Infallible;
use tokio::sync::Mutex;
use tokio_stream::wrappers::ReceiverStream;
use tower_http::cors::CorsLayer;

use crate::dispatch::DispatchRuntime;
use crate::llm::LLMProvider;
use crate::llm::OpenAIProvider;
use crate::provider::{self, ProviderConfig, ProviderOptions};
use crate::runtime::AgentRuntime;
use crate::skill as skill_mgr;
use crate::storage::Storage;
use crate::types::{AgentConfig, Message};

fn get_agent_instructions(agent_name: &str) -> String {
    if agent_name.is_empty() || agent_name == "None" {
        String::new()
    } else if let Ok(skill) = crate::skill::load_skill(agent_name) {
        // Legacy: agent name is a single skill name
        skill.instructions
    } else {
        // Agent with multiple skills
        crate::agent::get_agent_instructions(agent_name)
    }
}

#[derive(Clone)]
pub struct WebConfig {
    pub api_key: String,
    pub model: String,
    pub base_url: String,
    pub options: ProviderOptions,
    pub provider_name: String,
    pub max_steps: u32,
    pub port: u16,
    pub wechat_token: String,
    pub wechat: bool,
}

pub struct AppState {
    pub cfg: WebConfig,
    pub storage: Arc<Storage>,
    pub current_provider: Option<ProviderConfig>,
    pub wechat_channel: Option<crate::wechat::WeChatChannel>,
    pub agios_dir: PathBuf,
    pub current_agent: String,
    pub group_chat_agents: Vec<String>,
}

impl AppState {
    pub(crate) fn provider_config(&self) -> (String, String, String, String, ProviderOptions) {
        if let Some(p) = &self.current_provider {
            (p.api_key.clone(), p.model.clone(), p.base_url.clone(), p.name.clone(), p.options.clone())
        } else {
            (self.cfg.api_key.clone(), self.cfg.model.clone(), self.cfg.base_url.clone(), self.cfg.provider_name.clone(), self.cfg.options.clone())
        }
    }
}

#[derive(Deserialize)]
pub struct ChatRequest {
    pub message: String,
    pub session_id: Option<String>,
}

#[derive(Serialize)]
pub struct ChatResponse {
    pub response: String,
    pub session_id: String,
    pub stats: serde_json::Value,
}

#[derive(Deserialize)]
pub struct ChatSimpleRequest {
    pub message: String,
}

#[derive(Serialize)]
pub struct ChatSimpleResponse {
    pub response: String,
    pub stats: serde_json::Value,
}

#[derive(Deserialize)]
pub struct GenerateRequest {
    pub prompt: String,
    pub system_prompt: Option<String>,
}

#[derive(Serialize)]
pub struct GenerateResponse {
    pub result: String,
    pub stats: serde_json::Value,
}

#[derive(Deserialize)]
pub struct DispatchRequest {
    pub input: String,
}

#[derive(Serialize)]
pub struct DispatchResponse {
    pub plan: Vec<crate::dispatch::PlanStep>,
    pub step_results: Vec<crate::dispatch::StepResult>,
    pub final_output: String,
    pub stats: serde_json::Value,
}

#[derive(Serialize)]
pub struct ProviderInfo {
    pub name: String,
    pub model: String,
    pub base_url: String,
}

#[derive(Serialize)]
pub struct ProviderItem {
    pub name: String,
    pub model: String,
    pub base_url: String,
    pub provider_type: String,
    pub default: bool,
}

#[derive(Serialize)]
pub struct StatusResponse {
    pub version: String,
    pub provider: ProviderInfo,
    pub api_key_configured: bool,
    pub sessions: Vec<serde_json::Value>,
}

#[derive(Deserialize)]
pub struct SwitchProviderRequest {
    pub name: String,
}

#[derive(Serialize)]
pub struct ProvidersResponse {
    pub providers: Vec<ProviderItem>,
    pub current: String,
}

pub fn web_html() -> &'static str {
    include_str!("webui/index.html")
}

pub async fn handle_root() -> Html<&'static str> {
    Html(web_html())
}

pub async fn handle_health() -> Json<serde_json::Value> {
    Json(serde_json::json!({"status": "ok", "time": chrono::Utc::now().to_rfc3339()}))
}

pub async fn handle_chat(
    State(state): State<Arc<Mutex<AppState>>>,
    Json(req): Json<ChatRequest>,
) -> Json<ChatResponse> {
    let state = state.lock().await;
    let (api_key, model, base_url, provider_name, options) = state.provider_config();
    let agent_instructions = get_agent_instructions(&state.current_agent);
    let mut config = AgentConfig {
        model: model.clone(),
        max_steps: state.cfg.max_steps,
        ..Default::default()
    };
    if !agent_instructions.is_empty() {
        config.system_prompt = format!("[Agent Role: {}]\n\n{}", agent_instructions, config.system_prompt);
    }
    let provider = Box::new(OpenAIProvider::new(
        api_key, config.model.clone(), base_url,
        provider_name, options,
    ));
    let mut rt = AgentRuntime::new(config, provider, state.storage.clone());
    let session_id = rt.session_id.clone();
    let result = rt.run(&req.message).await;
    let resp = match &result {
        Ok(r) => r.clone(),
        Err(e) => format!("Error: {}", e),
    };
    Json(ChatResponse { response: resp, session_id, stats: rt.stats() })
}

pub async fn handle_status(State(state): State<Arc<Mutex<AppState>>>) -> Json<StatusResponse> {
    let state = state.lock().await;
    let (_, model, _, provider_name, _) = state.provider_config();
    let sessions = state.storage.list_sessions().unwrap_or_default();
    let session_list: Vec<serde_json::Value> = sessions
        .into_iter()
        .map(|(id, agent, created, status)| {
            serde_json::json!({"id": id, "agent": agent, "created": created, "status": status})
        })
        .collect();
    Json(StatusResponse {
        version: "0.1.0".into(),
        provider: ProviderInfo {
            name: provider_name,
            model,
            base_url: String::new(),
        },
        api_key_configured: true,
        sessions: session_list,
    })
}

pub async fn handle_providers(State(state): State<Arc<Mutex<AppState>>>) -> Json<ProvidersResponse> {
    let state = state.lock().await;
    let (_, _model, _, provider_name, _) = state.provider_config();
    let providers = provider::load_providers().unwrap_or_default();
    let items: Vec<ProviderItem> = providers.iter().map(|p| ProviderItem {
        name: p.name.clone(),
        model: p.model.clone(),
        base_url: p.base_url.clone(),
        provider_type: p.provider_type.clone(),
        default: p.default,
    }).collect();
    Json(ProvidersResponse { providers: items, current: provider_name })
}

pub async fn handle_switch_provider(
    State(state): State<Arc<Mutex<AppState>>>,
    Json(req): Json<SwitchProviderRequest>,
) -> Json<serde_json::Value> {
    let providers = provider::load_providers().unwrap_or_default();
    if let Some(p) = provider::find_provider(&providers, &req.name) {
        let mut s = state.lock().await;
        s.current_provider = Some(p.clone());
        Json(serde_json::json!({"ok": true, "name": p.name, "model": p.model}))
    } else {
        Json(serde_json::json!({"ok": false, "error": "Provider not found"}))
    }
}

// ── Provider CRUD ──

#[derive(Deserialize)]
pub struct ProviderCreateRequest {
    pub name: String,
    pub api_key: String,
    pub base_url: String,
    pub model: String,
    pub provider_type: Option<String>,
    pub default: Option<bool>,
}

#[derive(Deserialize)]
pub struct ProviderUpdateRequest {
    pub api_key: Option<String>,
    pub base_url: Option<String>,
    pub model: Option<String>,
    pub provider_type: Option<String>,
    pub default: Option<bool>,
}

pub async fn handle_create_provider(
    Json(req): Json<ProviderCreateRequest>,
) -> Json<serde_json::Value> {
    let mut providers = provider::load_providers().unwrap_or_default();
    if providers.iter().any(|p| p.name == req.name) {
        return Json(serde_json::json!({"ok": false, "error": "Provider already exists"}));
    }
    let is_default = req.default.unwrap_or(providers.is_empty());
    let p = ProviderConfig {
        name: req.name,
        api_key: req.api_key,
        base_url: req.base_url,
        model: req.model.clone(),
        models: Some(vec![req.model]),
        provider_type: req.provider_type.unwrap_or_else(|| "openai-compatible".into()),
        options: ProviderOptions::default(),
        default: is_default,
    };
    providers.push(p);
    provider::save_providers(&providers).ok();
    Json(serde_json::json!({"ok": true}))
}

pub async fn handle_update_provider(
    axum::extract::Path(name): axum::extract::Path<String>,
    Json(req): Json<ProviderUpdateRequest>,
) -> Json<serde_json::Value> {
    let mut providers = provider::load_providers().unwrap_or_default();
    if !providers.iter().any(|p| p.name == name) {
        return Json(serde_json::json!({"ok": false, "error": "Provider not found"}));
    }
    let set_default = req.default;
    providers = providers.into_iter().map(|mut p| {
        if p.name == name {
            if let Some(v) = &req.api_key { p.api_key = v.clone(); }
            if let Some(v) = &req.base_url { p.base_url = v.clone(); }
            if let Some(v) = &req.model { p.model = v.clone(); }
            if let Some(v) = &req.provider_type { p.provider_type = v.clone(); }
            if let Some(v) = set_default { p.default = v; }
        } else if set_default == Some(true) {
            p.default = false;
        }
        p
    }).collect();
    provider::save_providers(&providers).ok();
    Json(serde_json::json!({"ok": true}))
}

pub async fn handle_delete_provider(
    axum::extract::Path(name): axum::extract::Path<String>,
) -> Json<serde_json::Value> {
    let mut providers = provider::load_providers().unwrap_or_default();
    let len_before = providers.len();
    providers.retain(|p| p.name != name);
    if providers.len() == len_before {
        return Json(serde_json::json!({"ok": false, "error": "Provider not found"}));
    }
    if !providers.iter().any(|p| p.default) {
        if let Some(first) = providers.first_mut() {
            first.default = true;
        }
    }
    provider::save_providers(&providers).ok();
    Json(serde_json::json!({"ok": true, "providers_remaining": providers.len()}))
}

// ── Model management ──

#[derive(Deserialize)]
pub struct ModelAddRequest {
    pub model: String,
}

pub async fn handle_add_model(
    axum::extract::Path(provider_name): axum::extract::Path<String>,
    Json(req): Json<ModelAddRequest>,
) -> Json<serde_json::Value> {
    let mut providers = provider::load_providers().unwrap_or_default();
    let idx = providers.iter().position(|p| p.name == provider_name);
    let idx = match idx {
        Some(i) => i,
        None => return Json(serde_json::json!({"ok": false, "error": "Provider not found"})),
    };
    let models = providers[idx].models.get_or_insert_with(Vec::new);
    if !models.contains(&req.model) {
        models.push(req.model.clone());
    }
    let models_out = models.clone();
    provider::save_providers(&providers).ok();
    Json(serde_json::json!({"ok": true, "models": models_out}))
}

pub async fn handle_remove_model(
    axum::extract::Path(provider_name): axum::extract::Path<String>,
    Json(req): Json<ModelAddRequest>,
) -> Json<serde_json::Value> {
    let mut providers = provider::load_providers().unwrap_or_default();
    let p = match provider::find_provider_mut(&mut providers, &provider_name) {
        Some(p) => p,
        None => return Json(serde_json::json!({"ok": false, "error": "Provider not found"})),
    };
    let model = &req.model;
    if let Some(models) = &mut p.models {
        models.retain(|m| m != model);
    }
    if p.model == *model {
        if let Some(models) = &p.models {
            p.model = models.first().cloned().unwrap_or_default();
        }
    }
    provider::save_providers(&providers).ok();
    Json(serde_json::json!({"ok": true}))
}

#[derive(Deserialize)]
pub struct SetModelRequest {
    pub model: String,
}

pub async fn handle_set_active_model(
    axum::extract::Path(provider_name): axum::extract::Path<String>,
    Json(req): Json<SetModelRequest>,
) -> Json<serde_json::Value> {
    let mut providers = provider::load_providers().unwrap_or_default();
    let p = match provider::find_provider_mut(&mut providers, &provider_name) {
        Some(p) => p,
        None => return Json(serde_json::json!({"ok": false, "error": "Provider not found"})),
    };
    p.model = req.model.clone();
    provider::save_providers(&providers).ok();
    Json(serde_json::json!({"ok": true, "model": req.model}))
}

// ── Skills CRUD ──

#[derive(Serialize)]
pub struct SkillItem {
    pub name: String,
    pub description: String,
    pub default: bool,
    pub tool_count: usize,
}

#[derive(Deserialize)]
pub struct SkillCreateRequest {
    pub name: String,
    pub description: String,
    pub instructions: String,
    pub tools: Option<Vec<crate::types::ToolDef>>,
    pub default: Option<bool>,
}

#[derive(Deserialize)]
pub struct SkillUpdateRequest {
    pub description: Option<String>,
    pub instructions: Option<String>,
    pub tools: Option<Vec<crate::types::ToolDef>>,
    pub default: Option<bool>,
}

pub async fn handle_list_skills() -> Json<Vec<SkillItem>> {
    let skills = skill_mgr::load_skills().unwrap_or_default();
    let items: Vec<SkillItem> = skills.into_iter().map(|s| SkillItem {
        name: s.name,
        description: s.description,
        default: s.default,
        tool_count: s.tools.len(),
    }).collect();
    Json(items)
}

pub async fn handle_get_skill(
    axum::extract::Path(name): axum::extract::Path<String>,
) -> Json<serde_json::Value> {
    match skill_mgr::load_skill(&name) {
        Ok(skill) => Json(serde_json::json!({
            "ok": true,
            "skill": {
                "name": skill.name,
                "description": skill.description,
                "instructions": skill.instructions,
                "tools": skill.tools,
                "default": skill.default,
            }
        })),
        Err(_) => Json(serde_json::json!({"ok": false, "error": "Skill not found"})),
    }
}

pub async fn handle_create_skill(
    Json(req): Json<SkillCreateRequest>,
) -> Json<serde_json::Value> {
    let skills = skill_mgr::load_skills().unwrap_or_default();
    if skills.iter().any(|s| s.name == req.name) {
        return Json(serde_json::json!({"ok": false, "error": "Skill already exists"}));
    }
    let is_default = req.default.unwrap_or(skills.is_empty());
    let skill = skill_mgr::Skill {
        name: req.name,
        description: req.description,
        instructions: req.instructions,
        tools: req.tools.unwrap_or_default(),
        default: is_default,
    };
    skill_mgr::save_skill(&skill).ok();
    Json(serde_json::json!({"ok": true}))
}

pub async fn handle_update_skill(
    axum::extract::Path(name): axum::extract::Path<String>,
    Json(req): Json<SkillUpdateRequest>,
) -> Json<serde_json::Value> {
    let mut skill = match skill_mgr::load_skill(&name) {
        Ok(s) => s,
        Err(_) => return Json(serde_json::json!({"ok": false, "error": "Skill not found"})),
    };
    if let Some(v) = req.description { skill.description = v; }
    if let Some(v) = req.instructions { skill.instructions = v; }
    if let Some(v) = req.tools { skill.tools = v; }
    if let Some(v) = req.default {
        let mut skills = skill_mgr::load_skills().unwrap_or_default();
        for s in skills.iter_mut() { s.default = false; }
        for s in &skills { skill_mgr::save_skill(s).ok(); }
        skill.default = v;
    }
    skill_mgr::save_skill(&skill).ok();
    Json(serde_json::json!({"ok": true}))
}

pub async fn handle_delete_skill(
    axum::extract::Path(name): axum::extract::Path<String>,
) -> Json<serde_json::Value> {
    skill_mgr::delete_skill(&name).ok();
    Json(serde_json::json!({"ok": true}))
}

pub async fn handle_set_default_skill(
    axum::extract::Path(name): axum::extract::Path<String>,
) -> Json<serde_json::Value> {
    let skills = skill_mgr::load_skills().unwrap_or_default();
    if !skills.iter().any(|s| s.name == name) {
        return Json(serde_json::json!({"ok": false, "error": "Skill not found"}));
    }
    for s in &skills {
        let mut updated = s.clone();
        updated.default = s.name == name;
        skill_mgr::save_skill(&updated).ok();
    }
    Json(serde_json::json!({"ok": true}))
}

#[derive(Deserialize)]
pub struct SkillSearchRequest {
    pub query: String,
}

pub async fn handle_search_skills(
    Json(req): Json<SkillSearchRequest>,
) -> Json<Vec<skill_mgr::SkillCatalogItem>> {
    let results = skill_mgr::search_all(&req.query).await;
    Json(results)
}

#[derive(Deserialize)]
pub struct SkillInstallByNameRequest {
    pub name: String,
}

pub async fn handle_install_skill_by_name(
    Json(req): Json<SkillInstallByNameRequest>,
) -> Json<serde_json::Value> {
    match skill_mgr::install_by_name(&req.name).await {
        Ok(skill) => Json(serde_json::json!({
            "ok": true,
            "skill": { "name": skill.name, "description": skill.description }
        })),
        Err(e) => Json(serde_json::json!({"ok": false, "error": e.to_string()})),
    }
}

#[derive(Deserialize)]
pub struct SkillImportRequest {
    pub url: String,
}

pub async fn handle_import_skill(
    Json(req): Json<SkillImportRequest>,
) -> Json<serde_json::Value> {
    match skill_mgr::import_from_url(&req.url).await {
        Ok(skill) => Json(serde_json::json!({
            "ok": true,
            "skill": {
                "name": skill.name,
                "description": skill.description,
            }
        })),
        Err(e) => Json(serde_json::json!({"ok": false, "error": e.to_string()})),
    }
}

pub async fn handle_get_active_agent(
    State(state): State<Arc<Mutex<AppState>>>,
) -> Json<serde_json::Value> {
    let state = state.lock().await;
    let name = state.current_agent.clone();
    let (instructions, skills) = if name.is_empty() || name == "None" {
        (String::new(), Vec::<String>::new())
    } else if let Ok(skill) = crate::skill::load_skill(&name) {
        (skill.instructions, vec![name.clone()])
    } else if let Ok(agent) = crate::agent::load_agent(&name) {
        let combined = crate::agent::get_agent_instructions(&name);
        (combined, agent.skills)
    } else {
        (String::new(), Vec::<String>::new())
    };
    Json(serde_json::json!({"name": name, "instructions": instructions, "skills": skills}))
}

#[derive(Deserialize)]
pub struct SetActiveAgentRequest {
    pub name: Option<String>,
}

pub async fn handle_set_active_agent(
    State(state): State<Arc<Mutex<AppState>>>,
    Json(req): Json<SetActiveAgentRequest>,
) -> Json<serde_json::Value> {
    let name = req.name.unwrap_or_default();
    let mut s = state.lock().await;
    s.current_agent = name.clone();
    Json(serde_json::json!({"status": "ok", "name": name}))
}

// ── Agent Management ──

#[derive(Serialize)]
pub struct AgentItem {
    pub name: String,
    pub description: String,
    pub skills: Vec<String>,
}

#[derive(Deserialize)]
pub struct CreateAgentRequest {
    pub name: String,
    pub description: Option<String>,
    pub skills: Option<Vec<String>>,
}

#[derive(Deserialize)]
pub struct UpdateAgentRequest {
    pub description: Option<String>,
    pub skills: Option<Vec<String>>,
}

pub async fn handle_list_agents() -> Json<Vec<AgentItem>> {
    let agents = crate::agent::load_agents();
    Json(agents.into_iter().map(|a| AgentItem {
        name: a.name,
        description: a.description,
        skills: a.skills,
    }).collect())
}

pub async fn handle_create_agent(
    Json(req): Json<CreateAgentRequest>,
) -> Json<serde_json::Value> {
    if req.name.is_empty() {
        return Json(serde_json::json!({"status": "error", "message": "Name required"}));
    }
    let agent = crate::agent::Agent {
        name: req.name.clone(),
        description: req.description.unwrap_or_default(),
        skills: req.skills.unwrap_or_default(),
    };
    match crate::agent::save_agent(&agent) {
        Ok(_) => Json(serde_json::json!({"status": "ok", "name": req.name})),
        Err(e) => Json(serde_json::json!({"status": "error", "message": e.to_string()})),
    }
}

pub async fn handle_get_agent(
    axum::extract::Path(name): axum::extract::Path<String>,
) -> Json<serde_json::Value> {
    match crate::agent::load_agent(&name) {
        Ok(agent) => Json(serde_json::json!({"name": agent.name, "description": agent.description, "skills": agent.skills})),
        Err(e) => Json(serde_json::json!({"status": "error", "message": e.to_string()})),
    }
}

pub async fn handle_update_agent(
    axum::extract::Path(name): axum::extract::Path<String>,
    Json(req): Json<UpdateAgentRequest>,
) -> Json<serde_json::Value> {
    let mut agent = match crate::agent::load_agent(&name) {
        Ok(a) => a,
        Err(e) => return Json(serde_json::json!({"status": "error", "message": e.to_string()})),
    };
    if let Some(d) = req.description {
        agent.description = d;
    }
    if let Some(s) = req.skills {
        agent.skills = s;
    }
    match crate::agent::save_agent(&agent) {
        Ok(_) => Json(serde_json::json!({"status": "ok"})),
        Err(e) => Json(serde_json::json!({"status": "error", "message": e.to_string()})),
    }
}

pub async fn handle_delete_agent(
    axum::extract::Path(name): axum::extract::Path<String>,
) -> Json<serde_json::Value> {
    match crate::agent::delete_agent(&name) {
        Ok(_) => Json(serde_json::json!({"status": "ok"})),
        Err(e) => Json(serde_json::json!({"status": "error", "message": e.to_string()})),
    }
}

pub async fn handle_get_group_chat_config(
    State(state): State<Arc<Mutex<AppState>>>,
) -> Json<Vec<String>> {
    let s = state.lock().await;
    Json(s.group_chat_agents.clone())
}

#[derive(Deserialize)]
pub struct SetGroupChatConfigRequest {
    pub agents: Vec<String>,
}

pub async fn handle_set_group_chat_config(
    State(state): State<Arc<Mutex<AppState>>>,
    Json(req): Json<SetGroupChatConfigRequest>,
) -> Json<serde_json::Value> {
    let mut s = state.lock().await;
    s.group_chat_agents = req.agents;
    Json(serde_json::json!({"status": "ok"}))
}

pub async fn handle_sessions(State(state): State<Arc<Mutex<AppState>>>) -> Json<Vec<serde_json::Value>> {
    let state = state.lock().await;
    let sessions = state.storage.list_sessions().unwrap_or_default();
    let list: Vec<serde_json::Value> = sessions
        .into_iter()
        .map(|(id, agent, created, status)| {
            let preview = state.storage.latest_checkpoint(&id).ok().flatten()
                .and_then(|(_, data)| serde_json::from_slice::<Vec<Message>>(&data).ok())
                .map(|msgs| extract_preview(&msgs, 80))
                .unwrap_or_default();
            serde_json::json!({"id": id, "agent": agent, "created": created, "status": status, "preview": preview})
        })
        .collect();
    Json(list)
}

fn extract_user_content(content: &str) -> String {
    let t = content.trim();
    if let Some(rest) = t.strip_prefix("Your task:\n\n") {
        rest.split("\n\n").next().unwrap_or("").trim().to_string()
    } else if let Some(rest) = t.strip_prefix("Original request:\n") {
        rest.trim().to_string()
    } else {
        t.to_string()
    }
}

fn extract_preview(messages: &[Message], length: usize) -> String {
    let preview = messages.iter()
        .filter(|m| m.role == "user")
        .find_map(|m| {
            let t = m.content.trim();
            if t.starts_with("Your task:\n\n") {
                t.strip_prefix("Your task:\n\n")
                    .and_then(|r| r.split("\n\n").next())
                    .map(|s| s.trim().to_string())
            } else if !t.starts_with("Original request:") {
                Some(t.to_string())
            } else {
                None
            }
        })
        .or_else(|| messages.iter().find_map(|m| {
            if m.role == "assistant" && !m.content.trim().is_empty() && m.tool_calls.is_none() {
                Some(m.content.trim().to_string())
            } else {
                None
            }
        }))
        .unwrap_or_default();
    if preview.len() > length {
        format!("{}…", &preview[..length])
    } else {
        preview
    }
}

pub async fn handle_session_messages(
    State(state): State<Arc<Mutex<AppState>>>,
    axum::extract::Path(id): axum::extract::Path<String>,
) -> Json<Vec<serde_json::Value>> {
    let state = state.lock().await;
    if let Ok(Some((_, data))) = state.storage.latest_checkpoint(&id) {
        if let Ok(messages) = serde_json::from_slice::<Vec<Message>>(&data) {
            let list: Vec<serde_json::Value> = messages.into_iter()
                .filter(|m| {
                    if m.role == "user" {
                        !m.content.trim().is_empty()
                    } else if m.role == "assistant" {
                        !m.content.trim().is_empty() && m.tool_calls.is_none()
                    } else {
                        false
                    }
                })
                .map(|m| {
                    let content = if m.role == "user" {
                        extract_user_content(&m.content)
                    } else {
                        m.content.clone()
                    };
                    serde_json::json!({"role": m.role, "content": content})
                })
                .collect();
            return Json(list);
        }
    }
    Json(Vec::new())
}

pub async fn handle_generate(
    State(state): State<Arc<Mutex<AppState>>>,
    Json(req): Json<GenerateRequest>,
) -> Json<GenerateResponse> {
    let state = state.lock().await;
    let (api_key, model, base_url, provider_name, options) = state.provider_config();
    let system_prompt = req.system_prompt.unwrap_or_else(|| "You are a helpful assistant. Complete the user's task concisely and accurately.".into());
    let mut config = AgentConfig {
        model: model.clone(),
        max_steps: state.cfg.max_steps,
        ..Default::default()
    };
    config.system_prompt = system_prompt;
    let provider = Box::new(OpenAIProvider::new(
        api_key, config.model.clone(), base_url,
        provider_name, options,
    ));
    let mut rt = AgentRuntime::new(config, provider, state.storage.clone());
    let result = rt.run(&req.prompt).await;
    let resp = match &result {
        Ok(r) => r.clone(),
        Err(e) => format!("Error: {}", e),
    };
    Json(GenerateResponse { result: resp, stats: rt.stats() })
}

pub async fn handle_chat_simple(
    State(state): State<Arc<Mutex<AppState>>>,
    Json(req): Json<ChatSimpleRequest>,
) -> Json<ChatSimpleResponse> {
    let state = state.lock().await;
    let (api_key, model, base_url, provider_name, options) = state.provider_config();
    let provider = Box::new(OpenAIProvider::new(
        api_key, model.clone(), base_url,
        provider_name, options,
    ));
    let agent_instructions = get_agent_instructions(&state.current_agent);
    let mut system: String = "You are a helpful assistant. Respond conversationally and concisely. Answer in the same language as the user.".into();
    if !agent_instructions.is_empty() {
        system = format!("[Agent Role: {}]\n\n{}", agent_instructions, system);
    }
    let mut messages = Vec::new();
    messages.push(Message::system(system));
    messages.push(Message::user(req.message));
    let response = provider.chat(&messages, &[]).await;
    match response {
        Ok(r) => {
            let text = r.content.unwrap_or_default();
            let total = r.usage.prompt_tokens + r.usage.completion_tokens;
            Json(ChatSimpleResponse {
                response: text,
                stats: serde_json::json!({"tokens": {"total": total}}),
            })
        }
        Err(e) => Json(ChatSimpleResponse {
            response: format!("Error: {}", e),
            stats: serde_json::json!({"tokens": {"total": 0}}),
        }),
    }
}

pub async fn handle_dispatch(
    State(state): State<Arc<Mutex<AppState>>>,
    Json(req): Json<DispatchRequest>,
) -> Json<DispatchResponse> {
    let (api_key, model, base_url, provider_name, options, storage);
    {
        let s = state.lock().await;
        let (ak, m, bu, pn, opts) = s.provider_config();
        api_key = ak; model = m; base_url = bu; provider_name = pn; options = opts;
        storage = s.storage.clone();
    }
    let dr = DispatchRuntime::new(api_key, model, base_url, provider_name, options, storage);
    let plan = dr.create_plan(&req.input).await.unwrap_or_default();
    let mut step_results = Vec::new();
    let mut total_tokens = 0u32;
    let mut context = String::new();
    let (_dummy_tx, dummy_rx) = tokio::sync::mpsc::channel(1);
    drop(dummy_rx);
    for step in &plan {
        match dr.execute_step(&step.description, &context, step.id, &_dummy_tx).await {
            Ok((output, stats)) => {
                let t = stats["tokens"]["total"].as_u64().unwrap_or(0) as u32;
                total_tokens += t;
                context.push_str(&format!("Step {}: {}\nOutput: {}\n\n", step.id, step.description, output));
                step_results.push(crate::dispatch::StepResult {
                    step: step.clone(), success: true, output, stats,
                });
            }
            Err(e) => {
                step_results.push(crate::dispatch::StepResult {
                    step: step.clone(), success: false, output: format!("Error: {}", e),
                    stats: serde_json::json!({}),
                });
            }
        }
    }
    let final_output = dr.compile_results(&req.input, &step_results).await
        .unwrap_or_else(|e| format!("Compilation error: {}", e));
    let total_steps = plan.len();
    let successful_steps = step_results.iter().filter(|r| r.success).count();
    Json(DispatchResponse {
        plan, step_results, final_output,
        stats: serde_json::json!({
            "total_steps": total_steps, "successful_steps": successful_steps, "total_tokens": total_tokens,
        }),
    })
}

pub fn web_js() -> String {
    let dev_path = concat!(env!("CARGO_MANIFEST_DIR"), "/src/webui/app.js");
    if let Ok(content) = std::fs::read_to_string(dev_path) {
        return content;
    }
    include_str!("webui/app.js").to_string()
}

pub async fn handle_group_chat_stream(
    State(state): State<Arc<Mutex<AppState>>>,
    Json(req): Json<serde_json::Value>,
) -> Response<Body> {
    let message = req.get("message").and_then(|m| m.as_str()).unwrap_or("").to_string();
    let agent_names: Vec<String> = if let Some(arr) = req.get("agents").and_then(|a| a.as_array()) {
        arr.iter().filter_map(|v| v.as_str().map(String::from)).collect()
    } else {
        state.lock().await.group_chat_agents.clone()
    };

    let (api_key, model, base_url, provider_name, options, _storage);
    {
        let s = state.lock().await;
        let (ak, m, bu, pn, opts) = s.provider_config();
        api_key = ak; model = m; base_url = bu; provider_name = pn; options = opts;
        _storage = s.storage.clone();
    }

    let gc = crate::group_chat::AgentGroupChat::new(
        api_key, model, base_url, provider_name, options, _storage,
    );

    let (tx, rx) = tokio::sync::mpsc::channel::<Result<Bytes, Infallible>>(64);

    tokio::spawn(async move {
        let (gc_tx, mut gc_rx) = tokio::sync::mpsc::channel::<crate::group_chat::GroupChatEvent>(64);
        let n = agent_names.clone();
        let msg = message.clone();
        tokio::spawn(async move {
            gc.run(&msg, &n, gc_tx).await;
        });

        while let Some(evt) = gc_rx.recv().await {
            let json = match &evt {
                crate::group_chat::GroupChatEvent::RouterThinking => {
                    serde_json::json!({"type": "router_thinking"})
                }
                crate::group_chat::GroupChatEvent::RouterResult { selected, reasoning } => {
                    serde_json::json!({"type": "router_result", "selected": selected, "reasoning": reasoning})
                }
                crate::group_chat::GroupChatEvent::AgentStart { agent } => {
                    serde_json::json!({"type": "agent_start", "agent": agent})
                }
                crate::group_chat::GroupChatEvent::AgentDone { agent, content } => {
                    serde_json::json!({"type": "agent_done", "agent": agent, "content": content})
                }
                crate::group_chat::GroupChatEvent::AgentToken { agent, token } => {
                    serde_json::json!({"type": "agent_token", "agent": agent, "token": token})
                }
                crate::group_chat::GroupChatEvent::Error { agent, message } => {
                    serde_json::json!({"type": "error", "agent": agent, "message": message})
                }
                crate::group_chat::GroupChatEvent::DoneAll => {
                    serde_json::json!({"type": "done_all"})
                }
            };
            let data = format!("{}\n", serde_json::to_string(&json).unwrap_or_default());
            tx.send(Ok(Bytes::from(data))).await.ok();
        }
    });

    let stream = tokio_stream::wrappers::ReceiverStream::new(rx);
    Response::builder()
        .header("Content-Type", "text/event-stream")
        .body(Body::from_stream(stream))
        .unwrap()
}

pub async fn handle_app_js() -> (axum::http::header::HeaderMap, String) {
    let mut headers = axum::http::header::HeaderMap::new();
    headers.insert(
        axum::http::header::CONTENT_TYPE,
        axum::http::header::HeaderValue::from_static("application/javascript; charset=utf-8"),
    );
    (headers, web_js())
}

pub async fn handle_dispatch_stream(
    State(state): State<Arc<Mutex<AppState>>>,
    Json(req): Json<DispatchRequest>,
) -> Response<Body> {
    let (api_key, model, base_url, provider_name, options, storage, agent_instructions);
    {
        let s = state.lock().await;
        let (ak, m, bu, pn, opts) = s.provider_config();
        api_key = ak; model = m; base_url = bu; provider_name = pn; options = opts;
        storage = s.storage.clone();
        agent_instructions = if s.current_agent.is_empty() || s.current_agent == "None" {
            String::new()
        } else {
            crate::skill::load_skill(&s.current_agent).ok().map(|sk| sk.instructions).unwrap_or_default()
        };
    }
    let input = req.input.clone();

    let (tx, rx) = tokio::sync::mpsc::channel::<Result<Bytes, Infallible>>(64);

    tokio::spawn(async move {
        let dr = DispatchRuntime::new(api_key, model, base_url, provider_name, options, storage).with_agent(&agent_instructions);
        let (dispatch_tx, mut dispatch_rx) = tokio::sync::mpsc::channel::<crate::dispatch::DispatchStreamEvent>(64);

        tokio::spawn(async move {
            dr.run_streamed(&input, dispatch_tx).await.ok();
        });

        while let Some(evt) = dispatch_rx.recv().await {
            let json = match evt {
                crate::dispatch::DispatchStreamEvent::Plan { steps } => {
                    serde_json::json!({"type": "plan", "steps": steps})
                }
                crate::dispatch::DispatchStreamEvent::StepStart { step } => {
                    serde_json::json!({"type": "step_start", "step": step})
                }
                crate::dispatch::DispatchStreamEvent::Thinking { step_id, message } => {
                    serde_json::json!({"type": "thinking", "step_id": step_id, "message": message})
                }
                crate::dispatch::DispatchStreamEvent::StepResult(sr) => {
                    serde_json::json!({"type": "step_result", "result": sr})
                }
                crate::dispatch::DispatchStreamEvent::Final { output, preview_html } => {
                    serde_json::json!({"type": "final", "output": output, "content": output, "preview_html": preview_html})
                }
                crate::dispatch::DispatchStreamEvent::Error { message } => {
                    serde_json::json!({"type": "error", "message": message})
                }
            };
            let mut line = serde_json::to_string(&json).unwrap_or_default();
            line.push('\n');
            if tx.send(Ok(Bytes::from(line))).await.is_err() { break; }
        }
    });

    let stream = ReceiverStream::new(rx);
    Response::builder()
        .header("Content-Type", "application/x-ndjson")
        .body(Body::from_stream(stream))
        .unwrap()
}

// ── Projects ──

pub async fn handle_list_projects(State(state): State<Arc<Mutex<AppState>>>) -> Json<Vec<crate::projects::ProjectMeta>> {
    let dir = state.lock().await.agios_dir.clone();
    Json(crate::projects::list_projects(&dir))
}

#[derive(Deserialize)]
pub struct CreateProjectRequest {
    pub name: String,
    pub description: String,
}

pub async fn handle_create_project(
    State(state): State<Arc<Mutex<AppState>>>,
    Json(req): Json<CreateProjectRequest>,
) -> Json<serde_json::Value> {
    let dir = state.lock().await.agios_dir.clone();
    match crate::projects::create_project(&dir, &req.name, &req.description) {
        Ok(p) => Json(serde_json::json!({"ok": true, "project": p})),
        Err(e) => Json(serde_json::json!({"ok": false, "error": e})),
    }
}

pub async fn handle_delete_project(
    State(state): State<Arc<Mutex<AppState>>>,
    axum::extract::Path(name): axum::extract::Path<String>,
) -> Json<serde_json::Value> {
    let dir = state.lock().await.agios_dir.clone();
    match crate::projects::delete_project(&dir, &name) {
        Ok(()) => Json(serde_json::json!({"ok": true})),
        Err(e) => Json(serde_json::json!({"ok": false, "error": e})),
    }
}

pub async fn handle_list_project_files(
    State(state): State<Arc<Mutex<AppState>>>,
    axum::extract::Path(project): axum::extract::Path<String>,
) -> Json<serde_json::Value> {
    let dir = state.lock().await.agios_dir.clone();
    match crate::projects::list_files(&dir, &project) {
        Ok(files) => Json(serde_json::json!({"ok": true, "files": files})),
        Err(e) => Json(serde_json::json!({"ok": false, "error": e})),
    }
}

#[derive(Deserialize)]
pub struct CreateFileRequest {
    pub name: String,
    pub content: String,
    pub summary: Option<String>,
}

pub async fn handle_create_file(
    State(state): State<Arc<Mutex<AppState>>>,
    axum::extract::Path(project): axum::extract::Path<String>,
    Json(req): Json<CreateFileRequest>,
) -> Json<serde_json::Value> {
    let dir = state.lock().await.agios_dir.clone();
    match crate::projects::create_file(&dir, &project, &req.name, &req.content, req.summary.as_deref().unwrap_or("")) {
        Ok(f) => Json(serde_json::json!({"ok": true, "file": f})),
        Err(e) => Json(serde_json::json!({"ok": false, "error": e})),
    }
}

#[derive(Deserialize)]
pub struct SaveVersionRequest {
    pub name: String,
    pub content: String,
    pub summary: Option<String>,
}

pub async fn handle_save_version(
    State(state): State<Arc<Mutex<AppState>>>,
    axum::extract::Path((project, fname)): axum::extract::Path<(String, String)>,
    Json(req): Json<SaveVersionRequest>,
) -> Json<serde_json::Value> {
    let dir = state.lock().await.agios_dir.clone();
    match crate::projects::save_version(&dir, &project, &fname, &req.content, req.summary.as_deref().unwrap_or("")) {
        Ok(v) => Json(serde_json::json!({"ok": true, "version": v})),
        Err(e) => Json(serde_json::json!({"ok": false, "error": e})),
    }
}

pub async fn handle_get_version(
    State(state): State<Arc<Mutex<AppState>>>,
    axum::extract::Path((project, fname, version)): axum::extract::Path<(String, String, u32)>,
) -> Json<serde_json::Value> {
    let dir = state.lock().await.agios_dir.clone();
    match crate::projects::get_version_content(&dir, &project, &fname, version) {
        Ok(content) => Json(serde_json::json!({"ok": true, "content": content})),
        Err(e) => Json(serde_json::json!({"ok": false, "error": e})),
    }
}

// ── Artifacts ──

pub async fn handle_list_artifacts(State(state): State<Arc<Mutex<AppState>>>) -> Json<Vec<crate::artifacts::ArtifactMeta>> {
    let dir = state.lock().await.agios_dir.clone();
    Json(crate::artifacts::list(&dir))
}

#[derive(Deserialize)]
pub struct CreateArtifactRequest {
    pub name: Option<String>,
    pub session_id: Option<String>,
    pub content: String,
}

pub async fn handle_create_artifact(
    State(state): State<Arc<Mutex<AppState>>>,
    Json(req): Json<CreateArtifactRequest>,
) -> Json<serde_json::Value> {
    let dir = state.lock().await.agios_dir.clone();
    let name = req.name.unwrap_or_else(|| format!("Artifact-{}", chrono::Utc::now().format("%H%M%S")));
    match crate::artifacts::create(&dir, &name, req.session_id.as_deref(), &req.content) {
        Ok(a) => Json(serde_json::json!({"ok": true, "artifact": a})),
        Err(e) => Json(serde_json::json!({"ok": false, "error": e})),
    }
}

#[derive(Deserialize)]
pub struct RenameArtifactRequest {
    pub name: String,
}

pub async fn handle_rename_artifact(
    State(state): State<Arc<Mutex<AppState>>>,
    axum::extract::Path(id): axum::extract::Path<String>,
    Json(req): Json<RenameArtifactRequest>,
) -> Json<serde_json::Value> {
    let dir = state.lock().await.agios_dir.clone();
    match crate::artifacts::update(&dir, &id, &req.name) {
        Ok(a) => Json(serde_json::json!({"ok": true, "artifact": a})),
        Err(e) => Json(serde_json::json!({"ok": false, "error": e})),
    }
}

pub async fn handle_delete_artifact(
    State(state): State<Arc<Mutex<AppState>>>,
    axum::extract::Path(id): axum::extract::Path<String>,
) -> Json<serde_json::Value> {
    let dir = state.lock().await.agios_dir.clone();
    match crate::artifacts::delete(&dir, &id) {
        Ok(()) => Json(serde_json::json!({"ok": true})),
        Err(e) => Json(serde_json::json!({"ok": false, "error": e})),
    }
}

pub async fn handle_get_artifact_content(
    State(state): State<Arc<Mutex<AppState>>>,
    axum::extract::Path(id): axum::extract::Path<String>,
) -> Json<serde_json::Value> {
    let dir = state.lock().await.agios_dir.clone();
    match crate::artifacts::get_latest_content(&dir, &id) {
        Ok(content) => Json(serde_json::json!({"ok": true, "content": content})),
        Err(e) => Json(serde_json::json!({"ok": false, "error": e})),
    }
}

#[derive(Deserialize)]
pub struct ArtifactSaveVersionRequest {
    pub content: String,
    pub summary: Option<String>,
}

pub async fn handle_artifact_save_version(
    State(state): State<Arc<Mutex<AppState>>>,
    axum::extract::Path(id): axum::extract::Path<String>,
    Json(req): Json<ArtifactSaveVersionRequest>,
) -> Json<serde_json::Value> {
    let dir = state.lock().await.agios_dir.clone();
    match crate::artifacts::save_version(&dir, &id, &req.content, req.summary.as_deref().unwrap_or("")) {
        Ok(a) => Json(serde_json::json!({"ok": true, "artifact": a})),
        Err(e) => Json(serde_json::json!({"ok": false, "error": e})),
    }
}

pub async fn handle_get_artifact_version(
    State(state): State<Arc<Mutex<AppState>>>,
    axum::extract::Path((id, version)): axum::extract::Path<(String, u32)>,
) -> Json<serde_json::Value> {
    let dir = state.lock().await.agios_dir.clone();
    match crate::artifacts::get_version_content(&dir, &id, version) {
        Ok(content) => Json(serde_json::json!({"ok": true, "content": content})),
        Err(e) => Json(serde_json::json!({"ok": false, "error": e})),
    }
}

// ── Universal GitHub / Supabase ──

pub async fn handle_get_project(
    State(state): State<Arc<Mutex<AppState>>>,
    axum::extract::Path(name): axum::extract::Path<String>,
) -> Json<serde_json::Value> {
    let dir = state.lock().await.agios_dir.clone();
    match crate::projects::get_project(&dir, &name) {
        Ok(p) => Json(serde_json::json!({"ok": true, "project": p})),
        Err(e) => Json(serde_json::json!({"ok": false, "error": e})),
    }
}

// ── GitHub (Universal) ──

pub async fn handle_get_github(State(state): State<Arc<Mutex<AppState>>>) -> Json<serde_json::Value> {
    let dir = state.lock().await.agios_dir.clone();
    let config = crate::projects::get_github_config(&dir);
    Json(serde_json::json!({"ok": true, "config": config}))
}

#[derive(Deserialize)]
pub struct SetGitHubRequest {
    pub token: String,
    pub default_repo: Option<String>,
    pub default_branch: Option<String>,
    pub client_id: Option<String>,
    #[serde(default)]
    pub client_secret: Option<String>,
}

pub async fn handle_set_github(
    State(state): State<Arc<Mutex<AppState>>>,
    Json(req): Json<SetGitHubRequest>,
) -> Json<serde_json::Value> {
    let dir = state.lock().await.agios_dir.clone();
    let config = crate::projects::set_github_config(&dir, &req.token, req.default_repo.as_deref().unwrap_or(""), req.default_branch.as_deref().unwrap_or("main"), req.client_id.as_deref().unwrap_or(""), req.client_secret.as_deref().unwrap_or(""));
    Json(serde_json::json!({"ok": true, "config": config}))
}

#[derive(Deserialize)]
pub struct CreateRepoRequest {
    pub name: String,
}

pub async fn handle_github_create_repo(
    State(state): State<Arc<Mutex<AppState>>>,
    Json(req): Json<CreateRepoRequest>,
) -> Json<serde_json::Value> {
    let dir = state.lock().await.agios_dir.clone();
    let config = crate::projects::get_github_config(&dir);
    if config.token.is_empty() {
        return Json(serde_json::json!({"ok": false, "error": "GitHub token not configured"}));
    }
    match crate::projects::github_create_repo(&config.token, &req.name).await {
        Ok(msg) => Json(serde_json::json!({"ok": true, "message": msg})),
        Err(e) => Json(serde_json::json!({"ok": false, "error": e})),
    }
}

// ── GitHub OAuth Device Flow ──

#[derive(Deserialize)]
pub struct OAuthStartRequest {
    pub client_id: String,
}

pub async fn handle_github_oauth_start(
    Json(req): Json<OAuthStartRequest>,
) -> Json<serde_json::Value> {
    match crate::projects::github_device_flow_start(&req.client_id).await {
        Ok(flow) => Json(serde_json::json!({"ok": true, "device_code": flow.device_code, "user_code": flow.user_code, "verification_uri": flow.verification_uri, "interval": flow.interval})),
        Err(e) => Json(serde_json::json!({"ok": false, "error": e})),
    }
}

#[derive(Deserialize)]
pub struct OAuthPollRequest {
    pub client_id: String,
    pub device_code: String,
}

pub async fn handle_github_oauth_poll(
    State(state): State<Arc<Mutex<AppState>>>,
    Json(req): Json<OAuthPollRequest>,
) -> Json<serde_json::Value> {
    match crate::projects::github_device_flow_poll(&req.client_id, &req.device_code).await {
        Ok(token) => {
            let dir = state.lock().await.agios_dir.clone();
            let config = crate::projects::get_github_config(&dir);
            crate::projects::set_github_config(&dir, &token, &config.default_repo, &config.default_branch, &req.client_id, &config.client_secret);
            Json(serde_json::json!({"ok": true, "token": token}))
        }
        Err(e) => Json(serde_json::json!({"ok": false, "error": e})),
    }
}

#[derive(Deserialize)]
pub struct OAuthCallbackQuery {
    pub code: String,
    pub state: Option<String>,
}

pub async fn handle_github_oauth_callback(
    State(state): State<Arc<Mutex<AppState>>>,
    Query(query): Query<OAuthCallbackQuery>,
) -> Result<Redirect, (axum::http::StatusCode, String)> {
    let dir = state.lock().await.agios_dir.clone();
    let config = crate::projects::get_github_config(&dir);

    if config.client_id.is_empty() || config.client_secret.is_empty() {
        return Err((axum::http::StatusCode::BAD_REQUEST, "GitHub OAuth not configured".into()));
    }

    match crate::projects::github_web_flow_exchange_code(&config.client_id, &config.client_secret, &query.code).await {
        Ok(token) => {
            crate::projects::set_github_config(&dir, &token, &config.default_repo, &config.default_branch, &config.client_id, &config.client_secret);
            Ok(Redirect::to("/"))
        }
        Err(e) => Err((axum::http::StatusCode::BAD_REQUEST, e)),
    }
}

#[derive(Deserialize)]
pub struct GitHubPushPullRequest {
    pub repo: String,
    pub branch: Option<String>,
    pub file: String,
    pub project: Option<String>,
    pub content: Option<String>,
    pub summary: Option<String>,
}

pub async fn handle_github_push(
    State(state): State<Arc<Mutex<AppState>>>,
    Json(req): Json<GitHubPushPullRequest>,
) -> Json<serde_json::Value> {
    let dir = state.lock().await.agios_dir.clone();
    let config = crate::projects::get_github_config(&dir);
    if config.token.is_empty() {
        return Json(serde_json::json!({"ok": false, "error": "GitHub token not configured"}));
    }
    let repo = if req.repo.is_empty() { config.default_repo.clone() } else { req.repo.clone() };
    let branch = req.branch.unwrap_or_else(|| config.default_branch.clone());
    if repo.is_empty() {
        return Json(serde_json::json!({"ok": false, "error": "No repo specified"}));
    }

    let content = if let Some(c) = &req.content {
        c.clone()
    } else if let Some(project) = &req.project {
        crate::projects::get_latest_version_content(&dir, project, &req.file).unwrap_or_default()
    } else {
        return Json(serde_json::json!({"ok": false, "error": "No content or project specified"}));
    };

    match crate::projects::github_push_file(&config.token, &repo, &branch, &req.file, &content).await {
        Ok(msg) => Json(serde_json::json!({"ok": true, "message": msg})),
        Err(e) => Json(serde_json::json!({"ok": false, "error": e})),
    }
}

pub async fn handle_github_pull(
    State(state): State<Arc<Mutex<AppState>>>,
    Json(req): Json<GitHubPushPullRequest>,
) -> Json<serde_json::Value> {
    let dir = state.lock().await.agios_dir.clone();
    let config = crate::projects::get_github_config(&dir);
    if config.token.is_empty() {
        return Json(serde_json::json!({"ok": false, "error": "GitHub token not configured"}));
    }
    let repo = if req.repo.is_empty() { config.default_repo.clone() } else { req.repo.clone() };
    let branch = req.branch.unwrap_or_else(|| config.default_branch.clone());
    if repo.is_empty() {
        return Json(serde_json::json!({"ok": false, "error": "No repo specified"}));
    }

    match crate::projects::github_pull_file(&config.token, &repo, &branch, &req.file).await {
        Ok(content) => {
            // Save to project if specified
            if let Some(project) = &req.project {
                let dir = state.lock().await.agios_dir.clone();
                let summary = req.summary.as_deref().unwrap_or("pulled from GitHub");
                match crate::projects::save_version(&dir, project, &req.file, &content, summary) {
                    Ok(v) => Json(serde_json::json!({"ok": true, "content": content, "version": v})),
                    Err(e) => Json(serde_json::json!({"ok": true, "content": content, "save_error": e})),
                }
            } else {
                Json(serde_json::json!({"ok": true, "content": content}))
            }
        }
        Err(e) => Json(serde_json::json!({"ok": false, "error": e})),
    }
}

// ── Supabase (Universal) ──

pub async fn handle_get_supabase(State(state): State<Arc<Mutex<AppState>>>) -> Json<serde_json::Value> {
    let dir = state.lock().await.agios_dir.clone();
    let config = crate::projects::get_supabase_config(&dir);
    Json(serde_json::json!({"ok": true, "config": config}))
}

#[derive(Deserialize)]
pub struct SupabaseConfigRequest {
    pub url: String,
    pub anon_key: String,
    pub service_key: Option<String>,
    #[serde(default)]
    pub client_id: Option<String>,
    #[serde(default)]
    pub client_secret: Option<String>,
}

pub async fn handle_set_supabase(
    State(state): State<Arc<Mutex<AppState>>>,
    Json(req): Json<SupabaseConfigRequest>,
) -> Json<serde_json::Value> {
    let dir = state.lock().await.agios_dir.clone();
    let config = crate::projects::set_supabase_config(&dir, &req.url, &req.anon_key, req.service_key.as_deref().unwrap_or(""), req.client_id.as_deref().unwrap_or(""), req.client_secret.as_deref().unwrap_or(""), "");
    Json(serde_json::json!({"ok": true, "config": config}))
}

pub async fn handle_supabase_setup_table(State(state): State<Arc<Mutex<AppState>>>) -> Json<serde_json::Value> {
    let dir = state.lock().await.agios_dir.clone();
    let config = crate::projects::get_supabase_config(&dir);
    match crate::projects::supabase_setup_table(&config).await {
        Ok(msg) => Json(serde_json::json!({"ok": true, "message": msg})),
        Err(e) => Json(serde_json::json!({"ok": false, "error": e})),
    }
}

pub async fn handle_supabase_sync_up(State(state): State<Arc<Mutex<AppState>>>) -> Json<serde_json::Value> {
    let dir = state.lock().await.agios_dir.clone();
    match crate::projects::supabase_sync_up(&dir).await {
        Ok(msg) => Json(serde_json::json!({"ok": true, "message": msg})),
        Err(e) => Json(serde_json::json!({"ok": false, "error": e})),
    }
}

pub async fn handle_supabase_sync_down(State(state): State<Arc<Mutex<AppState>>>) -> Json<serde_json::Value> {
    let dir = state.lock().await.agios_dir.clone();
    match crate::projects::supabase_sync_down(&dir).await {
        Ok(msg) => Json(serde_json::json!({"ok": true, "message": msg})),
        Err(e) => Json(serde_json::json!({"ok": false, "error": e})),
    }
}

#[derive(Deserialize)]
pub struct SupabaseOAuthCallbackQuery {
    pub code: String,
    pub state: Option<String>,
}

pub async fn handle_supabase_oauth_callback(
    State(state): State<Arc<Mutex<AppState>>>,
    Query(query): Query<SupabaseOAuthCallbackQuery>,
) -> Result<Redirect, (axum::http::StatusCode, String)> {
    let dir = state.lock().await.agios_dir.clone();
    let config = crate::projects::get_supabase_config(&dir);

    if config.client_id.is_empty() || config.client_secret.is_empty() {
        return Err((axum::http::StatusCode::BAD_REQUEST, "Supabase OAuth not configured".into()));
    }

    let redirect_uri = format!("http://localhost:9090/api/supabase/oauth/callback");
    match crate::projects::supabase_oauth_exchange_code(&config.client_id, &config.client_secret, &query.code, &redirect_uri).await {
        Ok((token, _refresh)) => {
            // Fetch the first project's API keys to auto-configure
            match crate::projects::supabase_mgmt_list_projects(&token).await {
                Ok(projects) => {
                    if let Some(project) = projects.first() {
                        let ref_str = project["ref"].as_str().unwrap_or("");
                        let url = format!("https://{}.supabase.co", ref_str);
                        // Try to fetch API keys
                        match crate::projects::supabase_mgmt_get_api_keys(&token, ref_str).await {
                            Ok(keys) => {
                                let anon_key = keys.iter()
                                    .find(|k| k["name"].as_str() == Some("anon"))
                                    .and_then(|k| k["api_key"].as_str())
                                    .unwrap_or("");
                                let svc_key = keys.iter()
                                    .find(|k| k["name"].as_str() == Some("service_role"))
                                    .and_then(|k| k["api_key"].as_str())
                                    .unwrap_or("");
                                crate::projects::set_supabase_config(&dir, &url, anon_key, svc_key, &config.client_id, &config.client_secret, &token);
                            }
                            Err(e) => {
                                tracing::warn!("Supabase API key fetch failed: {}", e);
                                // Store the mgmt token so setup-table can use the database/query endpoint
                                crate::projects::set_supabase_config(&dir, &url, &config.anon_key, &config.service_key, &config.client_id, &config.client_secret, &token);
                            }
                        }
                    } else {
                        return Err((axum::http::StatusCode::BAD_REQUEST, "No Supabase projects found".into()));
                    }
                }
                Err(e) => {
                    return Err((axum::http::StatusCode::BAD_REQUEST, format!("Failed to list projects: {}", e)));
                }
            }
            Ok(Redirect::to("/"))
        }
        Err(e) => Err((axum::http::StatusCode::BAD_REQUEST, e)),
    }
}

pub async fn run_web(cfg: WebConfig) -> Result<()> {
    let agios_dir = crate::cli::find_agios_dir();
    let storage = Arc::new(Storage::new(&agios_dir)?);

    let default_agent = crate::skill::get_default_skill_name(&agios_dir);
    let group_chat_agents: Vec<String> = crate::agent::load_agents().iter().map(|a| a.name.clone()).take(5).collect();
let state = Arc::new(Mutex::new(AppState { cfg: cfg.clone(), storage, current_provider: None, wechat_channel: None, agios_dir: agios_dir.clone(), current_agent: default_agent, group_chat_agents }));

    // Optionally start WeChat ClawBot channel
    if cfg.wechat {
        println!("📱 Starting WeChat ClawBot channel...");
        let ch = crate::wechat::WeChatChannel::new(state.clone(), &agios_dir);
        {
            let mut guard = state.lock().await;
            guard.wechat_channel = Some(ch);
        }
        // Trigger initial QR fetch (skip if already connected from saved creds)
        {
            let guard = state.lock().await;
            if let Some(ref ch) = guard.wechat_channel {
                let qr = ch.qr_data.lock().await;
                if !qr.connected {
                    drop(qr);
                    ch.get_qrcode().await.ok();
                }
            }
        }
        // Start background QR polling
        let poll_state = state.clone();
        tokio::spawn(async move {
            crate::wechat::trigger_qr_poll(poll_state).await;
        });
        println!("   WeChat ClawBot: /api/wechat/* (scan QR to bind)");
    }

    let cors = CorsLayer::new()
        .allow_origin("*".parse::<HeaderValue>().unwrap())
        .allow_methods([Method::GET, Method::POST, Method::PUT, Method::DELETE])
        .allow_headers([axum::http::header::CONTENT_TYPE]);

    let mut routes = Router::new()
        .route("/", get(handle_root))
        .route("/api/health", get(handle_health))
        .route("/app.js", get(handle_app_js))
        .route("/api/chat", post(handle_chat))
        .route("/api/chat/simple", post(handle_chat_simple))
        .route("/api/generate", post(handle_generate))
        .route("/api/dispatch", post(handle_dispatch))
        .route("/api/dispatch/stream", post(handle_dispatch_stream))
        .route("/api/agents/groupchat", post(handle_group_chat_stream))
        .route("/api/status", get(handle_status))
        .route("/api/providers", get(handle_providers))
        .route("/api/provider", post(handle_switch_provider))
        .route("/api/providers", post(handle_create_provider))
        .route("/api/providers/:name", put(handle_update_provider))
        .route("/api/providers/:name", delete(handle_delete_provider))
        .route("/api/providers/:name/models", post(handle_add_model))
        .route("/api/providers/:name/models/remove", post(handle_remove_model))
        .route("/api/providers/:name/models/activate", post(handle_set_active_model))
        .route("/api/skills", get(handle_list_skills))
        .route("/api/skills", post(handle_create_skill))
        .route("/api/skills/:name", get(handle_get_skill))
        .route("/api/skills/:name", put(handle_update_skill))
        .route("/api/skills/:name", delete(handle_delete_skill))
        .route("/api/skills/:name/default", post(handle_set_default_skill))
        .route("/api/skills/search", post(handle_search_skills))
        .route("/api/skills/install", post(handle_install_skill_by_name))
        .route("/api/skills/import", post(handle_import_skill))
        .route("/api/sessions", get(handle_sessions))
        .route("/api/sessions/:id", get(handle_session_messages))
        .route("/api/projects", get(handle_list_projects))
        .route("/api/projects", post(handle_create_project))
        .route("/api/projects/:name", delete(handle_delete_project))
        .route("/api/projects/:name/files", get(handle_list_project_files))
        .route("/api/projects/:name/files", post(handle_create_file))
        .route("/api/projects/:name/files/:fname/versions", post(handle_save_version))
        .route("/api/projects/:name/files/:fname/versions/:version", get(handle_get_version))
        .route("/api/projects/:name", get(handle_get_project))
        .route("/api/github/config", get(handle_get_github))
        .route("/api/github/config", post(handle_set_github))
        .route("/api/github/oauth/start", post(handle_github_oauth_start))
        .route("/api/github/oauth/poll", post(handle_github_oauth_poll))
        .route("/api/github/oauth/callback", get(handle_github_oauth_callback))
        .route("/api/github/create-repo", post(handle_github_create_repo))
        .route("/api/github/push", post(handle_github_push))
        .route("/api/github/pull", post(handle_github_pull))
        .route("/api/agent/active", get(handle_get_active_agent))
        .route("/api/agent/active", post(handle_set_active_agent))
        .route("/api/agents", get(handle_list_agents))
        .route("/api/agents", post(handle_create_agent))
        .route("/api/agents/:name", get(handle_get_agent))
        .route("/api/agents/:name", put(handle_update_agent))
        .route("/api/agents/:name", delete(handle_delete_agent))
        .route("/api/agents/groupchat/config", get(handle_get_group_chat_config))
        .route("/api/agents/groupchat/config", post(handle_set_group_chat_config))
        .route("/api/supabase/config", get(handle_get_supabase))
        .route("/api/supabase/config", post(handle_set_supabase))
        .route("/api/supabase/setup-table", post(handle_supabase_setup_table))
        .route("/api/supabase/sync/up", post(handle_supabase_sync_up))
        .route("/api/supabase/sync/down", post(handle_supabase_sync_down))
        .route("/api/supabase/oauth/callback", get(handle_supabase_oauth_callback))
        .route("/api/artifacts", get(handle_list_artifacts))
        .route("/api/artifacts", post(handle_create_artifact))
        .route("/api/artifacts/:id", put(handle_rename_artifact))
        .route("/api/artifacts/:id", delete(handle_delete_artifact))
        .route("/api/artifacts/:id/content", get(handle_get_artifact_content))
        .route("/api/artifacts/:id/versions", post(handle_artifact_save_version))
        .route("/api/artifacts/:id/versions/:version", get(handle_get_artifact_version));

    if cfg.wechat {
        println!("   WeChat: /api/wechat/* (QR scan mode)");
        routes = routes
            .route("/api/wechat/qr", get(crate::wechat::get_qr))
            .route("/api/wechat/status", get(crate::wechat::get_status))
            .route("/api/wechat/chat", post(crate::wechat::handle_wechat_message))
            .route("/api/wechat/disconnect", post(crate::wechat::handle_disconnect))
            .route("/api/wechat/refresh-qr", post(crate::wechat::handle_refresh_qr));
    }

    if !cfg.wechat_token.is_empty() {
        println!("   WeChat (Official Account): /wechat (token: {})", cfg.wechat_token);
        routes = routes.route("/wechat", get(crate::wechat::handle_verify_oa))
                       .route("/wechat", post(crate::wechat::handle_message_oa));
    }

    routes = routes.layer(cors);
    let app = routes.with_state(state);

    let addr = format!("0.0.0.0:{}", cfg.port);
    println!("🌐 AGIOS Web UI: http://localhost:{}", cfg.port);
    println!("   Provider: {} | Model: {} | API: {}", cfg.provider_name, cfg.model, cfg.base_url);
    println!("   API: chat, generate, dispatch, dispatch/stream, providers, skills, sessions\n");

    let listener = tokio::net::TcpListener::bind(&addr).await?;
    axum::serve(listener, app).await?;
    Ok(())
}
