use std::sync::Arc;

use anyhow::Result;
use serde::{Deserialize, Serialize};

use crate::llm::{LLMProvider, OpenAIProvider};
use crate::provider::ProviderOptions;
use crate::runtime::AgentRuntime;
use crate::storage::Storage;
use crate::types::*;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlanStep {
    pub id: usize,
    pub description: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct StepResult {
    pub step: PlanStep,
    pub success: bool,
    pub output: String,
    pub stats: serde_json::Value,
}

#[derive(Debug, Clone, Serialize)]
pub struct DispatchResult {
    pub plan: Vec<PlanStep>,
    pub step_results: Vec<StepResult>,
    pub final_output: String,
    pub stats: DispatchStats,
}

#[derive(Debug, Clone, Serialize)]
pub struct DispatchStats {
    pub total_steps: usize,
    pub successful_steps: usize,
    pub total_tokens: u32,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type")]
pub enum DispatchStreamEvent {
    Plan { steps: Vec<PlanStep> },
    StepStart { step: PlanStep },
    Thinking { step_id: usize, message: String },
    StepResult(StepResult),
    Final { output: String, preview_html: Option<String> },
    Error { message: String },
}

pub struct DispatchRuntime {
    api_key: String,
    model: String,
    base_url: String,
    provider_name: String,
    options: ProviderOptions,
    storage: Arc<Storage>,
    pub agent_instructions: String,
}

impl DispatchRuntime {
    pub fn new(
        api_key: String,
        model: String,
        base_url: String,
        provider_name: String,
        options: ProviderOptions,
        storage: Arc<Storage>,
    ) -> Self {
        Self { api_key, model, base_url, provider_name, options, storage, agent_instructions: String::new() }
    }

    pub fn with_agent(mut self, instructions: &str) -> Self {
        self.agent_instructions = instructions.to_string();
        self
    }

    pub fn make_provider(&self) -> Box<OpenAIProvider> {
        Box::new(OpenAIProvider::new(
            self.api_key.clone(),
            self.model.clone(),
            self.base_url.clone(),
            self.provider_name.clone(),
            self.options.clone(),
        ))
    }

    pub async fn create_plan(&self, input: &str) -> Result<Vec<PlanStep>> {
        let provider = self.make_provider();
        let mut system = String::new();
        if !self.agent_instructions.is_empty() {
            system.push_str(&format!("AGENT ROLE: {}\n\n", self.agent_instructions));
        }
        system.push_str("You are a planner agent. Break the user's request into concrete executable steps.

Output format (use NO tools, just output the plan):
## Plan
1. First step description
2. Second step description
3. Third step description

Each step must be a single self-contained action an executor agent can accomplish using file read/write, shell commands, web fetch, and think tools.

If the request is simple (e.g. just asking a question), output a single step that covers the entire request.");
        let messages = vec![
            Message::system(&system),
            Message::user(format!("Break this into steps:\n\n{}", input)),
        ];
        let response = provider.chat(&messages, &[]).await?;
        let content = response.content.as_deref().unwrap_or("");

        let mut steps: Vec<PlanStep> = Vec::new();
        for line in content.lines() {
            let t = line.trim();
            if t.is_empty() || t.starts_with('#') || t.starts_with('*') {
                continue;
            }
            let mut chars = t.chars();
            let mut num_s = String::new();
            while let Some(c) = chars.next() {
                if c.is_ascii_digit() {
                    num_s.push(c);
                } else if c == '.' || c == ')' {
                    break;
                } else {
                    num_s.clear();
                    break;
                }
            }
            if !num_s.is_empty() {
                let desc = chars.as_str().trim();
                if !desc.is_empty() {
                    steps.push(PlanStep { id: steps.len() + 1, description: desc.to_string() });
                }
            }
        }
        if steps.is_empty() {
            let meaningful: Vec<&str> = content.lines().filter(|l| l.trim().len() > 15).collect();
            if let Some(&first) = meaningful.first() {
                steps.push(PlanStep { id: 1, description: first.trim().to_string() });
            } else {
                steps.push(PlanStep { id: 1, description: input.to_string() });
            }
        }
        Ok(steps)
    }

    pub async fn execute_step(&self, description: &str, previous_context: &str, step_id: usize, dispatch_tx: &tokio::sync::mpsc::Sender<DispatchStreamEvent>) -> Result<(String, serde_json::Value)> {
        let mut config = AgentConfig {
            model: self.model.clone(),
            ..Default::default()
        };
        let role_prefix = if self.agent_instructions.is_empty() {
            String::new()
        } else {
            format!("[Agent Role: {}]\n\n", self.agent_instructions)
        };
        let context = if previous_context.is_empty() {
            format!("{}Your task:\n\n{}\n\nUse your tools to accomplish this completely. Report what you did and the results.", role_prefix, description)
        } else {
            format!("{}Your task:\n\n{}\n\nPrevious steps already completed:\n{}\n\nUse the results above as context. Use your tools to accomplish this completely. Report what you did and the results.", role_prefix, description, previous_context)
        };
        config.system_prompt = context.clone();
        let provider = self.make_provider();
        let (progress_tx, mut progress_rx) = tokio::sync::mpsc::channel::<String>(64);
        let forward_tx = dispatch_tx.clone();
        let forward_step = step_id;
        tokio::spawn(async move {
            while let Some(msg) = progress_rx.recv().await {
                forward_tx.send(DispatchStreamEvent::Thinking { step_id: forward_step, message: msg }).await.ok();
            }
        });
        let mut rt = AgentRuntime::new(config, provider, self.storage.clone()).with_progress(progress_tx);
        let result = rt.run(&context).await?;
        Ok((result, rt.stats()))
    }

    pub async fn compile_results(&self, input: &str, results: &[StepResult]) -> Result<String> {
        let provider = self.make_provider();
        let mut summary = String::new();
        let mut html_files: Vec<String> = Vec::new();
        for (i, r) in results.iter().enumerate() {
            // Track HTML file paths from step output
            for line in r.output.lines() {
                if line.contains(".html") && line.contains("Wrote") {
                    if let Some(path) = line.split(" to ").nth(1) {
                        let path = path.trim();
                        if path.ends_with(".html") && !html_files.contains(&path.to_string()) {
                            html_files.push(path.to_string());
                        }
                    }
                }
            }
            summary.push_str(&format!("Step {}: {}\nStatus: {}\nOutput:\n{}\n\n",
                i + 1, r.step.description,
                if r.success { "SUCCESS" } else { "FAILED" },
                r.output));
        }
        // Read generated HTML files and append to summary
        for path in &html_files {
            if let Ok(content) = std::fs::read_to_string(path) {
                summary.push_str(&format!("Generated file {}:\n```html\n{}\n```\n\n", path, content));
            }
        }
        let messages = vec![
            Message::system("You are a compiler. Synthesize the execution results into a clear, complete final answer for the user. Include key facts, code, and results."),
            Message::user(format!("Original request:\n{}\n\nExecution results:\n{}", input, summary)),
        ];
        let response = provider.chat(&messages, &[]).await?;
        Ok(response.content.unwrap_or_else(|| "No output generated.".into()))
    }

    fn scan_html_outputs(&self) -> Option<String> {
        let dirs = [".", "/tmp"];
        let mut all_html = String::new();
        for dir in &dirs {
            if let Ok(entries) = std::fs::read_dir(dir) {
                for entry in entries.flatten() {
                    let path = entry.path();
                    if path.extension().and_then(|s| s.to_str()) == Some("html") {
                        if let Ok(content) = std::fs::read_to_string(&path) {
                            if content.contains("<html") || content.contains("<!DOCTYPE") {
                                all_html.push_str(&format!("<!-- {} -->\n", path.display()));
                                all_html.push_str(&content);
                                all_html.push_str("\n\n");
                            }
                        }
                    }
                }
            }
        }
        if all_html.is_empty() { None } else { Some(all_html) }
    }

    pub async fn run_streamed(&self, input: &str, tx: tokio::sync::mpsc::Sender<DispatchStreamEvent>) -> Result<()> {
        let plan = match self.create_plan(input).await {
            Ok(p) => p,
            Err(e) => {
                tx.send(DispatchStreamEvent::Error { message: format!("Plan failed: {}", e) }).await.ok();
                return Ok(());
            }
        };
        tx.send(DispatchStreamEvent::Plan { steps: plan.clone() }).await.ok();

        let mut step_results = Vec::new();
        let mut context = String::new();
        for step in &plan {
            tx.send(DispatchStreamEvent::StepStart { step: step.clone() }).await.ok();
            match self.execute_step(&step.description, &context, step.id, &tx).await {
                Ok((output, stats)) => {
                    context.push_str(&format!("Step {}: {}\nOutput: {}\n\n", step.id, step.description, output));
                    let sr = StepResult { step: step.clone(), success: true, output, stats };
                    tx.send(DispatchStreamEvent::StepResult(sr.clone())).await.ok();
                    step_results.push(sr);
                }
                Err(e) => {
                    let sr = StepResult { step: step.clone(), success: false, output: format!("Error: {}", e), stats: serde_json::json!({}) };
                    tx.send(DispatchStreamEvent::StepResult(sr.clone())).await.ok();
                    step_results.push(sr);
                }
            }
        }

        match self.compile_results(input, &step_results).await {
            Ok(output) => {
                let output = if output.trim().is_empty() {
                    let parts: Vec<String> = step_results.iter()
                        .filter(|r| r.success)
                        .map(|r| r.output.clone())
                        .collect();
                    if parts.is_empty() {
                        "Done. No output was generated.".into()
                    } else {
                        parts.join("\n\n")
                    }
                } else {
                    output
                };
                let preview_html = scan_html_dirs(&[".", "/tmp"]);
                tx.send(DispatchStreamEvent::Final { output, preview_html }).await.ok();
            }
            Err(e) => {
                tx.send(DispatchStreamEvent::Error { message: format!("Compilation failed: {}", e) }).await.ok();
            }
        }
        Ok(())
    }
}

fn scan_html_dirs(dirs: &[&str]) -> Option<String> {
    let mut all_html = String::new();
    for dir in dirs {
        scan_dir_recursive(std::path::Path::new(dir), &mut all_html, 0);
    }
    if all_html.is_empty() { None } else { Some(all_html) }
}

fn scan_dir_recursive(dir: &std::path::Path, acc: &mut String, depth: usize) {
    if depth > 3 { return; }
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                if !path.file_name().map_or(true, |n| n.to_string_lossy().starts_with('.')) {
                    scan_dir_recursive(&path, acc, depth + 1);
                }
            } else if path.extension().and_then(|s| s.to_str()) == Some("html") {
                if let Ok(content) = std::fs::read_to_string(&path) {
                    if content.contains("<html") || content.contains("<!DOCTYPE") {
                        acc.push_str(&format!("<!-- {} -->\n", path.display()));
                        acc.push_str(&content);
                        acc.push_str("\n\n");
                    }
                }
            }
        }
    }
}
