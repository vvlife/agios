use std::path::PathBuf;

use anyhow::Result;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProviderConfig {
    pub name: String,
    pub api_key: String,
    pub base_url: String,
    pub model: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub models: Option<Vec<String>>,
    #[serde(rename = "type", default = "default_provider_type")]
    pub provider_type: String,
    #[serde(default)]
    pub options: ProviderOptions,
    #[serde(default)]
    pub default: bool,
}

impl ProviderConfig {
    pub fn available_models(&self) -> Vec<&str> {
        match &self.models {
            Some(ms) if !ms.is_empty() => ms.iter().map(|s| s.as_str()).collect(),
            _ => vec![&self.model],
        }
    }
}

fn default_provider_type() -> String {
    "openai-compatible".into()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProviderOptions {
    #[serde(default)]
    pub fake_cc_system_prompt: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thinking_type: Option<String>,
    #[serde(default = "default_max_retries")]
    pub max_retries: u32,
    #[serde(default = "default_read_timeout")]
    pub read_timeout: u64,
}

fn default_max_retries() -> u32 { 0 }
fn default_read_timeout() -> u64 { 120 }

impl Default for ProviderOptions {
    fn default() -> Self {
        Self {
            fake_cc_system_prompt: false,
            thinking_type: None,
            max_retries: 0,
            read_timeout: 120,
        }
    }
}

pub fn providers_path() -> PathBuf {
    let home = dirs::home_dir().expect("home dir");
    let dir = home.join(".agios");
    std::fs::create_dir_all(&dir).ok();
    dir.join("providers.json")
}

pub fn load_providers() -> Result<Vec<ProviderConfig>> {
    let path = providers_path();
    if !path.exists() {
        return Ok(Vec::new());
    }
    let content = std::fs::read_to_string(&path)?;
    let providers: Vec<ProviderConfig> = serde_json::from_str(&content)?;
    Ok(providers)
}

pub fn save_providers(providers: &[ProviderConfig]) -> Result<()> {
    let path = providers_path();
    let content = serde_json::to_string_pretty(providers)?;
    std::fs::write(&path, content)?;
    println!("✓ Providers saved to {}", path.display());
    Ok(())
}

pub fn get_default_provider(providers: &[ProviderConfig]) -> Option<&ProviderConfig> {
    providers.iter().find(|p| p.default).or_else(|| providers.first())
}

pub fn find_provider<'a>(providers: &'a [ProviderConfig], name: &str) -> Option<&'a ProviderConfig> {
    providers.iter().find(|p| p.name == name)
}

pub fn find_provider_mut<'a>(providers: &'a mut [ProviderConfig], name: &str) -> Option<&'a mut ProviderConfig> {
    providers.iter_mut().find(|p| p.name == name)
}

pub fn list_providers_display(providers: &[ProviderConfig]) {
    if providers.is_empty() {
        println!("  (no providers configured)");
        println!("  Use `agios llm add` to add one.");
        return;
    }
    for (i, p) in providers.iter().enumerate() {
        let def = if p.default { " ← default" } else { "" };
        println!(
            "  {}. {}{}\n     Model: {} | API: {} | Timeout: {}s | Retries: {}",
            i + 1,
            p.name,
            def,
            p.model,
            p.base_url,
            p.options.read_timeout,
            p.options.max_retries,
        );
        if p.options.fake_cc_system_prompt || p.options.thinking_type.is_some() {
            let mut extras: Vec<String> = Vec::new();
            if p.options.fake_cc_system_prompt {
                extras.push("fake_cc".into());
            }
            if let Some(tt) = &p.options.thinking_type {
                extras.push(format!("thinking={}", tt));
            }
            println!("     Options: {}", extras.join(", "));
        }
    }
}
