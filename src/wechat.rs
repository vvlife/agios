use std::sync::Arc;

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{Html, IntoResponse};
use serde::Deserialize;
use sha1::{Sha1, Digest};
use tokio::sync::Mutex;

use crate::llm::OpenAIProvider;
use crate::runtime::AgentRuntime;
use crate::types::AgentConfig;
use crate::web::AppState;

#[derive(Deserialize)]
pub struct VerifyParams {
    signature: String,
    timestamp: String,
    nonce: String,
    echostr: String,
}

pub async fn handle_verify(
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

pub async fn handle_message(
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
