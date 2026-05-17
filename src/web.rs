use std::sync::Arc;

use anyhow::Result;
use axum::body::{Body, Bytes};
use axum::extract::State;
use axum::http::{HeaderValue, Method};
use axum::response::Html;
use axum::response::Response;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use std::convert::Infallible;
use tokio::sync::Mutex;
use tokio_stream::wrappers::ReceiverStream;
use tower_http::cors::CorsLayer;

use crate::dispatch::DispatchRuntime;
use crate::llm::OpenAIProvider;
use crate::provider::{self, ProviderConfig, ProviderOptions};
use crate::runtime::AgentRuntime;
use crate::storage::Storage;
use crate::llm::LLMProvider;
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
}

pub struct AppState {
    pub cfg: WebConfig,
    pub storage: Arc<Storage>,
    pub current_provider: Option<ProviderConfig>,
}

impl AppState {
    fn provider_config(&self) -> (String, String, String, String, ProviderOptions) {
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

pub async fn handle_sessions(State(state): State<Arc<Mutex<AppState>>>) -> Json<Vec<serde_json::Value>> {
    let state = state.lock().await;
    let sessions = state.storage.list_sessions().unwrap_or_default();
    let list: Vec<serde_json::Value> = sessions
        .into_iter()
        .map(|(id, agent, created, status)| {
            let preview = state.storage.latest_checkpoint(&id).ok().flatten().and_then(|(_, data)| {
                serde_json::from_slice::<Vec<Message>>(&data).ok().and_then(|msgs| {
                    msgs.iter()
                        .filter(|m| m.role == "user")
                        .find(|m| {
                            let t = m.content.trim();
                            !t.starts_with("Your task:") && !t.starts_with("Original request:")
                        })
                        .or_else(|| msgs.iter().find(|m| m.role == "user"))
                        .map(|m| {
                            let t = m.content.trim()
                                .trim_start_matches("Your task:\n\n")
                                .trim_start_matches("Original request:\n")
                                .split("\n\nPrevious steps")
                                .next()
                                .unwrap_or("")
                                .trim();
                            if t.len() > 80 { format!("{}…", &t[..80]) } else { t.to_string() }
                        })
                })
            }).unwrap_or_default();
            serde_json::json!({"id": id, "agent": agent, "created": created, "status": status, "preview": preview})
        })
        .collect();
    Json(list)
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
                        let t = m.content.trim();
                        !t.starts_with("Your task:") && !t.starts_with("Original request:")
                    } else if m.role == "assistant" {
                        !m.content.trim().is_empty() && m.tool_calls.is_none()
                    } else {
                        false
                    }
                })
                .map(|m| serde_json::json!({"role": m.role, "content": m.content}))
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
    for step in &plan {
        match dr.execute_step(&step.description, &context).await {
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
    let state = Arc::new(Mutex::new(AppState { cfg: cfg.clone(), storage, current_provider: None }));

    let cors = CorsLayer::new()
        .allow_origin("*".parse::<HeaderValue>().unwrap())
        .allow_methods([Method::GET, Method::POST])
        .allow_headers([axum::http::header::CONTENT_TYPE]);

    let app = Router::new()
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
        .route("/api/sessions", get(handle_sessions))
        .route("/api/sessions/:id", get(handle_session_messages))
        .layer(cors)
        .with_state(state);

    let addr = format!("0.0.0.0:{}", cfg.port);
    println!("🌐 AGIOS Web UI: http://localhost:{}", cfg.port);
    println!("   Provider: {} | Model: {} | API: {}", cfg.provider_name, cfg.model, cfg.base_url);
    println!("   API: POST /api/chat, POST /api/generate, POST /api/dispatch, POST /api/dispatch/stream, GET /api/status\n");

    let listener = tokio::net::TcpListener::bind(&addr).await?;
    axum::serve(listener, app).await?;
    Ok(())
}
