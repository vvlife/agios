use std::path::PathBuf;

use anyhow::Result;
use serde::{Deserialize, Serialize};

use crate::types::ToolDef;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Skill {
    pub name: String,
    pub description: String,
    pub instructions: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tools: Vec<ToolDef>,
    #[serde(default)]
    pub default: bool,
}

pub fn skills_dir() -> PathBuf {
    let home = dirs::home_dir().expect("home dir");
    let dir = home.join(".agios").join("skills");
    std::fs::create_dir_all(&dir).ok();
    dir
}

pub fn skill_path(name: &str) -> PathBuf {
    skills_dir().join(format!("{}.json", name))
}

pub fn load_skills() -> Result<Vec<Skill>> {
    let dir = skills_dir();
    let mut skills = Vec::new();
    if !dir.exists() {
        return Ok(skills);
    }
    for entry in std::fs::read_dir(&dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.extension().and_then(|s| s.to_str()) == Some("json") {
            if let Ok(content) = std::fs::read_to_string(&path) {
                if let Ok(skill) = serde_json::from_str::<Skill>(&content) {
                    skills.push(skill);
                }
            }
        }
    }
    skills.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(skills)
}

pub fn load_skill(name: &str) -> Result<Skill> {
    let path = skill_path(name);
    let content = std::fs::read_to_string(&path)?;
    Ok(serde_json::from_str(&content)?)
}

pub fn save_skill(skill: &Skill) -> Result<()> {
    let path = skill_path(&skill.name);
    let content = serde_json::to_string_pretty(skill)?;
    std::fs::write(&path, content)?;
    Ok(())
}

pub fn delete_skill(name: &str) -> Result<()> {
    let path = skill_path(name);
    if path.exists() {
        std::fs::remove_file(&path)?;
    }
    Ok(())
}

pub fn get_default_skill(skills: &[Skill]) -> Option<&Skill> {
    skills.iter().find(|s| s.default).or_else(|| skills.first())
}

pub fn display_skills(skills: &[Skill]) {
    if skills.is_empty() {
        println!("  (no skills configured)");
        println!("  Use `agios skill add` to create one.");
        return;
    }
    for (i, s) in skills.iter().enumerate() {
        let def = if s.default { " ← default" } else { "" };
        println!("  {}. {}{}", i + 1, s.name, def);
        println!("     {}", s.description);
        if !s.tools.is_empty() {
            println!("     Tools: {}", s.tools.iter().map(|t| t.function.name.as_str()).collect::<Vec<_>>().join(", "));
        }
    }
}
