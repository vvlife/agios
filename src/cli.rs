use std::path::PathBuf;
use std::sync::Arc;

use anyhow::Result;
use clap::{Parser, Subcommand};

use crate::llm::OpenAIProvider;
use crate::provider::{self, ProviderConfig, ProviderOptions};
use crate::runtime::AgentRuntime;
use crate::skill::{self as skill_mgr, Skill};
use crate::storage::Storage;
use crate::types::{AgentConfig, Message};

#[derive(Parser)]
#[command(name = "agios", version = "0.1.0", about = "AGIOS - Agent General-purpose Input/Output System")]
pub struct Cli {
    #[command(subcommand)]
    pub command: Commands,
}

#[derive(Subcommand)]
pub enum Commands {
    /// Run an interactive agent session (CLI mode)
    Run {
        /// Task description or prompt
        input: Option<String>,

        /// Provider name to use (from providers.json)
        #[arg(long, short)]
        provider: Option<String>,

        /// Model to use (overrides config)
        #[arg(long, short)]
        model: Option<String>,

        /// Max steps
        #[arg(long, default_value = "25")]
        steps: u32,

        /// Resume from a session ID
        #[arg(long)]
        resume: Option<String>,
    },

    /// Manage LLM providers and models
    Llm {
        #[command(subcommand)]
        command: LlmCommands,
    },

    /// Manage skills
    Skill {
        #[command(subcommand)]
        command: SkillCommands,
    },

    /// Show AGIOS status
    Status {
        /// Show all sessions
        #[arg(long)]
        verbose: bool,
    },

    /// Initialize AGIOS configuration
    Init {
        /// API key for the LLM provider
        #[arg(long, env = "OPENAI_API_KEY")]
        api_key: Option<String>,

        /// Model name (display format, e.g. opencode/deepseek-v4-flash-free)
        #[arg(long, default_value = "opencode/deepseek-v4-flash-free")]
        model: String,

        /// API base URL
        #[arg(long, default_value = "https://opencode.ai/zen/v1")]
        base_url: String,
    },

    /// Terminal UI (ratatui)
    Tui {
        /// Provider name to use
        #[arg(long, short)]
        provider: Option<String>,

        /// Model to use (overrides config)
        #[arg(long, short)]
        model: Option<String>,

        /// Max steps
        #[arg(long, default_value = "25")]
        steps: u32,
    },

    /// Web UI (axum HTTP server)
    Web {
        /// Provider name to use
        #[arg(long, short)]
        provider: Option<String>,

        /// Model to use (overrides config)
        #[arg(long, short)]
        model: Option<String>,

        /// Max steps
        #[arg(long, default_value = "25")]
        steps: u32,

        /// Port to listen on
        #[arg(long, default_value = "9090")]
        port: u16,

        /// WeChat Official Account token (enables /wechat endpoint)
        #[arg(long)]
        wechat_token: Option<String>,

        /// Enable WeChat personal account via QR scan (requires Node.js + wechaty)
        #[arg(long)]
        wechat: bool,
    },

    /// Watch files and react to changes
    Watch {
        /// Paths to watch (files or directories)
        #[arg(default_values = ["."])]
        paths: Vec<PathBuf>,

        /// Recurse into subdirectories (default: true)
        #[arg(long, default_value = "true", action = clap::ArgAction::Set)]
        recursive: bool,

        /// Debounce window in milliseconds
        #[arg(long, default_value = "300")]
        debounce: u64,

        /// Glob pattern(s) to include (e.g. "*.rs")
        #[arg(long = "pattern", short = 'p')]
        patterns: Vec<String>,

        /// Glob pattern(s) to exclude
        #[arg(long = "exclude", short = 'e')]
        excludes: Vec<String>,

        /// Shell command to run on changes
        #[arg(long, short = 'c')]
        cmd: Option<String>,

        /// Output format template: {path}, {event}, {timestamp}
        #[arg(long, default_value = "{event} {path}")]
        format: String,

        /// Output as JSON
        #[arg(long)]
        json: bool,
    },
}

#[derive(Subcommand)]
pub enum LlmCommands {
    /// List all configured providers/models
    List,

    /// Add a new provider interactively
    Add {
        /// Provider name
        name: Option<String>,
    },

    /// Remove a provider by name
    Remove {
        /// Provider name to remove
        name: String,
    },

    /// Set the default provider
    Default {
        /// Provider name to set as default
        name: String,
    },

    /// Manage models for a provider
    Models {
        /// Provider name
        provider: String,

        #[command(subcommand)]
        command: ModelCommands,
    },
}

#[derive(Subcommand)]
pub enum ModelCommands {
    /// List all models for a provider
    List,

    /// Add a model to provider
    Add {
        /// Model ID to add
        model: String,
    },

    /// Remove a model from provider
    Remove {
        /// Model ID to remove
        model: String,
    },

    /// Set active model for provider
    Set {
        /// Model ID to set as active
        model: String,
    },
}

#[derive(Subcommand)]
pub enum SkillCommands {
    /// List all skills
    List,

    /// Show skill details
    Show {
        /// Skill name
        name: String,
    },

    /// Create or edit a skill
    Add {
        /// Skill name
        name: String,
    },

    /// Remove a skill
    Remove {
        /// Skill name to remove
        name: String,
    },

    /// Set the default skill
    Default {
        /// Skill name to set as default
        name: String,
    },

    /// Search for skills on GitHub
    Search {
        /// Search query
        query: String,
    },

    /// Install/import a skill from URL or GitHub
    Install {
        /// URL to a skill JSON file, or github:owner/repo/path/to/file.json
        source: String,
    },
}

pub fn find_agios_dir() -> PathBuf {
    let home = dirs::home_dir().expect("Could not find home directory");
    let dir = home.join(".agios");
    std::fs::create_dir_all(&dir).ok();
    dir
}

/// Load the old-style single config (legacy fallback)
pub fn load_old_config() -> Result<(String, String, String)> {
    let config_path = find_agios_dir().join("config.json");
    if config_path.exists() {
        let content = std::fs::read_to_string(&config_path)?;
        let cfg: serde_json::Value = serde_json::from_str(&content)?;
        let api_key = cfg["api_key"].as_str().unwrap_or("").to_string();
        let model = cfg["api_model"].as_str().or_else(|| cfg["model"].as_str()).unwrap_or("gpt-4o").to_string();
        let base_url = cfg["base_url"].as_str().unwrap_or("https://api.openai.com/v1").to_string();
        Ok((api_key, model, base_url))
    } else {
        Ok((String::new(), "gpt-4o".into(), "https://api.openai.com/v1".into()))
    }
}

/// Resolve a provider: try providers.json first, fall back to config.json
pub fn resolve_provider(provider_name: Option<&str>) -> Result<(String, String, String, ProviderOptions, String)> {
    let providers = provider::load_providers()?;
    if let Some(name) = provider_name {
        let p = provider::find_provider(&providers, name)
            .ok_or_else(|| anyhow::anyhow!("Provider '{}' not found. Use `agios llm list` to see available providers.", name))?;
        Ok((p.api_key.clone(), p.model.clone(), p.base_url.clone(), p.options.clone(), p.name.clone()))
    } else if let Some(p) = provider::get_default_provider(&providers) {
        Ok((p.api_key.clone(), p.model.clone(), p.base_url.clone(), p.options.clone(), p.name.clone()))
    } else {
        let (api_key, model, base_url) = load_old_config()?;
        if api_key.is_empty() {
            anyhow::bail!("No API key found. Run `agios init` or `agios llm add` first.");
        }
        Ok((api_key, model, base_url, ProviderOptions::default(), "default".into()))
    }
}

pub fn cmd_init(api_key: Option<String>, model: String, base_url: String) -> Result<()> {
    let agios_dir = find_agios_dir();
    let key = match api_key {
        Some(k) if !k.is_empty() => k,
        _ => {
            eprint!("Enter your API key: ");
            let mut input = String::new();
            std::io::stdin().read_line(&mut input)?;
            input.trim().to_string()
        }
    };
    let api_model = model.strip_prefix("opencode/").unwrap_or(&model).to_string();
    let config = serde_json::json!({
        "api_key": key,
        "model": model,
        "api_model": api_model,
        "base_url": base_url,
        "created_at": chrono::Utc::now().to_rfc3339(),
    });
    std::fs::write(agios_dir.join("config.json"), serde_json::to_string_pretty(&config)?)?;
    println!("✓ AGIOS initialized at ~/.agios/config.json");
    println!("  Tip: Use `agios llm add` for multi-provider setup.");
    Ok(())
}

pub fn cmd_llm_list() -> Result<()> {
    let providers = provider::load_providers()?;
    println!("Configured providers ({}):", providers.len());
    provider::list_providers_display(&providers);
    Ok(())
}

pub fn cmd_llm_add(name: Option<String>) -> Result<()> {
    let mut providers = provider::load_providers()?;
    let name = name.unwrap_or_else(|| {
        eprint!("Provider name: ");
        let mut n = String::new();
        std::io::stdin().read_line(&mut n).ok();
        n.trim().to_string()
    });
    if name.is_empty() {
        anyhow::bail!("Name is required");
    }
    eprint!("API key: ");
    let mut api_key = String::new();
    std::io::stdin().read_line(&mut api_key)?;
    let api_key = api_key.trim().to_string();
    eprint!("Base URL [https://api.openai.com/v1]: ");
    let mut base_url = String::new();
    std::io::stdin().read_line(&mut base_url)?;
    let base_url = if base_url.trim().is_empty() { "https://api.openai.com/v1".into() } else { base_url.trim().to_string() };
    eprint!("Model ID [gpt-4o]: ");
    let mut model = String::new();
    std::io::stdin().read_line(&mut model)?;
    let model = if model.trim().is_empty() { "gpt-4o".into() } else { model.trim().to_string() };
    eprint!("Fake CC system prompt? (true/false) [false]: ");
    let mut fake_cc = String::new();
    std::io::stdin().read_line(&mut fake_cc)?;
    let fake_cc = fake_cc.trim() == "true";
    eprint!("Thinking type? (none/adaptive/enabled) [none]: ");
    let mut thinking = String::new();
    std::io::stdin().read_line(&mut thinking)?;
    let thinking = match thinking.trim() {
        "adaptive" | "enabled" => Some(thinking.trim().to_string()),
        _ => None,
    };
    eprint!("Max retries [0]: ");
    let mut retries = String::new();
    std::io::stdin().read_line(&mut retries)?;
    let max_retries = retries.trim().parse().unwrap_or(0);
    eprint!("Read timeout (seconds) [120]: ");
    let mut timeout = String::new();
    std::io::stdin().read_line(&mut timeout)?;
    let read_timeout = timeout.trim().parse().unwrap_or(120);

    let is_default = providers.is_empty();
    let p = ProviderConfig {
        name,
        api_key,
        base_url,
        model: model.clone(),
        models: Some(vec![model]),
        provider_type: "openai-compatible".into(),
        options: ProviderOptions { fake_cc_system_prompt: fake_cc, thinking_type: thinking, max_retries, read_timeout },
        default: is_default,
    };
    providers.push(p);
    provider::save_providers(&providers)
}

pub fn cmd_llm_remove(name: &str) -> Result<()> {
    let mut providers = provider::load_providers()?;
    let len_before = providers.len();
    providers.retain(|p| p.name != name);
    if providers.len() == len_before {
        anyhow::bail!("Provider '{}' not found", name);
    }
    if providers.iter().any(|p| p.default) {
        provider::save_providers(&providers)
    } else if let Some(first) = providers.first_mut() {
        first.default = true;
        println!("  Set '{}' as default (previous default was removed).", first.name);
        provider::save_providers(&providers)
    } else {
        provider::save_providers(&providers)
    }
}

pub fn cmd_llm_default(name: &str) -> Result<()> {
    let mut providers = provider::load_providers()?;
    if !providers.iter().any(|p| p.name == name) {
        anyhow::bail!("Provider '{}' not found", name);
    }
    for p in providers.iter_mut() {
        p.default = p.name == name;
    }
    provider::save_providers(&providers)
}

pub async fn cmd_run(input: Option<String>, provider_name: Option<String>, model_override: Option<String>, max_steps: u32, resume: Option<String>) -> Result<()> {
    let (api_key, cfg_model, base_url, provider_opts, prov_name) = resolve_provider(provider_name.as_deref())?;
    let model = model_override.unwrap_or(cfg_model);
    let agios_dir = find_agios_dir();
    let storage = Arc::new(Storage::new(&agios_dir)?);
    let config = AgentConfig { model: model.clone(), max_steps, ..Default::default() };
    let provider = Box::new(OpenAIProvider::new(
        api_key, config.model.clone(), base_url,
        prov_name.clone(), provider_opts,
    ));

    if let Some(session_id) = resume {
        if let Some((cp, data)) = storage.latest_checkpoint(&session_id)? {
            let messages: Vec<Message> = serde_json::from_slice(&data)?;
            let mut rt = AgentRuntime::from_checkpoint(config, provider, storage, &session_id, messages, cp.step + 1);
            println!("✓ Resumed session {}\n", &session_id[..8]);
            if let Some(task) = input {
                let result = rt.run(&task).await?;
                println!("\n{}", result);
            } else {
                repl_loop(&mut rt).await?;
            }
        } else {
            anyhow::bail!("Session not found: {}", session_id);
        }
    } else {
        let mut rt = AgentRuntime::new(config, provider, storage);
        println!("AGIOS session: {} (provider: {}, model: {})\n", &rt.session_id[..8], prov_name, model);
        if let Some(task) = input {
            let result = rt.run(&task).await?;
            println!("\n{}", result);
            print_stats(&rt);
        } else {
            repl_loop(&mut rt).await?;
        }
    }
    Ok(())
}

async fn repl_loop(rt: &mut AgentRuntime) -> Result<()> {
    println!("Entering interactive mode. Type /help for commands, /exit to quit.");
    loop {
        print!("\n> ");
        use std::io::Write;
        std::io::stdout().flush()?;
        let mut input = String::new();
        std::io::stdin().read_line(&mut input)?;
        let input = input.trim();
        match input {
            "/exit" | "/quit" | "/q" => break,
            "/help" | "/h" => {
                println!("Commands:");
                println!("  /exit      Exit");
                println!("  /stats     Show stats");
                println!("  /save      Save checkpoint");
                println!("  /help      Show this help");
            }
            "/stats" => print_stats(rt),
            "/save" => {
                let data = serde_json::to_vec(&rt.messages)?;
                let cp = rt.storage.save_checkpoint(None, &rt.config.name, &rt.session_id, rt.step, &data)?;
                println!("✓ Saved: {}", &cp.hash[..12]);
            }
            "" => continue,
            _ => {
                let result = rt.run(input).await?;
                if !result.is_empty() {
                    println!("\n{}", result);
                }
            }
        }
    }
    Ok(())
}

fn print_stats(rt: &AgentRuntime) {
    let s = rt.stats();
    println!("\n─ Session Stats ──────────────────────");
    println!("  Session:  {}", s["session_id"].as_str().unwrap());
    println!("  Provider: {}", s["provider"].as_str().unwrap_or("?"));
    println!("  Model:    {}", s["model"].as_str().unwrap());
    println!("  Steps:    {}", s["steps"].as_u64().unwrap());
    println!("  Messages: {}", s["messages"].as_u64().unwrap());
    println!("  Tokens:   {} prompt + {} completion = {} total",
        s["tokens"]["prompt"].as_u64().unwrap_or(0),
        s["tokens"]["completion"].as_u64().unwrap_or(0),
        s["tokens"]["total"].as_u64().unwrap_or(0));
}

pub fn cmd_model_list(provider_name: &str) -> Result<()> {
    let providers = provider::load_providers()?;
    let p = provider::find_provider(&providers, provider_name)
        .ok_or_else(|| anyhow::anyhow!("Provider '{}' not found", provider_name))?;
    println!("Models for {} (active: {}):", provider_name, p.model);
    for (i, m) in p.available_models().iter().enumerate() {
        let active = if *m == p.model { " ← active" } else { "" };
        println!("  {}. {}{}", i + 1, m, active);
    }
    Ok(())
}

pub fn cmd_model_add(provider_name: &str, model: &str) -> Result<()> {
    let mut providers = provider::load_providers()?;
    let p = provider::find_provider_mut(&mut providers, provider_name)
        .ok_or_else(|| anyhow::anyhow!("Provider '{}' not found", provider_name))?;
    let models = p.models.get_or_insert_with(Vec::new);
    if !models.contains(&model.to_string()) {
        models.push(model.to_string());
    }
    provider::save_providers(&providers)
}

pub fn cmd_model_remove(provider_name: &str, model: &str) -> Result<()> {
    let mut providers = provider::load_providers()?;
    let p = provider::find_provider_mut(&mut providers, provider_name)
        .ok_or_else(|| anyhow::anyhow!("Provider '{}' not found", provider_name))?;
    if let Some(models) = &mut p.models {
        models.retain(|m| m != model);
        if models.is_empty() {
            p.models = None;
        }
    }
    if p.model == model {
        if let Some(models) = &p.models {
            if let Some(first) = models.first() {
                p.model = first.clone();
            }
        }
    }
    provider::save_providers(&providers)
}

pub fn cmd_model_set(provider_name: &str, model: &str) -> Result<()> {
    let mut providers = provider::load_providers()?;
    let p = provider::find_provider_mut(&mut providers, provider_name)
        .ok_or_else(|| anyhow::anyhow!("Provider '{}' not found", provider_name))?;
    p.model = model.to_string();
    provider::save_providers(&providers)
}

pub fn cmd_skill_list() -> Result<()> {
    let skills = skill_mgr::load_skills()?;
    println!("Configured skills ({}):", skills.len());
    skill_mgr::display_skills(&skills);
    Ok(())
}

pub fn cmd_skill_show(name: &str) -> Result<()> {
    let skill = skill_mgr::load_skill(name)?;
    println!("Skill: {}", skill.name);
    println!("Description: {}", skill.description);
    println!("Instructions: {}", skill.instructions);
    if !skill.tools.is_empty() {
        println!("Tools:");
        for t in &skill.tools {
            println!("  - {}: {}", t.function.name, t.function.description);
        }
    }
    Ok(())
}

pub fn cmd_skill_add(name: String) -> Result<()> {
    let name = if name.is_empty() {
        eprint!("Skill name: ");
        let mut n = String::new();
        std::io::stdin().read_line(&mut n).ok();
        n.trim().to_string()
    } else {
        name
    };
    if name.is_empty() {
        anyhow::bail!("Name is required");
    }
    eprint!("Description: ");
    let mut description = String::new();
    std::io::stdin().read_line(&mut description)?;
    let description = description.trim().to_string();

    eprint!("Instructions (multi-line, end with Ctrl+D or . on its own line):\n");
    let mut instructions = String::new();
    loop {
        let mut line = String::new();
        match std::io::stdin().read_line(&mut line) {
            Ok(0) => break,
            Ok(_) => {
                let trimmed = line.trim();
                if trimmed == "." && instructions.is_empty() {
                    // readline finished
                    break;
                }
                instructions.push_str(&line);
            }
            Err(_) => break,
        }
    }

    let skills = skill_mgr::load_skills()?;
    let is_default = skills.is_empty();
    let skill = Skill {
        name: name.clone(),
        description,
        instructions: instructions.trim().to_string(),
        tools: Vec::new(),
        default: is_default,
    };
    skill_mgr::save_skill(&skill)?;
    println!("✓ Skill '{}' saved", name);
    Ok(())
}

pub fn cmd_skill_remove(name: &str) -> Result<()> {
    skill_mgr::delete_skill(name)?;
    println!("✓ Skill '{}' removed", name);
    Ok(())
}

pub async fn cmd_skill_search(query: String) -> Result<()> {
    println!("Searching for \"{}\"...\n", query);
    let results = skill_mgr::search_all(&query).await;
    if results.is_empty() {
        println!("No skills found. Try a different query.");
        println!("Tip: You can install a skill directly by URL or name:");
        println!("  agios skill install code-review");
        println!("  agios skill install https://raw.githubusercontent.com/.../skill.json");
        return Ok(());
    }
    println!("Found {} skill(s):\n", results.len());
    for (i, item) in results.iter().enumerate() {
        let marker = match i {
            0 => "⭐",
            1 => "📌",
            _ => "  ",
        };
        println!("  {}. {}{} {}", marker, item.name, " ".repeat((20 - item.name.len()).max(1)), item.source);
        if !item.description.is_empty() {
            println!("     {}", item.description);
        }
        if !item.url.is_empty() {
            println!("     Install: agios skill install \"{}\"", item.url);
        } else {
            println!("     (already installed)");
        }
        println!();
    }
    Ok(())
}

pub async fn cmd_skill_install(source: String) -> Result<()> {
    // Check if it's a simple name (no http/github prefix) → install from registry
    if !source.starts_with("http://") && !source.starts_with("https://") && !source.starts_with("github:") && !source.starts_with("file:") {
        println!("Looking up '{}' in skill registry...", source);
        match skill_mgr::install_by_name(&source).await {
            Ok(skill) => {
                println!("✓ Installed skill: {} ({})", skill.name, skill.description);
                return Ok(());
            }
            Err(e) => {
                eprintln!("Registry lookup failed: {}", e);
                println!("Falling back to URL/import mode...");
            }
        }
    }

    // Resolve github: prefix to raw URL
    let url = if let Some(gh_path) = source.strip_prefix("github:") {
        let parts: Vec<&str> = gh_path.splitn(3, '/').collect();
        if parts.len() < 3 {
            anyhow::bail!("Invalid github format. Use: github:owner/repo/path/to/file.json");
        }
        let owner = parts[0];
        let repo = parts[1];
        let path = parts.get(2).unwrap_or(&"");
        format!("https://raw.githubusercontent.com/{}/{}/main/{}", owner, repo, path)
    } else {
        source.clone()
    };

    println!("Importing skill from: {}", url);
    match skill_mgr::import_from_url(&url).await {
        Ok(skill) => {
            println!("✓ Imported skill: {} ({})", skill.name, skill.description);
        }
        Err(e) => {
            eprintln!("Import failed: {}", e);
            eprintln!("Make sure the URL points to a valid AGIOS skill JSON file.");
            eprintln!("Or try: agios skill install <name> to install from the curated registry.");
        }
    }
    Ok(())
}

pub fn cmd_skill_default(name: &str) -> Result<()> {
    let mut skills = skill_mgr::load_skills()?;
    if !skills.iter().any(|s| s.name == name) {
        anyhow::bail!("Skill '{}' not found", name);
    }
    for s in skills.iter_mut() {
        s.default = s.name == name;
    }
    for s in &skills {
        skill_mgr::save_skill(s)?;
    }
    println!("✓ Skill '{}' set as default", name);
    Ok(())
}

pub fn cmd_status(verbose: bool) -> Result<()> {
    let agios_dir = find_agios_dir();
    let storage = Storage::new(&agios_dir)?;
    let providers = provider::load_providers()?;
    let default = provider::get_default_provider(&providers);
    println!(
        "AGIOS Status\n\
         ─────────────────────────────\n\
         Directory:  {}\n\
         Providers:  {}",
        agios_dir.display(),
        providers.len(),
    );
    if let Some(p) = default {
        println!("  Default:   {} (model: {})", p.name, p.model);
    } else {
        let (api_key, model, _) = load_old_config().unwrap_or_default();
        if !api_key.is_empty() {
            println!("  Legacy:    {} (from config.json)", model);
        } else {
            println!("  (no providers configured)");
        }
    }
    if verbose {
        println!("\nProviders:");
        provider::list_providers_display(&providers);
        let sessions = storage.list_sessions()?;
        println!("\nRecent sessions:");
        if sessions.is_empty() {
            println!("  (none)");
        } else {
            for (id, agent_id, created, status) in &sessions {
                println!("  {}  {}  {}  {}", &id[..8], agent_id, created, status);
            }
        }
    }
    Ok(())
}
