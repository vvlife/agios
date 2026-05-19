use std::collections::HashMap;
use std::path::PathBuf;

use anyhow::Result;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Agent {
    pub name: String,
    pub description: String,
    pub skills: Vec<String>,
}

fn agents_dir() -> PathBuf {
    let home = dirs::home_dir().expect("home dir");
    let dir = home.join(".agios").join("agents");
    std::fs::create_dir_all(&dir).ok();
    dir
}

fn agent_path(name: &str) -> PathBuf {
    agents_dir().join(format!("{}.json", name))
}

pub fn load_agents() -> Vec<Agent> {
    let dir = agents_dir();
    let mut agents = Vec::new();
    if !dir.exists() {
        return agents;
    }
    if let Ok(entries) = std::fs::read_dir(&dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|s| s.to_str()) == Some("json") {
                if let Ok(content) = std::fs::read_to_string(&path) {
                    if let Ok(agent) = serde_json::from_str::<Agent>(&content) {
                        agents.push(agent);
                    }
                }
            }
        }
    }
    agents.sort_by(|a, b| a.name.cmp(&b.name));
    agents
}

pub fn load_agent(name: &str) -> Result<Agent> {
    let path = agent_path(name);
    let content = std::fs::read_to_string(&path)?;
    Ok(serde_json::from_str(&content)?)
}

pub fn save_agent(agent: &Agent) -> Result<()> {
    let path = agent_path(&agent.name);
    let content = serde_json::to_string_pretty(agent)?;
    std::fs::write(path, content)?;
    Ok(())
}

pub fn delete_agent(name: &str) -> Result<()> {
    let path = agent_path(name);
    if path.exists() {
        std::fs::remove_file(path)?;
    }
    Ok(())
}

/// Get combined instructions for all skills equipped by an agent
pub fn get_agent_instructions(agent_name: &str) -> String {
    if let Ok(agent) = load_agent(agent_name) {
        let mut parts = Vec::new();
        for skill_name in &agent.skills {
            if let Ok(skill) = crate::skill::load_skill(skill_name) {
                if !skill.instructions.is_empty() {
                    parts.push(skill.instructions);
                }
            }
        }
        if parts.is_empty() {
            agent.description
        } else {
            parts.join("\n\n---\n\n")
        }
    } else {
        String::new()
    }
}

/// Build a map of agent_name → skill_names from disk
pub fn load_agent_skills_map() -> HashMap<String, Vec<String>> {
    let mut map = HashMap::new();
    for agent in load_agents() {
        map.insert(agent.name, agent.skills);
    }
    map
}
