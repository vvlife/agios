use std::path::PathBuf;
use std::process::Stdio;
use std::sync::Arc;

use anyhow::{bail, Result};
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{Html, IntoResponse, Json};
use axum::{Json as AxumJson, Router};
use serde::{Deserialize, Serialize};
use sha1::{Sha1, Digest};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::{Child, Command};
use tokio::sync::Mutex;

use crate::llm::OpenAIProvider;
use crate::runtime::AgentRuntime;
use crate::types::AgentConfig;
use crate::web::AppState;

pub struct WeChatChannel {
    pub gateway_dir: PathBuf,
    pub qr_data: Arc<Mutex<Option<QrData>>>,
    pub status: Arc<Mutex<WeChatStatus>>,
    process: Option<Child>,
    pub agent_port: u16,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct QrData {
    pub qrcode: String,
    pub url: String,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct WeChatStatus {
    pub connected: bool,
    pub user: String,
    pub bot_name: String,
}

impl WeChatChannel {
    pub fn new(agent_port: u16) -> Result<Self> {
        let gateway_dir = crate::cli::find_agios_dir().join("wechat");
        std::fs::create_dir_all(&gateway_dir)?;
        Ok(Self {
            gateway_dir,
            qr_data: Arc::new(Mutex::new(None)),
            status: Arc::new(Mutex::new(WeChatStatus { connected: false, user: String::new(), bot_name: "AGIOS".into() })),
            process: None,
            agent_port,
        })
    }

    pub fn gateway_script_path(&self) -> PathBuf {
        self.gateway_dir.join("gateway.mjs")
    }

    pub fn write_gateway_script(&self) -> Result<()> {
        let script = GATEWAY_SCRIPT.replace("__AGENT_PORT__", &self.agent_port.to_string());
        std::fs::write(self.gateway_script_path(), script)?;
        Ok(())
    }

    pub async fn setup_deps(&self) -> Result<()> {
        let package_json = self.gateway_dir.join("package.json");
        if !package_json.exists() {
            std::fs::write(&package_json, r#"{"name":"agios-wechat","type":"module"}"#)?;
        }
        let node_modules = self.gateway_dir.join("node_modules").join("wechaty");
        if !node_modules.exists() {
            println!("📦 Installing wechaty (may take a minute)...");
            let output = Command::new("npm")
                .args(["install", "wechaty", "qrcode-terminal"])
                .current_dir(&self.gateway_dir)
                .output()
                .await?;
            if !output.status.success() {
                let stderr = String::from_utf8_lossy(&output.stderr);
                bail!("npm install failed: {}", stderr);
            }
            println!("✅ wechaty installed");
        }
        Ok(())
    }

    pub async fn start(&mut self) -> Result<()> {
        self.write_gateway_script()?;

        let mut child = Command::new("node")
            .arg(self.gateway_script_path())
            .current_dir(&self.gateway_dir)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()?;

        let stdout = child.stdout.take().unwrap();
        let stderr = child.stderr.take().unwrap();
        let qr_data = self.qr_data.clone();
        let status = self.status.clone();

        tokio::spawn(async move {
            let reader = BufReader::new(stdout);
            let mut lines = reader.lines();
            while let Ok(Some(line)) = lines.next_line().await {
                if line.trim().is_empty() { continue; }
                if let Ok(ev) = serde_json::from_str::<GatewayEvent>(&line) {
                    match ev {
                        GatewayEvent::Scan { qrcode, status_url } => {
                            *qr_data.lock().await = Some(QrData { qrcode, url: status_url });
                        }
                        GatewayEvent::Login { user } => {
                            let name = user.clone();
                            let mut s = status.lock().await;
                            s.connected = true;
                            s.user = user;
                            println!("✅ WeChat logged in as: {}", name);
                        }
                        GatewayEvent::Ready => {
                            println!("✅ WeChat gateway ready");
                        }
                        GatewayEvent::Error { message } => {
                            eprintln!("⚠ WeChat gateway: {}", message);
                        }
                    }
                }
            }
        });

        tokio::spawn(async move {
            let reader = BufReader::new(stderr);
            let mut lines = reader.lines();
            while let Ok(Some(line)) = lines.next_line().await {
                if !line.trim().is_empty() {
                    eprintln!("⚠ wechat: {}", line);
                }
            }
        });

        self.process = Some(child);
        Ok(())
    }

    pub async fn stop(&mut self) {
        if let Some(mut child) = self.process.take() {
            child.kill().await.ok();
        }
    }

    pub fn routes(state: Arc<Mutex<AppState>>) -> Router {
        use axum::routing::{get, post};

        Router::new()
            .route("/api/wechat/qr", get(get_qr))
            .route("/api/wechat/status", get(get_status))
            .route("/api/wechat/message", post(handle_wechat_message))
            .with_state(state)
    }
}

impl Drop for WeChatChannel {
    fn drop(&mut self) {
        if let Some(mut child) = self.process.take() {
            tokio::runtime::Runtime::new().ok().map(|rt| {
                rt.block_on(async { child.kill().await.ok(); });
            });
        }
    }
}

#[derive(Deserialize)]
#[serde(tag = "type")]
enum GatewayEvent {
    Scan { qrcode: String, status_url: String },
    Login { user: String },
    Ready,
    Error { message: String },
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

// ── WeChat channel handlers (QR scan mode, --wechat) ──

#[derive(Deserialize)]
pub struct WechatInMsg {
    from: String,
    id: Option<String>,
    text: String,
    room: Option<String>,
}

#[derive(Serialize)]
pub struct WechatOutMsg {
    reply: String,
}

#[derive(Serialize)]
pub struct QrResponse {
    qrcode: Option<String>,
    url: Option<String>,
    connected: bool,
    user: String,
}

pub async fn get_qr(
    State(state): State<Arc<Mutex<AppState>>>,
) -> Json<QrResponse> {
    let guard = state.lock().await;
    let wechat = guard.wechat_channel.as_ref();
    if let Some(ch) = wechat {
        let qr = ch.qr_data.lock().await;
        let st = ch.status.lock().await;
        Json(QrResponse {
            qrcode: qr.as_ref().map(|q| q.qrcode.clone()),
            url: qr.as_ref().map(|q| q.url.clone()),
            connected: st.connected,
            user: st.user.clone(),
        })
    } else {
        Json(QrResponse { qrcode: None, url: None, connected: false, user: String::new() })
    }
}

pub async fn get_status(
    State(state): State<Arc<Mutex<AppState>>>,
) -> Json<WeChatStatus> {
    let guard = state.lock().await;
    match &guard.wechat_channel {
        Some(ch) => {
            let s = ch.status.lock().await;
            Json(s.clone())
        }
        None => Json(WeChatStatus { connected: false, user: String::new(), bot_name: "AGIOS".into() }),
    }
}

pub async fn handle_wechat_message(
    State(state): State<Arc<Mutex<AppState>>>,
    AxumJson(msg): AxumJson<WechatInMsg>,
) -> Result<Json<WechatOutMsg>, StatusCode> {
    let guard = state.lock().await;
    let (api_key, model, base_url, provider_name, options) = guard.provider_config();
    let config = AgentConfig { model, ..Default::default() };
    let provider = Box::new(OpenAIProvider::new(
        api_key, config.model.clone(), base_url, provider_name, options,
    ));
    let storage = guard.storage.clone();
    drop(guard);

    let mut rt = AgentRuntime::new(config, provider, storage);
    let result = match rt.run(&msg.text).await {
        Ok(r) => r,
        Err(e) => format!("Error: {}", e),
    };

    Ok(Json(WechatOutMsg { reply: result }))
}

// ── Embedded wechaty gateway script ──

const GATEWAY_SCRIPT: &str = r##"import { WechatyBuilder } from 'wechaty';

function emit(obj) {
  process.stdout.write(JSON.stringify(obj) + '\n');
}

const bot = WechatyBuilder.build({
  name: 'agios-wechat',
});

bot.on('scan', async (qrcode, status) => {
  if (status === 2 || status === 0) {
    const url = 'https://wechaty.js.org/qrcode/' + encodeURIComponent(qrcode);
    emit({ type: 'Scan', qrcode, status_url: url });
    console.log('\n┌─────────────────────────────────┐');
    console.log('│  📱 Scan QR to login to WeChat  │');
    console.log('└─────────────────────────────────┘');
    console.log('   URL: ' + url);
    try {
      const mod = await import('qrcode-terminal');
      mod.default.generate(qrcode, { small: true });
    } catch(_) {}
  }
});

bot.on('login', (user) => {
  emit({ type: 'Login', user: user.name() });
});

bot.on('ready', () => {
  emit({ type: 'Ready' });
});

bot.on('message', async (message) => {
  if (message.self()) return;
  const talker = message.talker();
  const text = message.text();
  const room = message.room();
  if (!text) return;
  
  try {
    const resp = await fetch('http://127.0.0.1:__AGENT_PORT__/api/wechat/message', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({
        from: talker.name(),
        id: talker.id,
        text: text,
        room: room ? await room.topic() : null,
      }),
    });
    if (resp.ok) {
      const data = await resp.json();
      if (data.reply) {
        await message.say(data.reply);
      }
    } else {
      const err = await resp.text();
      console.error('Message handler error:', err);
    }
  } catch (e) {
    console.error('Failed to forward message:', e.message);
  }
});

bot.start().catch((e) => {
  emit({ type: 'Error', message: e.message });
  process.exit(1);
});
"##;
