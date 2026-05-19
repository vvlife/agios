use std::path::PathBuf;
use serde::{Serialize, Deserialize};

const ARTIFACTS_DIR: &str = "artifacts";

fn root(agios_dir: &PathBuf) -> PathBuf {
    agios_dir.join("data").join(ARTIFACTS_DIR)
}

fn now() -> String {
    chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string()
}

#[derive(Serialize, Deserialize, Clone)]
pub struct VersionMeta {
    pub version: u32,
    pub created_at: String,
    pub summary: String,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct ArtifactMeta {
    pub id: String,
    pub name: String,
    pub session_id: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    pub versions: Vec<VersionMeta>,
}

pub fn list(agios_dir: &PathBuf) -> Vec<ArtifactMeta> {
    let dir = root(agios_dir);
    if !dir.exists() { return vec![]; }
    let mut items: Vec<ArtifactMeta> = std::fs::read_dir(&dir).ok()
        .into_iter().flatten().filter_map(|e| e.ok())
        .filter(|e| e.path().is_dir())
        .filter_map(|e| {
            let p = e.path().join(".meta.json");
            std::fs::read_to_string(&p).ok()
                .and_then(|s| serde_json::from_str(&s).ok())
        })
        .collect();
    items.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
    items
}

pub fn get(agios_dir: &PathBuf, id: &str) -> Result<ArtifactMeta, String> {
    let p = root(agios_dir).join(id).join(".meta.json");
    let s = std::fs::read_to_string(&p).map_err(|_| "Artifact not found".to_string())?;
    serde_json::from_str(&s).map_err(|e| e.to_string())
}

pub fn create(agios_dir: &PathBuf, name: &str, session_id: Option<&str>, content: &str) -> Result<ArtifactMeta, String> {
    let dir = root(agios_dir);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let id = uuid::Uuid::new_v4().to_string();
    let adir = dir.join(&id);
    std::fs::create_dir_all(&adir).map_err(|e| e.to_string())?;
    let ts = now();
    let vmeta = VersionMeta { version: 1, created_at: ts.clone(), summary: String::new() };
    let meta = ArtifactMeta {
        id: id.clone(),
        name: name.to_string(),
        session_id: session_id.map(|s| s.to_string()),
        created_at: ts.clone(),
        updated_at: ts,
        versions: vec![vmeta],
    };
    std::fs::write(adir.join(".meta.json"), serde_json::to_string_pretty(&meta).unwrap()).map_err(|e| e.to_string())?;
    std::fs::write(adir.join("v1.html"), content).map_err(|e| e.to_string())?;
    Ok(meta)
}

pub fn save_version(agios_dir: &PathBuf, id: &str, content: &str, summary: &str) -> Result<ArtifactMeta, String> {
    let dir = root(agios_dir).join(id);
    let mp = dir.join(".meta.json");
    let mut meta: ArtifactMeta = serde_json::from_str(&std::fs::read_to_string(&mp).map_err(|_| "Artifact not found")?)
        .map_err(|e| e.to_string())?;
    let next = meta.versions.len() as u32 + 1;
    let ts = now();
    meta.versions.push(VersionMeta { version: next, created_at: ts.clone(), summary: summary.to_string() });
    meta.updated_at = ts;
    std::fs::write(&mp, serde_json::to_string_pretty(&meta).unwrap()).map_err(|e| e.to_string())?;
    std::fs::write(dir.join(format!("v{}.html", next)), content).map_err(|e| e.to_string())?;
    Ok(meta)
}

pub fn get_latest_content(agios_dir: &PathBuf, id: &str) -> Result<String, String> {
    let meta = get(agios_dir, id)?;
    let latest = meta.versions.last().ok_or("No versions")?;
    let p = root(agios_dir).join(id).join(format!("v{}.html", latest.version));
    std::fs::read_to_string(&p).map_err(|e| e.to_string())
}

pub fn get_version_content(agios_dir: &PathBuf, id: &str, version: u32) -> Result<String, String> {
    let p = root(agios_dir).join(id).join(format!("v{}.html", version));
    std::fs::read_to_string(&p).map_err(|_| "Version not found".to_string())
}

pub fn update(agios_dir: &PathBuf, id: &str, name: &str) -> Result<ArtifactMeta, String> {
    let dir = root(agios_dir).join(id);
    let mp = dir.join(".meta.json");
    let mut meta: ArtifactMeta = serde_json::from_str(&std::fs::read_to_string(&mp).map_err(|_| "Artifact not found")?)
        .map_err(|e| e.to_string())?;
    meta.name = name.to_string();
    meta.updated_at = now();
    std::fs::write(&mp, serde_json::to_string_pretty(&meta).unwrap()).map_err(|e| e.to_string())?;
    Ok(meta)
}

pub fn delete(agios_dir: &PathBuf, id: &str) -> Result<(), String> {
    let dir = root(agios_dir).join(id);
    if dir.exists() {
        std::fs::remove_dir_all(&dir).map_err(|e| e.to_string())?;
    }
    Ok(())
}

pub fn auto_name(session_id: &Option<String>, idx: usize) -> String {
    if let Some(sid) = session_id {
        let short = if sid.len() > 8 { &sid[..8] } else { sid };
        format!("Generation-{}-{}", short, idx)
    } else {
        format!("Generation-{}", idx)
    }
}
