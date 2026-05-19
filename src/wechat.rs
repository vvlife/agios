use std::path::PathBuf;
use std::sync::Arc;

use anyhow::Result;
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{Html, IntoResponse, Json};
use axum::Json as AxumJson;
use serde::{Deserialize, Serialize};
use sha1::{Sha1, Digest};
use tokio::sync::Mutex;

use crate::llm::OpenAIProvider;
use crate::runtime::AgentRuntime;
use crate::types::{AgentConfig, Message};
use crate::web::AppState;

const ILINK_BASE: &str = "https://ilinkai.weixin.qq.com";

#[derive(Clone)]
pub struct WeChatChannel {
    pub qr_data: Arc<Mutex<QrState>>,
    pub credentials: Arc<Mutex<Option<ClawCredentials>>>,
    pub app_state: Arc<Mutex<AppState>>,
    agios_dir: Arc<PathBuf>,
}

#[derive(Clone, Serialize)]
pub struct QrState {
    pub qrcode_url: String,
    pub qrcode_token: String,
    pub status: String,
    pub connected: bool,
    pub user: String,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct ClawCredentials {
    pub bot_token: String,
    pub ilink_bot_id: String,
    pub ilink_user_id: String,
    #[serde(default)]
    pub ctx_token: String,
    #[serde(default)]
    pub ctx_from: String,
}

fn creds_path(agios_dir: &PathBuf) -> PathBuf {
    agios_dir.join("data").join("wechat_creds.json")
}

fn load_creds(agios_dir: &PathBuf) -> Option<ClawCredentials> {
    let path = creds_path(agios_dir);
    std::fs::read_to_string(&path).ok()
        .and_then(|s| serde_json::from_str(&s).ok())
}

fn save_creds(agios_dir: &PathBuf, creds: &ClawCredentials) {
    let path = creds_path(agios_dir);
    if let Ok(json) = serde_json::to_string_pretty(creds) {
        let tmp = path.with_extension("tmp");
        std::fs::write(&tmp, &json).ok();
        std::fs::rename(&tmp, &path).ok();
    }
}

fn delete_creds(agios_dir: &PathBuf) {
    let path = creds_path(agios_dir);
    std::fs::remove_file(path).ok();
}

fn is_our_creds(agios_dir: &PathBuf, bot_token: &str) -> bool {
    match load_creds(agios_dir) {
        Some(c) => c.bot_token == bot_token,
        None => false,
    }
}

impl WeChatChannel {
    pub fn new(app_state: Arc<Mutex<AppState>>, agios_dir: &PathBuf) -> Self {
        let saved = load_creds(agios_dir);
        let connected = saved.is_some();
        let user = saved.as_ref().map(|c| c.ilink_user_id.clone()).unwrap_or_default();
        let status: String = if connected { "confirmed".into() } else { "init".into() };

        let ch = Self {
            qr_data: Arc::new(Mutex::new(QrState {
                qrcode_url: String::new(),
                qrcode_token: String::new(),
                status: status.clone(),
                connected,
                user,
            })),
            credentials: Arc::new(Mutex::new(saved.clone())),
            app_state,
            agios_dir: Arc::new(agios_dir.clone()),
        };

        if let Some(creds) = saved {
            println!("   ✓ WeChat credentials loaded (user: {})", creds.ilink_user_id);
            if creds.ctx_token.is_empty() {
                println!("   ⚠ Send a message from WeChat first to enable cross-platform chat");
            }
            let state = ch.app_state.clone();
            let dir = ch.agios_dir.clone();
            let qr_data = ch.qr_data.clone();
            let creds_mem = ch.credentials.clone();
            tokio::spawn(async move {
                run_clawbot_poll(creds, state, dir, qr_data, creds_mem).await;
            });
        }

        ch
    }

    pub async fn get_qrcode(&self) -> Result<()> {
        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(15))
            .build()?;
        let resp = client
            .get(&format!("{}/ilink/bot/get_bot_qrcode?bot_type=3", ILINK_BASE))
            .send()
            .await?
            .json::<serde_json::Value>()
            .await?;
        let url = resp["qrcode_img_content"].as_str().unwrap_or("").to_string();
        let token = resp["qrcode"].as_str().unwrap_or("").to_string();
        let mut qr = self.qr_data.lock().await;
        qr.qrcode_url = url;
        qr.qrcode_token = token;
        qr.status = "wait".into();
        Ok(())
    }

    pub async fn poll_scan(&self) -> Result<()> {
        let token = { self.qr_data.lock().await.qrcode_token.clone() };
        if token.is_empty() {
            return self.get_qrcode().await;
        }
        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(15))
            .build()?;
        let url = format!("{}/ilink/bot/get_qrcode_status?qrcode={}", ILINK_BASE, token);
        let resp = client
            .get(&url)
            .header("iLink-App-Id", "bot")
            .header("iLink-App-ClientVersion", "1")
            .send()
            .await?
            .json::<serde_json::Value>()
            .await?;
        let status = resp["status"].as_str().unwrap_or("wait").to_string();
        let mut qr = self.qr_data.lock().await;
        qr.status = status.clone();
        if status == "confirmed" {
            let bot_token = resp["bot_token"].as_str().unwrap_or("").to_string();
            let ilink_bot_id = resp["ilink_bot_id"].as_str().unwrap_or("").to_string();
            let ilink_user_id = resp["ilink_user_id"].as_str().unwrap_or("").to_string();
            if !bot_token.is_empty() {
                qr.connected = true;
                qr.user = ilink_user_id.clone();
                let cc = ClawCredentials {
                    bot_token, ilink_bot_id, ilink_user_id,
                    ctx_token: String::new(), ctx_from: String::new(),
                };
                save_creds(&self.agios_dir, &cc);
                *self.credentials.lock().await = Some(cc.clone());
                let state = self.app_state.clone();
                let dir = self.agios_dir.clone();
                let qr_data = self.qr_data.clone();
                let creds_mem = self.credentials.clone();
                tokio::spawn(async move {
                    run_clawbot_poll(cc, state, dir, qr_data, creds_mem).await;
                });
            }
        }
        Ok(())
    }
}

fn wechat_uin() -> String {
    let uin: u32 = rand::random();
    use base64::Engine as _;
    base64::engine::general_purpose::STANDARD.encode(uin.to_string().as_bytes())
}

async fn run_clawbot_poll(
    creds: ClawCredentials,
    app_state: Arc<Mutex<AppState>>,
    agios_dir: Arc<PathBuf>,
    qr_data: Arc<Mutex<QrState>>,
    creds_mem: Arc<Mutex<Option<ClawCredentials>>>,
) {
    let client = reqwest::Client::new();
    let mut buf = String::new();
    // Track the latest context token per user for cross-platform replies
    let ctx: Arc<Mutex<(String, String)>> = Arc::new(Mutex::new((
        creds.ctx_token.clone(),
        creds.ctx_from.clone(),
    )));

    loop {
        let body = serde_json::json!({
            "get_updates_buf": buf,
        "base_info": { "channel_version": "1.0.2" },
        });

        match client
            .post(&format!("{}/ilink/bot/getupdates", ILINK_BASE))
            .header("Content-Type", "application/json")
            .header("AuthorizationType", "ilink_bot_token")
            .header("X-WECHAT-UIN", wechat_uin())
            .header("Authorization", format!("Bearer {}", &creds.bot_token))
            .header("iLink-App-Id", "bot")
            .header("iLink-App-ClientVersion", "1")
            .json(&body)
            .timeout(std::time::Duration::from_secs(40))
            .send()
            .await
        {
            Ok(resp) => {
                match resp.json::<serde_json::Value>().await {
                    Ok(data) => {
                        let ret = data["ret"].as_i64().unwrap_or(0);
                        if ret == -14 {
                            eprintln!("[wechat] session expired, clearing saved credentials");
                            delete_creds(&agios_dir);
                            let mut qr = qr_data.lock().await;
                            qr.connected = false;
                            qr.user = String::new();
                            break;
                        }
                        if ret != 0 {
                            eprintln!("[wechat] getupdates ret={}", ret);
                            tokio::time::sleep(std::time::Duration::from_secs(5)).await;
                            continue;
                        }
                        if let Some(msgs) = data["msgs"].as_array() {
                            for msg in msgs {
                                let from = msg["from_user_id"].as_str().unwrap_or("").to_string();
                                let to = msg["to_user_id"].as_str().unwrap_or("").to_string();
                                let ctx_token = msg["context_token"].as_str().unwrap_or("").to_string();
                                let text = msg["item_list"]
                                    .as_array().and_then(|list| list.first())
                                    .and_then(|i| i["text_item"]["text"].as_str())
                                    .unwrap_or("")
                                    .to_string();

                                // Save context token for cross-platform reply
                                if !ctx_token.is_empty() {
                                    // Only save if the creds file still belongs to us
                                    if is_our_creds(&agios_dir, &creds.bot_token) {
                                        let mut c = ctx.lock().await;
                                        c.0 = ctx_token.clone();
                                        c.1 = from.clone();
                                        let mut creds_clone = creds.clone();
                                        creds_clone.ctx_token = ctx_token.clone();
                                        creds_clone.ctx_from = from.clone();
                                        save_creds(&agios_dir, &creds_clone);
                                        // Also update in-memory creds for chat_from_webui
                                        *creds_mem.lock().await = Some(creds_clone);
                                    } else {
                                        eprintln!("[wechat] creds changed (disconnect?), stopping old poll");
                                        break;
                                    }
                                }

                                if !text.is_empty() {
                                    eprintln!("[wechat] msg from={} text={:?}", from, text);
                                    let reply = run_wechat_agent(&text, &from, &app_state).await;
                                    if !reply.is_empty() {
                                        send_reply(&from, &to, &ctx_token, &reply, &creds).await;
                                    }
                                }
                            }
                        }
                        buf = data["get_updates_buf"].as_str().unwrap_or("").to_string();
                    }
                    Err(e) => {
                        eprintln!("[wechat] json parse error: {}", e);
                    }
                }
            }
            Err(e) => {
                eprintln!("[wechat] http error: {}", e);
                tokio::time::sleep(std::time::Duration::from_secs(5)).await;
            }
        }
    }
}

pub async fn chat_from_webui(
    text: &str,
    state: &Arc<Mutex<AppState>>,
) -> String {
    // Always reload creds from disk to get latest ctx_token
    let (creds, mut ctx_token, ctx_from, ilink_bot_id, agios_dir) = {
        let guard = state.lock().await;
        let dir = guard.wechat_channel.as_ref().map(|ch| ch.agios_dir.clone());
        match dir {
            Some(d) => match load_creds(&d) {
                Some(c) => (c.clone(), c.ctx_token.clone(), c.ctx_from.clone(), c.ilink_bot_id.clone(), d.clone()),
                None => return "WeChat not connected".into(),
            },
            None => return "WeChat not connected".into(),
        }
    };
    eprintln!("[wechat] chat_from_webui: text={:?} ctx_token={:?} ctx_from={:?}", text, ctx_token, ctx_from);
    // Forward the user's Web UI message text to WeChat so it appears there
    if !text.is_empty() && !ctx_from.is_empty() {
        if let Some(new_ctx) = send_reply(&ctx_from, &ilink_bot_id, &ctx_token, text, &creds).await {
            ctx_token = new_ctx;
            // Save new ctx_token to disk
            let mut updated = creds.clone();
            updated.ctx_token = ctx_token.clone();
            updated.ctx_from = ctx_from.clone();
            save_creds(&agios_dir, &updated);
        }
    } else if !text.is_empty() {
        eprintln!("[wechat] cannot forward user message: no ctx_from (send from WeChat first)");
    }
    let reply = run_wechat_agent(text, &creds.ilink_user_id, state).await;
    if !reply.is_empty() && !ctx_token.is_empty() {
        eprintln!("[wechat] forwarding reply to WeChat: {} chars", reply.len());
        send_reply(&ctx_from, &ilink_bot_id, &ctx_token, &reply, &creds).await;
    } else if !reply.is_empty() {
        eprintln!("[wechat] cannot forward reply: no ctx_token yet");
    }
    reply
}

async fn run_wechat_agent(text: &str, user_id: &str, app_state: &Arc<Mutex<AppState>>) -> String {
    let guard = app_state.lock().await;
    let (api_key, model, base_url, provider_name, options) = guard.provider_config();
    let config = AgentConfig {
        model,
        name: "wechat".into(),
        ..Default::default()
    };
    let provider = Box::new(OpenAIProvider::new(
        api_key, config.model.clone(), base_url, provider_name, options,
    ));
    let storage = guard.storage.clone();
    drop(guard);

    let session_id = format!("wechat/{}", user_id);
    let mut rt = match storage.latest_checkpoint(&session_id) {
        Ok(Some((cp, data))) => {
            match serde_json::from_slice::<Vec<Message>>(&data) {
                Ok(messages) => AgentRuntime::from_checkpoint(
                    config, provider, storage, &session_id, messages, cp.step,
                ),
                Err(_) => AgentRuntime::from_checkpoint(
                    config, provider, storage, &session_id, Vec::new(), 0,
                ),
            }
        }
        _ => AgentRuntime::from_checkpoint(
            config, provider, storage, &session_id, Vec::new(), 0,
        ),
    };

    match rt.run(text).await {
        Ok(r) => r,
        Err(e) => format!("Error: {}", e),
    }
}

async fn send_reply(from: &str, _to: &str, ctx: &str, reply: &str, creds: &ClawCredentials) -> Option<String> {
    let client = reqwest::Client::new();
    let mut msg = serde_json::json!({
        "to_user_id": from,
        "message_type": 2,
        "message_state": 2,
        "item_list": [{
            "type": 1,
            "text_item": { "text": reply },
        }],
    });
    if !ctx.is_empty() {
        msg["context_token"] = serde_json::json!(ctx);
    }
    let body = serde_json::json!({
        "msg": msg,
        "base_info": { "channel_version": "1.0.2" },
    });

    match client
        .post(&format!("{}/ilink/bot/sendmessage", ILINK_BASE))
        .header("Content-Type", "application/json")
        .header("AuthorizationType", "ilink_bot_token")
        .header("X-WECHAT-UIN", wechat_uin())
        .header("Authorization", format!("Bearer {}", &creds.bot_token))
        .json(&body)
        .send()
        .await
    {
        Ok(resp) => {
            let status = resp.status();
            match resp.json::<serde_json::Value>().await {
                Ok(data) => {
                    eprintln!("[wechat] send_reply status={} body={}", status, data);
                    if status.is_success() {
                        let new_ctx = data["context_token"].as_str().map(String::from);
                        if new_ctx.is_some() {
                            return new_ctx;
                        }
                    }
                }
                Err(e) => {
                    eprintln!("[wechat] send_reply status={} parse error: {}", status, e);
                }
            }
        }
        Err(e) => eprintln!("[wechat] send_reply error: {}", e),
    }
    None
}

// ── Official Account handlers (--wechat-token) ──

#[derive(Deserialize)]
pub struct VerifyParams {
    signature: String,
    timestamp: String,
    nonce: String,
    echostr: String,
}

pub async fn handle_verify_oa(
    State(state): State<Arc<Mutex<AppState>>>,
    Query(params): Query<VerifyParams>,
) -> impl IntoResponse {
    let guard = state.lock().await;
    let token = &guard.cfg.wechat_token;
    if token.is_empty() {
        return StatusCode::FORBIDDEN.into_response();
    }
    let mut parts = vec![token.as_str(), &params.timestamp, &params.nonce];
    parts.sort();
    let joined = parts.join("");
    let mut hasher = Sha1::new();
    hasher.update(joined.as_bytes());
    let hash = hex::encode(hasher.finalize());
    if hash == params.signature {
        (StatusCode::OK, params.echostr.clone()).into_response()
    } else {
        StatusCode::FORBIDDEN.into_response()
    }
}

pub async fn handle_message_oa(
    State(state): State<Arc<Mutex<AppState>>>,
    body: String,
) -> impl IntoResponse {
    let (from_user, content) = match parse_wechat_xml(&body) {
        Some((f, c)) => (f, c),
        None => return (StatusCode::BAD_REQUEST, "invalid xml").into_response(),
    };
    let guard = state.lock().await;
    let (api_key, model, base_url, provider_name, options) = guard.provider_config();
    let config = AgentConfig { model, ..Default::default() };
    let provider = Box::new(OpenAIProvider::new(
        api_key, config.model.clone(), base_url, provider_name, options,
    ));
    let storage = guard.storage.clone();
    drop(guard);
    let mut rt = AgentRuntime::new(config, provider, storage);
    let result = match rt.run(&content).await {
        Ok(r) => r,
        Err(e) => format!("Error: {}", e),
    };
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let reply = build_wechat_xml(&from_user, "agios", &result, now);
    (StatusCode::OK, Html(reply)).into_response()
}

fn parse_wechat_xml(xml: &str) -> Option<(String, String)> {
    let from_user = extract_cdata(xml, "FromUserName")?;
    let content = extract_cdata(xml, "Content")?;
    Some((from_user, content))
}

fn extract_cdata(xml: &str, tag: &str) -> Option<String> {
    let open = format!("<{}><![CDATA[", tag);
    let close = format!("]]></{}>", tag);
    let start = xml.find(&open)?;
    let value_start = start + open.len();
    let value_end = xml[value_start..].find(&close)?;
    Some(xml[value_start..value_start + value_end].to_string())
}

fn build_wechat_xml(from: &str, to: &str, content: &str, timestamp: u64) -> String {
    format!(
        "<xml>\n\
         <ToUserName><![CDATA[{}]]></ToUserName>\n\
         <FromUserName><![CDATA[{}]]></FromUserName>\n\
         <CreateTime>{}</CreateTime>\n\
         <MsgType><![CDATA[text]]></MsgType>\n\
         <Content><![CDATA[{}]]></Content>\n\
         </xml>",
        to, from, timestamp, content
    )
}

// ── ClawBot handlers ──

#[derive(Serialize)]
pub struct QrResponse {
    qrcode_url: String,
    status: String,
    connected: bool,
    user: String,
}

pub async fn get_qr(State(state): State<Arc<Mutex<AppState>>>) -> Json<QrResponse> {
    let guard = state.lock().await;
    match &guard.wechat_channel {
        Some(ch) => {
            let qr = ch.qr_data.lock().await;
            Json(QrResponse {
                qrcode_url: qr.qrcode_url.clone(),
                status: qr.status.clone(),
                connected: qr.connected,
                user: qr.user.clone(),
            })
        }
        None => Json(QrResponse {
            qrcode_url: String::new(),
            status: "unavailable".into(),
            connected: false,
            user: String::new(),
        }),
    }
}

#[derive(Serialize)]
pub struct WeChatStatus {
    pub connected: bool,
    pub user: String,
    pub bot_name: String,
}

pub async fn get_status(State(state): State<Arc<Mutex<AppState>>>) -> Json<WeChatStatus> {
    let guard = state.lock().await;
    match &guard.wechat_channel {
        Some(ch) => {
            let qr = ch.qr_data.lock().await;
            Json(WeChatStatus { connected: qr.connected, user: qr.user.clone(), bot_name: "AGIOS".into() })
        }
        None => Json(WeChatStatus { connected: false, user: String::new(), bot_name: "AGIOS".into() }),
    }
}

#[derive(Deserialize)]
pub struct WechatInMsg {
    pub text: String,
}

pub async fn handle_wechat_message(
    State(state): State<Arc<Mutex<AppState>>>,
    AxumJson(msg): AxumJson<WechatInMsg>,
) -> Json<serde_json::Value> {
    let reply = chat_from_webui(&msg.text, &state).await;
    Json(serde_json::json!({"reply": reply}))
}

pub async fn handle_disconnect(State(state): State<Arc<Mutex<AppState>>>) -> Json<serde_json::Value> {
    let guard = state.lock().await;
    let (agios_dir, wechat_channel) = (guard.agios_dir.clone(), guard.wechat_channel.clone());
    drop(guard);

    // Delete saved credentials
    delete_creds(&agios_dir);

    // Reset channel state
    if let Some(ch) = wechat_channel {
        let mut qr = ch.qr_data.lock().await;
        qr.connected = false;
        qr.status = "init".into();
        qr.qrcode_url = String::new();
        qr.qrcode_token = String::new();
        qr.user = String::new();
        drop(qr);
        *ch.credentials.lock().await = None;
        // Fetch fresh QR code
        ch.get_qrcode().await.ok();
        // Restart background QR poll
        let poll_state = ch.app_state.clone();
        tokio::spawn(async move {
            crate::wechat::trigger_qr_poll(poll_state).await;
        });
    }

    Json(serde_json::json!({"ok": true}))
}

pub async fn handle_refresh_qr(State(state): State<Arc<Mutex<AppState>>>) -> Json<serde_json::Value> {
    let guard = state.lock().await;
    let ch = guard.wechat_channel.clone();
    drop(guard);

    if let Some(ch) = ch {
        let mut qr = ch.qr_data.lock().await;
        qr.status = "init".into();
        qr.qrcode_url = String::new();
        qr.qrcode_token = String::new();
        drop(qr);
        ch.get_qrcode().await.ok();
        // Restart background QR poll (in case it exited after expiry)
        let poll_state = ch.app_state.clone();
        tokio::spawn(async move {
            crate::wechat::trigger_qr_poll(poll_state).await;
        });
        let qr = ch.qr_data.lock().await;
        return Json(serde_json::json!({"ok": true, "qrcode_url": qr.qrcode_url}));
    }

    Json(serde_json::json!({"ok": false, "error": "WeChat channel not available"}))
}

// ── Background QR polling trigger ──

pub async fn trigger_qr_poll(state: Arc<Mutex<AppState>>) {
    let ch = {
        let guard = state.lock().await;
        guard.wechat_channel.clone()
    };
    let ch = match ch {
        Some(c) => c,
        None => return,
    };
    if ch.qr_data.lock().await.connected {
        return;
    }
    loop {
        tokio::time::sleep(std::time::Duration::from_secs(3)).await;
        {
            let qr = ch.qr_data.lock().await;
            if qr.connected || qr.status == "expired" { break; }
        }
        ch.poll_scan().await.ok();
    }
}
