use std::sync::Arc;

use anyhow::Result;
use axum::body::{Body, Bytes};
use axum::extract::State;
use axum::http::{HeaderValue, Method};
use axum::response::Html;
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

pub async fn handle_chat(
    State(state): State<Arc<Mutex<AppState>>>,
    Json(req): Json<ChatRequest>,
) -> Json<ChatResponse> {
    let state = state.lock().await;
    let (api_key, model, base_url, provider_name, options) = state.provider_config();
    let config = AgentConfig {
        model: model.clone(),
        max_steps: state.cfg.max_steps,
        ..Default::default()
    };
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
    let system: String = "You are a helpful assistant. Respond conversationally and concisely. Answer in the same language as the user.".into();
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

pub fn web_js() -> &'static str {
    include_str!("webui/app.js")
}

pub async fn handle_app_js() -> (axum::http::header::HeaderMap, &'static str) {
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
    let (api_key, model, base_url, provider_name, options, storage);
    {
        let s = state.lock().await;
        let (ak, m, bu, pn, opts) = s.provider_config();
        api_key = ak; model = m; base_url = bu; provider_name = pn; options = opts;
        storage = s.storage.clone();
    }
    let input = req.input.clone();

    let (tx, rx) = tokio::sync::mpsc::channel::<Result<Bytes, Infallible>>(64);

    tokio::spawn(async move {
        let dr = DispatchRuntime::new(api_key, model, base_url, provider_name, options, storage);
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
                crate::dispatch::DispatchStreamEvent::Final { output } => {
                    serde_json::json!({"type": "final", "output": output, "content": output})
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

pub async fn run_web(cfg: WebConfig) -> Result<()> {
    let agios_dir = crate::cli::find_agios_dir();
    let storage = Arc::new(Storage::new(&agios_dir)?);

    // Optionally start WeChat channel
    let wechat_channel = if cfg.wechat {
        println!("📱 Starting WeChat gateway...");
        let mut ch = crate::wechat::WeChatChannel::new(cfg.port)?;
        ch.setup_deps().await?;
        ch.start().await?;
        Some(ch)
    } else {
        None
    };

    let state = Arc::new(Mutex::new(AppState { cfg: cfg.clone(), storage, current_provider: None, wechat_channel }));

    let cors = CorsLayer::new()
        .allow_origin("*".parse::<HeaderValue>().unwrap())
        .allow_methods([Method::GET, Method::POST, Method::PUT, Method::DELETE])
        .allow_headers([axum::http::header::CONTENT_TYPE]);

    let mut routes = Router::new()
        .route("/", get(handle_root))
        .route("/app.js", get(handle_app_js))
        .route("/api/chat", post(handle_chat))
        .route("/api/chat/simple", post(handle_chat_simple))
        .route("/api/generate", post(handle_generate))
        .route("/api/dispatch", post(handle_dispatch))
        .route("/api/dispatch/stream", post(handle_dispatch_stream))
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
        .route("/api/sessions/:id", get(handle_session_messages));

    if cfg.wechat {
        println!("   WeChat: /api/wechat/* (QR scan mode)");
        routes = routes
            .route("/api/wechat/qr", get(crate::wechat::get_qr))
            .route("/api/wechat/status", get(crate::wechat::get_status))
            .route("/api/wechat/message", post(crate::wechat::handle_wechat_message));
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
