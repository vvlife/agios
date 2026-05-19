use std::path::PathBuf;
use serde::{Serialize, Deserialize};

const PROJECTS_DIR: &str = "projects";

fn projects_root(agios_dir: &PathBuf) -> PathBuf {
    agios_dir.join("data").join(PROJECTS_DIR)
}

fn github_config_path(agios_dir: &PathBuf) -> PathBuf {
    agios_dir.join("data").join("github.json")
}

fn supabase_config_path(agios_dir: &PathBuf) -> PathBuf {
    agios_dir.join("data").join("supabase.json")
}

// ── Global Configs ──

#[derive(Serialize, Deserialize, Clone, Default)]
pub struct GitHubConfig {
    pub token: String,
    pub default_repo: String,
    pub default_branch: String,
    #[serde(default)]
    pub client_id: String,
    #[serde(default)]
    pub client_secret: String,
}

pub fn get_github_config(agios_dir: &PathBuf) -> GitHubConfig {
    let path = github_config_path(agios_dir);
    std::fs::read_to_string(&path).ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn set_github_config(agios_dir: &PathBuf, token: &str, repo: &str, branch: &str, client_id: &str, client_secret: &str) -> GitHubConfig {
    let config = GitHubConfig {
        token: token.to_string(),
        default_repo: repo.to_string(),
        default_branch: if branch.is_empty() { "main".into() } else { branch.to_string() },
        client_id: client_id.to_string(),
        client_secret: client_secret.to_string(),
    };
    std::fs::write(github_config_path(agios_dir), serde_json::to_string_pretty(&config).unwrap()).ok();
    config
}

pub async fn github_web_flow_exchange_code(client_id: &str, client_secret: &str, code: &str) -> Result<String, String> {
    let client = reqwest::Client::new();
    let resp = client.post("https://github.com/login/oauth/access_token")
        .header("Accept", "application/json")
        .form(&[
            ("client_id", client_id),
            ("client_secret", client_secret),
            ("code", code),
        ])
        .send().await
        .map_err(|e| format!("GitHub token exchange error: {}", e))?;

    let data: serde_json::Value = resp.json().await.map_err(|_| "Invalid response".to_string())?;

    if let Some(token) = data["access_token"].as_str() {
        return Ok(token.to_string());
    }
    if let Some(error) = data["error"].as_str() {
        return Err(format!("GitHub auth error: {}", error));
    }
    Err("unknown".into())
}

#[derive(Serialize, Deserialize)]
pub struct DeviceFlowResponse {
    pub device_code: String,
    pub user_code: String,
    pub verification_uri: String,
    pub interval: u64,
}

pub async fn github_device_flow_start(client_id: &str) -> Result<DeviceFlowResponse, String> {
    let client = reqwest::Client::new();
    let resp = client.post("https://github.com/login/device/code")
        .header("Accept", "application/json")
        .form(&[("client_id", client_id)])
        .send().await
        .map_err(|e| format!("GitHub device flow error: {}", e))?;

    let data: serde_json::Value = resp.json().await.map_err(|_| "Invalid response".to_string())?;
    Ok(DeviceFlowResponse {
        device_code: data["device_code"].as_str().unwrap_or("").to_string(),
        user_code: data["user_code"].as_str().unwrap_or("").to_string(),
        verification_uri: data["verification_uri"].as_str().unwrap_or("https://github.com/login/device").to_string(),
        interval: data["interval"].as_u64().unwrap_or(5),
    })
}

pub async fn github_device_flow_poll(client_id: &str, device_code: &str) -> Result<String, String> {
    let client = reqwest::Client::new();
    let resp = client.post("https://github.com/login/oauth/access_token")
        .header("Accept", "application/json")
        .form(&[
            ("client_id", client_id),
            ("device_code", device_code),
            ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
        ])
        .send().await
        .map_err(|e| format!("GitHub token poll error: {}", e))?;

    let data: serde_json::Value = resp.json().await.map_err(|_| "Invalid response".to_string())?;

    if let Some(token) = data["access_token"].as_str() {
        return Ok(token.to_string());
    }
    if let Some(error) = data["error"].as_str() {
        if error == "authorization_pending" || error == "slow_down" {
            return Err("pending".into());
        }
        return Err(format!("GitHub auth error: {}", error));
    }
    Err("unknown".into())
}

pub async fn github_create_repo(token: &str, name: &str) -> Result<String, String> {
    let client = reqwest::Client::new();
    let body = serde_json::json!({
        "name": name,
        "private": false,
        "auto_init": true,
    });
    let resp = client.post("https://api.github.com/user/repos")
        .header("Authorization", format!("Bearer {}", token))
        .header("User-Agent", "agios")
        .header("Accept", "application/vnd.github.v3+json")
        .json(&body)
        .send().await
        .map_err(|e| format!("GitHub API error: {}", e))?;

    let status = resp.status();
    let data: serde_json::Value = resp.json().await.map_err(|_| "Invalid response".to_string())?;

    if status.is_success() {
        let full = data["full_name"].as_str().unwrap_or(name);
        Ok(format!("Created repo {}", full))
    } else {
        let msg = data["message"].as_str().unwrap_or("unknown");
        if status == 422 && msg.contains("already exists") {
            Ok(format!("Repo {} already exists", name))
        } else {
            Err(format!("GitHub create repo failed ({}): {}", status, msg))
        }
    }
}

pub async fn github_push_file(token: &str, repo: &str, branch: &str, path: &str, content: &str) -> Result<String, String> {
    let client = reqwest::Client::new();
    let api_url = format!("https://api.github.com/repos/{}/contents/{}", repo, path);

    // Check if file exists (get SHA)
    let sha = match client.get(&api_url)
        .header("Authorization", format!("Bearer {}", token))
        .header("User-Agent", "agios")
        .query(&[("ref", branch)])
        .send().await
    {
        Ok(r) if r.status().is_success() => {
            r.json::<serde_json::Value>().await.ok()
                .and_then(|v| v["sha"].as_str().map(String::from))
        }
        _ => None,
    };

    use base64::Engine as _;
    let encoded = base64::engine::general_purpose::STANDARD.encode(content);

    let mut body = serde_json::json!({
        "message": format!("agios: update {}", path),
        "content": encoded,
        "branch": branch,
    });
    if let Some(s) = sha {
        body["sha"] = serde_json::json!(s);
    }

    let resp = client.put(&api_url)
        .header("Authorization", format!("Bearer {}", token))
        .header("User-Agent", "agios")
        .header("Accept", "application/vnd.github.v3+json")
        .json(&body)
        .send().await
        .map_err(|e| format!("GitHub API error: {}", e))?;

    let status = resp.status();
    let data: serde_json::Value = resp.json().await.map_err(|_| "Invalid response".to_string())?;

    if status.is_success() {
        Ok(format!("Pushed to {}/{} ({})", repo, path, branch))
    } else {
        let msg = data["message"].as_str().unwrap_or("unknown");
        if status == 422 && msg.contains("does not exist") {
            Err(format!("Repository '{repo}' not found. Create it first via GitHub or use the 'Create Repo' button."))
        } else {
            Err(format!("GitHub push failed ({}): {}", status, msg))
        }
    }
}

pub async fn github_pull_file(token: &str, repo: &str, branch: &str, path: &str) -> Result<String, String> {
    let client = reqwest::Client::new();
    let api_url = format!("https://api.github.com/repos/{}/contents/{}", repo, path);

    let resp = client.get(&api_url)
        .header("Authorization", format!("Bearer {}", token))
        .header("User-Agent", "agios")
        .query(&[("ref", branch)])
        .send().await
        .map_err(|e| format!("GitHub API error: {}", e))?;

    if !resp.status().is_success() {
        return Err(format!("GitHub pull failed: HTTP {}", resp.status()));
    }

    let data: serde_json::Value = resp.json().await.map_err(|_| "Invalid response".to_string())?;
    let b64 = data["content"].as_str().unwrap_or("");
    let cleaned = b64.replace('\n', "").replace('\r', "").replace(' ', "");
    use base64::Engine as _;
    let bytes = base64::engine::general_purpose::STANDARD.decode(&cleaned).map_err(|e| format!("Base64 decode: {}", e))?;
    String::from_utf8(bytes).map_err(|e| e.to_string())
}

// ── Supabase (Universal) ──

#[derive(Serialize, Deserialize, Clone, Default)]
pub struct SupabaseConfig {
    pub url: String,
    pub anon_key: String,
    pub service_key: String,
    #[serde(default)]
    pub client_id: String,
    #[serde(default)]
    pub client_secret: String,
    #[serde(default)]
    pub mgmt_token: String,
}

pub fn get_supabase_config(agios_dir: &PathBuf) -> SupabaseConfig {
    let path = supabase_config_path(agios_dir);
    std::fs::read_to_string(&path).ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn set_supabase_config(agios_dir: &PathBuf, url: &str, anon_key: &str, service_key: &str, client_id: &str, client_secret: &str, mgmt_token: &str) -> SupabaseConfig {
    let config = SupabaseConfig {
        url: url.trim_end_matches('/').to_string(),
        anon_key: anon_key.to_string(),
        service_key: service_key.to_string(),
        client_id: client_id.to_string(),
        client_secret: client_secret.to_string(),
        mgmt_token: mgmt_token.to_string(),
    };
    std::fs::write(supabase_config_path(agios_dir), serde_json::to_string_pretty(&config).unwrap()).ok();
    config
}

fn supabase_headers(config: &SupabaseConfig) -> reqwest::header::HeaderMap {
    use reqwest::header::*;
    let mut h = HeaderMap::new();
    h.insert("apikey", HeaderValue::from_str(&config.anon_key).unwrap());
    h.insert("Authorization", HeaderValue::from_str(&format!("Bearer {}", &config.anon_key)).unwrap());
    h.insert("Content-Type", HeaderValue::from_static("application/json"));
    h.insert("Prefer", HeaderValue::from_static("return=minimal"));
    h
}

pub async fn supabase_setup_table(config: &SupabaseConfig) -> Result<String, String> {
    let client = reqwest::Client::new();
    let sql = "
    create table if not exists public.project_files (
        id bigint generated always as identity primary key,
        project text not null,
        file text not null,
        version int not null,
        summary text default '',
        content text not null,
        updated_at text not null,
        unique(project, file, version)
    );
    ";

    // Try Management API database query endpoint (works with OAuth token)
    if !config.mgmt_token.is_empty() {
        let project_ref = config.url.trim_start_matches("https://").trim_end_matches(".supabase.co");
        let resp = client.post(&format!("https://api.supabase.com/v1/projects/{}/database/query", project_ref))
            .header("Accept", "application/json")
            .header("Authorization", format!("Bearer {}", config.mgmt_token))
            .header("Content-Type", "application/json")
            .json(&serde_json::json!({"query": sql}))
            .send().await
            .map_err(|e| format!("Supabase Management API error: {}", e))?;

        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        if status.is_success() {
            return Ok("Table ready".into());
        }
        return Err(format!("Supabase setup failed ({}): {}", status, text.chars().take(200).collect::<String>()));
    }

    // Fall back to REST API with service_role key
    if !config.service_key.is_empty() {
        let body = serde_json::json!({"query": sql});
        let url = format!("{}/rest/v1/sql", config.url);
        let resp = client.post(&url)
            .header("apikey", &config.service_key)
            .header("Authorization", format!("Bearer {}", &config.service_key))
            .header("Content-Type", "application/json")
            .json(&body)
            .send().await
            .map_err(|e| format!("Supabase API error: {}", e))?;

        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        if status.is_success() {
            return Ok("Table ready".into());
        }
        return Err(format!("Supabase setup failed ({}): {}", status, text.chars().take(200).collect::<String>()));
    }

    Err("Service role key required to create tables. Get it from your Supabase dashboard: Project Settings → API → service_role key".into())
}

pub async fn supabase_sync_up(agios_dir: &PathBuf) -> Result<String, String> {
    let config = get_supabase_config(agios_dir);
    if config.url.is_empty() || config.anon_key.is_empty() {
        return Err("Supabase not configured".into());
    }
    let client = reqwest::Client::new();
    let projects = list_projects(agios_dir);
    let mut count = 0u32;
    let mut errors = Vec::new();

    for p in &projects {
        let files = list_files(agios_dir, &p.name).unwrap_or_default();
        for f in &files {
            if let Some(lv) = f.versions.last() {
                if let Ok(content) = get_version_content(agios_dir, &p.name, &f.name, lv.version) {
                    let body = serde_json::json!({
                        "project": p.name,
                        "file": f.name,
                        "version": lv.version,
                        "summary": lv.summary,
                        "content": content,
                        "updated_at": p.updated_at,
                    });
                    let url = format!("{}/rest/v1/project_files", config.url);
                    let resp = client.post(&url)
                        .headers(supabase_headers(&config))
                        .json(&body)
                        .send().await;
                    match resp {
                        Ok(r) if r.status().is_success() || r.status().as_u16() == 201 => count += 1,
                        Ok(r) => errors.push(format!("{}: HTTP {}", f.name, r.status())),
                        Err(e) => errors.push(format!("{}: {}", f.name, e)),
                    }
                }
            }
        }
    }
    let mut msg = format!("Synced {} file(s) to Supabase", count);
    if !errors.is_empty() {
        msg.push_str(&format! (", {} error(s). First: {}", errors.len(), errors[0]));
    }
    Ok(msg)
}

pub async fn supabase_sync_down(agios_dir: &PathBuf) -> Result<String, String> {
    let config = get_supabase_config(agios_dir);
    if config.url.is_empty() || config.anon_key.is_empty() {
        return Err("Supabase not configured".into());
    }
    let client = reqwest::Client::new();
    let url = format!("{}/rest/v1/project_files?order=project,file,version.desc", config.url);
    let resp = client.get(&url)
        .headers(supabase_headers(&config))
        .send().await
        .map_err(|e| format!("Supabase error: {}", e))?;

    let status = resp.status();
    if !status.is_success() {
        let text = resp.text().await.unwrap_or_default();
        if text.contains("relation") && text.contains("does not exist") {
            return Err("Table 'project_files' not found. Click 'Setup Table' to create it.".into());
        }
        return Err(format!("Supabase query failed ({}): {}", status, text.chars().take(100).collect::<String>()));
    }

    let rows: Vec<serde_json::Value> = resp.json().await.map_err(|_| "Invalid response".to_string())?;
    let mut restored = 0u32;

    for row in &rows {
        let project = row["project"].as_str().unwrap_or("");
        let file = row["file"].as_str().unwrap_or("");
        let content = row["content"].as_str().unwrap_or("");
        let summary = row["summary"].as_str().unwrap_or("");
        if project.is_empty() || file.is_empty() || content.is_empty() { continue; }

        let pdir = projects_root(agios_dir).join(project);
        if !pdir.exists() {
            std::fs::create_dir_all(&pdir).ok();
            let meta = ProjectMeta {
                name: project.to_string(),
                description: "Synced from Supabase".into(),
                created_at: now(),
                updated_at: now(),
            };
            write_project_meta(agios_dir, &meta).ok();
        }

        let fdir = pdir.join(file);
        if !fdir.exists() {
            create_file(agios_dir, project, file, content, summary).ok();
        } else {
            // Only save if version doesn't already exist locally
            let already = list_files(agios_dir, project).ok()
                .and_then(|files| files.into_iter().find(|f| f.name == file))
                .map(|fm| fm.versions.iter().any(|v| v.summary == summary && v.created_at.starts_with(&row["updated_at"].as_str().unwrap_or("").chars().take(10).collect::<String>())))
                .unwrap_or(false);
            if !already {
                save_version(agios_dir, project, file, content, summary).ok();
            }
        }
        restored += 1;
    }
    Ok(format!("Restored {} file(s) from Supabase", restored))
}

// ── Supabase OAuth & Management API ──

pub async fn supabase_oauth_exchange_code(client_id: &str, client_secret: &str, code: &str, redirect_uri: &str) -> Result<(String, String), String> {
    let client = reqwest::Client::new();
    let auth = base64_encode(&format!("{}:{}", client_id, client_secret));
    let resp = client.post("https://api.supabase.com/v1/oauth/token")
        .header("Accept", "application/json")
        .header("Authorization", format!("Basic {}", auth))
        .form(&[
            ("grant_type", "authorization_code"),
            ("code", code),
            ("redirect_uri", redirect_uri),
        ])
        .send().await
        .map_err(|e| format!("Supabase token exchange error: {}", e))?;

    let data: serde_json::Value = resp.json().await.map_err(|_| "Invalid response".to_string())?;

    if let Some(token) = data["access_token"].as_str() {
        let refresh = data["refresh_token"].as_str().unwrap_or("");
        return Ok((token.to_string(), refresh.to_string()));
    }
    if let Some(error) = data["error"].as_str() {
        return Err(format!("Supabase OAuth error: {}: {}", error, data["error_description"].as_str().unwrap_or("")));
    }
    Err("Unknown Supabase OAuth error".into())
}

pub async fn supabase_mgmt_list_projects(access_token: &str) -> Result<Vec<serde_json::Value>, String> {
    let client = reqwest::Client::new();
    let resp = client.get("https://api.supabase.com/v1/projects")
        .header("Accept", "application/json")
        .header("Authorization", format!("Bearer {}", access_token))
        .send().await
        .map_err(|e| format!("Supabase API error: {}", e))?;

    let data: Vec<serde_json::Value> = resp.json().await.map_err(|_| "Invalid response".to_string())?;
    Ok(data)
}

pub async fn supabase_mgmt_get_api_keys(access_token: &str, project_ref: &str) -> Result<Vec<serde_json::Value>, String> {
    let client = reqwest::Client::new();
    let resp = client.get(&format!("https://api.supabase.com/v1/projects/{}/api-keys", project_ref))
        .header("Accept", "application/json")
        .header("Authorization", format!("Bearer {}", access_token))
        .send().await
        .map_err(|e| format!("Supabase API error: {}", e))?;

    let status = resp.status();
    if !status.is_success() {
        let body = resp.text().await.unwrap_or_default();
        return Err(format!("Management API returned {}: {}", status, body.chars().take(200).collect::<String>()));
    }

    let data: Vec<serde_json::Value> = resp.json().await.map_err(|e| format!("Invalid response: {}", e))?;
    Ok(data)
}

fn base64_encode(input: &str) -> String {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD.encode(input.as_bytes())
}

// ── Project Meta ──

#[derive(Serialize, Deserialize, Clone)]
pub struct ProjectMeta {
    pub name: String,
    pub description: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct FileMeta {
    pub name: String,
    pub created_at: String,
    pub versions: Vec<VersionMeta>,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct VersionMeta {
    pub version: u32,
    pub created_at: String,
    pub summary: String,
}

fn now() -> String {
    chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string()
}

fn read_project_meta(agios_dir: &PathBuf, name: &str) -> Result<ProjectMeta, String> {
    let content = std::fs::read_to_string(projects_root(agios_dir).join(name).join(".meta.json"))
        .map_err(|_| "Project not found".to_string())?;
    serde_json::from_str(&content).map_err(|e| e.to_string())
}

fn write_project_meta(agios_dir: &PathBuf, meta: &ProjectMeta) -> Result<(), String> {
    std::fs::write(
        projects_root(agios_dir).join(&meta.name).join(".meta.json"),
        serde_json::to_string_pretty(meta).unwrap(),
    ).map_err(|e| e.to_string())
}

pub fn list_projects(agios_dir: &PathBuf) -> Vec<ProjectMeta> {
    let root = projects_root(agios_dir);
    if !root.exists() { return vec![]; }
    let mut projects: Vec<ProjectMeta> = std::fs::read_dir(&root).ok()
        .into_iter()
        .flatten()
        .filter_map(|e| e.ok())
        .map(|e| e.path().join(".meta.json"))
        .filter_map(|p| std::fs::read_to_string(&p).ok())
        .filter_map(|s| serde_json::from_str(&s).ok())
        .collect();
    projects.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
    projects
}

pub fn get_project(agios_dir: &PathBuf, name: &str) -> Result<ProjectMeta, String> {
    read_project_meta(agios_dir, name)
}

pub fn create_project(agios_dir: &PathBuf, name: &str, description: &str) -> Result<ProjectMeta, String> {
    let dir = projects_root(agios_dir).join(name);
    if dir.exists() { return Err("Project already exists".into()); }
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let meta = ProjectMeta {
        name: name.to_string(),
        description: description.to_string(),
        created_at: now(),
        updated_at: now(),
    };
    write_project_meta(agios_dir, &meta)?;
    Ok(meta)
}

pub fn delete_project(agios_dir: &PathBuf, name: &str) -> Result<(), String> {
    let dir = projects_root(agios_dir).join(name);
    if !dir.exists() { return Err("Project not found".into()); }
    std::fs::remove_dir_all(&dir).map_err(|e| e.to_string())
}

// ── File CRUD ──

pub fn list_files(agios_dir: &PathBuf, project: &str) -> Result<Vec<FileMeta>, String> {
    let dir = projects_root(agios_dir).join(project);
    if !dir.exists() { return Err("Project not found".into()); }
    let mut files: Vec<FileMeta> = std::fs::read_dir(&dir).map_err(|e| e.to_string())?
        .filter_map(|e| e.ok())
        .filter(|e| e.path().is_dir())
        .filter_map(|e| {
            let meta = e.path().join(".meta.json");
            std::fs::read_to_string(&meta).ok()
                .and_then(|s| serde_json::from_str(&s).ok())
        })
        .collect();
    files.sort_by(|a, b| b.created_at.cmp(&a.created_at));
    Ok(files)
}

pub fn create_file(agios_dir: &PathBuf, project: &str, name: &str, content: &str, summary: &str) -> Result<FileMeta, String> {
    let dir = projects_root(agios_dir).join(project).join(name);
    if dir.exists() { return Err("File already exists".into()); }
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let version = VersionMeta { version: 1, created_at: now(), summary: summary.to_string() };
    let meta = FileMeta { name: name.to_string(), created_at: now(), versions: vec![version] };
    std::fs::write(&dir.join(".meta.json"), serde_json::to_string_pretty(&meta).unwrap()).map_err(|e| e.to_string())?;
    std::fs::write(&dir.join("v1.html"), content).map_err(|e| e.to_string())?;
    touch_project(agios_dir, project);
    Ok(meta)
}

pub fn save_version(agios_dir: &PathBuf, project: &str, fname: &str, content: &str, summary: &str) -> Result<VersionMeta, String> {
    let dir = projects_root(agios_dir).join(project).join(fname);
    let meta_path = dir.join(".meta.json");
    let raw = std::fs::read_to_string(&meta_path).map_err(|_| "File not found".to_string())?;
    let mut meta: FileMeta = serde_json::from_str(&raw).map_err(|_| "Invalid meta".to_string())?;
    let new_ver = meta.versions.len() as u32 + 1;
    let vmeta = VersionMeta { version: new_ver, created_at: now(), summary: summary.to_string() };
    meta.versions.push(vmeta.clone());
    std::fs::write(&meta_path, serde_json::to_string_pretty(&meta).unwrap()).map_err(|e| e.to_string())?;
    std::fs::write(&dir.join(format!("v{}.html", new_ver)), content).map_err(|e| e.to_string())?;
    touch_project(agios_dir, project);
    Ok(vmeta)
}

pub fn get_version_content(agios_dir: &PathBuf, project: &str, fname: &str, version: u32) -> Result<String, String> {
    let path = projects_root(agios_dir).join(project).join(fname).join(format!("v{}.html", version));
    std::fs::read_to_string(&path).map_err(|_| "Version not found".into())
}

pub fn get_latest_version_content(agios_dir: &PathBuf, project: &str, fname: &str) -> Result<String, String> {
    let files = list_files(agios_dir, project)?;
    let fm = files.into_iter().find(|f| f.name == fname).ok_or_else(|| "File not found".to_string())?;
    let latest = fm.versions.last().ok_or_else(|| "No versions".to_string())?;
    get_version_content(agios_dir, project, fname, latest.version)
}

fn touch_project(agios_dir: &PathBuf, project: &str) {
    if let Ok(mut meta) = read_project_meta(agios_dir, project) {
        meta.updated_at = now();
        write_project_meta(agios_dir, &meta).ok();
    }
}
