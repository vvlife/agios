#![allow(dead_code)]

mod agent;
mod artifacts;
mod cli;
mod dispatch;
mod group_chat;
mod llm;
mod provider;
mod runtime;
mod skill;
mod storage;
mod tui;
mod types;
mod projects;
mod wechat;
mod watch;
mod web;

use clap::Parser;
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::from_default_env().add_directive(tracing::Level::WARN.into()))
        .without_time()
        .init();

    let cli = cli::Cli::parse();

    match cli.command {
        cli::Commands::Init { api_key, model, base_url } => {
            cli::cmd_init(api_key, model, base_url)?;
        }
        cli::Commands::Llm { command } => match command {
            cli::LlmCommands::List => cli::cmd_llm_list()?,
            cli::LlmCommands::Add { name } => cli::cmd_llm_add(name)?,
            cli::LlmCommands::Remove { name } => cli::cmd_llm_remove(&name)?,
            cli::LlmCommands::Default { name } => cli::cmd_llm_default(&name)?,
            cli::LlmCommands::Models { provider, command } => match command {
                cli::ModelCommands::List => cli::cmd_model_list(&provider)?,
                cli::ModelCommands::Add { model } => cli::cmd_model_add(&provider, &model)?,
                cli::ModelCommands::Remove { model } => cli::cmd_model_remove(&provider, &model)?,
                cli::ModelCommands::Set { model } => cli::cmd_model_set(&provider, &model)?,
            },
        },
        cli::Commands::Skill { command } => match command {
            cli::SkillCommands::List => cli::cmd_skill_list()?,
            cli::SkillCommands::Show { name } => cli::cmd_skill_show(&name)?,
            cli::SkillCommands::Add { name } => cli::cmd_skill_add(name)?,
            cli::SkillCommands::Remove { name } => cli::cmd_skill_remove(&name)?,
            cli::SkillCommands::Default { name } => cli::cmd_skill_default(&name)?,
            cli::SkillCommands::Search { query } => cli::cmd_skill_search(query).await?,
            cli::SkillCommands::Install { source } => cli::cmd_skill_install(source).await?,
        },
        cli::Commands::Run { input, provider, model, steps, resume } => {
            cli::cmd_run(input, provider, model, steps, resume).await?;
        }
        cli::Commands::Status { verbose } => {
            cli::cmd_status(verbose)?;
        }
        cli::Commands::Tui { provider, model, steps } => {
            let (api_key, api_model, base_url, opts, prov_name) = cli::resolve_provider(provider.as_deref())?;
            let model = model.unwrap_or(api_model);
            tui::run_tui_service(api_key, model, base_url, opts, prov_name, steps).await?;
        }
        cli::Commands::Web { provider, model, steps, port, wechat_token, wechat } => {
            let (api_key, api_model, base_url, opts, prov_name) = cli::resolve_provider(provider.as_deref())?;
            let model = model.unwrap_or(api_model);
            let cfg = web::WebConfig {
                api_key, model, base_url, options: opts, provider_name: prov_name,
                max_steps: steps, port,
                wechat_token: wechat_token.unwrap_or_default(),
                wechat,
            };
            web::run_web(cfg).await?;
        }
        cli::Commands::Watch { paths, recursive, debounce, patterns, excludes, cmd, format, json } => {
            let opts = watch::WatchOpts {
                paths,
                recursive,
                debounce_ms: debounce,
                patterns,
                excludes,
                cmd,
                json,
                format,
            };
            println!("🔍 File Watcher");
            watch::run_watch(opts).await?;
        }
    }

    Ok(())
}
