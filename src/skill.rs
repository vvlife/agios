use std::path::PathBuf;

use anyhow::Result;
use serde::{Deserialize, Serialize};

use crate::types::ToolDef;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkillCatalogItem {
    pub name: String,
    pub description: String,
    pub source: String,
    pub url: String,
}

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

/// Import a skill from a URL (HTTP/HTTPS or raw GitHub URL).
/// The URL must return a valid Skill JSON.
pub async fn import_from_url(url: &str) -> Result<Skill> {
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(30))
        .build()?;
    let resp = client.get(url).send().await?;
    if !resp.status().is_success() {
        anyhow::bail!("HTTP {}: {}", resp.status(), url);
    }
    let bytes = resp.bytes().await?;
    let mut skill: Skill = serde_json::from_slice(&bytes)?;
    // Deduplicate: if a skill with the same name exists, append a suffix
    let existing = load_skills()?;
    let mut name = skill.name.clone();
    if existing.iter().any(|s| s.name == name) {
        let mut i = 2;
        while existing.iter().any(|s| s.name == format!("{}-{}", name, i)) {
            i += 1;
        }
        name = format!("{}-{}", name, i);
        skill.name = name;
    }
    save_skill(&skill)?;
    Ok(skill)
}

/// Search GitHub for AGIOS skill JSON files.
/// Uses the GitHub search API (public, unauthenticated).
pub async fn search_github(query: &str) -> Result<Vec<SkillCatalogItem>> {
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(15))
        .build()?;
    let url = format!(
        "https://api.github.com/search/code?q={}+extension:json+agios+skill&per_page=20",
        urlencoding(&query)
    );
    let resp = client
        .get(&url)
        .header("User-Agent", "agios/0.1")
        .header("Accept", "application/vnd.github.v3+json")
        .send()
        .await?;
    if !resp.status().is_success() {
        // If search fails (e.g. rate limited), return empty
        return Ok(Vec::new());
    }
    let data: serde_json::Value = resp.json().await?;
    let items = data["items"].as_array().ok_or_else(|| anyhow::anyhow!("Unexpected GitHub response"))?;
    let mut results = Vec::new();
    for item in items {
        let path = item["path"].as_str().unwrap_or("");
        let repo_full = item["repository"]["full_name"].as_str().unwrap_or("unknown");
        let _html_url = item["html_url"].as_str().unwrap_or("");
        // Derive a name from the filename (strip .json)
        let name = path.rsplit('/').next()
            .and_then(|f| f.strip_suffix(".json"))
            .unwrap_or(path);
        // Try to fetch the raw file to get the description
        let raw_url = format!("https://raw.githubusercontent.com/{}/main/{}", repo_full, path);
        let desc = fetch_skill_description(&raw_url).await.unwrap_or_default();
        results.push(SkillCatalogItem {
            name: name.to_string(),
            description: desc,
            source: repo_full.to_string(),
            url: raw_url,
        });
    }
    Ok(results)
}

async fn fetch_skill_description(url: &str) -> Result<String> {
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(5))
        .build()?;
    let resp = client.get(url).header("User-Agent", "agios/0.1").send().await?;
    let bytes = resp.bytes().await?;
    let skill: Skill = serde_json::from_slice(&bytes)?;
    Ok(skill.description)
}

fn urlencoding(s: &str) -> String {
    s.chars().map(|c| match c {
        'a'..='z' | 'A'..='Z' | '0'..='9' | '-' | '_' | '.' | '~' => c.to_string(),
        ' ' => "+".to_string(),
        _ => format!("%{:02X}", c as u8),
    }).collect()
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
