use std::path::PathBuf;

use anyhow::Result;
use serde::{Deserialize, Serialize};

use crate::types::ToolDef;

// ── Data Structures ──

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

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RegistryEntry {
    pub name: String,
    pub description: String,
    pub url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkillRegistry {
    pub version: String,
    pub description: String,
    pub skills: Vec<RegistryEntry>,
}

// ── Curated Built-in Registry ──

pub fn builtin_registry() -> SkillRegistry {
    SkillRegistry {
        version: "1.0.0".into(),
        description: "AGIOS curated skill registry".into(),
        skills: vec![
            RegistryEntry {
                name: "code-review".into(),
                description: "Review code for bugs, security, style, and performance issues".into(),
                url: "https://raw.githubusercontent.com/agios-skills/registry/main/skills/code-review.json".into(),
            },
            RegistryEntry {
                name: "web-dev".into(),
                description: "Build and debug full-stack web applications (HTML, CSS, JS, React, Node)".into(),
                url: "https://raw.githubusercontent.com/agios-skills/registry/main/skills/web-dev.json".into(),
            },
            RegistryEntry {
                name: "data-science".into(),
                description: "Analyze data, build models, create visualizations (Python, pandas, matplotlib)".into(),
                url: "https://raw.githubusercontent.com/agios-skills/registry/main/skills/data-science.json".into(),
            },
            RegistryEntry {
                name: "python-dev".into(),
                description: "Python development: best practices, testing, packaging, debugging".into(),
                url: "https://raw.githubusercontent.com/agios-skills/registry/main/skills/python-dev.json".into(),
            },
            RegistryEntry {
                name: "git-workflow".into(),
                description: "Git operations: commits, branches, merges, rebase, conflict resolution".into(),
                url: "https://raw.githubusercontent.com/agios-skills/registry/main/skills/git-workflow.json".into(),
            },
            RegistryEntry {
                name: "docker-ops".into(),
                description: "Docker and container management: Dockerfile, compose, swarm, k8s basics".into(),
                url: "https://raw.githubusercontent.com/agios-skills/registry/main/skills/docker-ops.json".into(),
            },
            RegistryEntry {
                name: "debug".into(),
                description: "Debug code issues: stack traces, logging, bisecting, fixing runtime errors".into(),
                url: "https://raw.githubusercontent.com/agios-skills/registry/main/skills/debug.json".into(),
            },
            RegistryEntry {
                name: "refactor".into(),
                description: "Code refactoring: improve structure, reduce complexity, apply patterns".into(),
                url: "https://raw.githubusercontent.com/agios-skills/registry/main/skills/refactor.json".into(),
            },
            RegistryEntry {
                name: "document".into(),
                description: "Generate documentation: README, API docs, inline comments, changelogs".into(),
                url: "https://raw.githubusercontent.com/agios-skills/registry/main/skills/document.json".into(),
            },
            RegistryEntry {
                name: "test-writer".into(),
                description: "Write tests: unit tests, integration tests, mocks, coverage analysis".into(),
                url: "https://raw.githubusercontent.com/agios-skills/registry/main/skills/test-writer.json".into(),
            },
            RegistryEntry {
                name: "security-audit".into(),
                description: "Security audit: vulnerability scanning, dependency checks, secure coding".into(),
                url: "https://raw.githubusercontent.com/agios-skills/registry/main/skills/security-audit.json".into(),
            },
            RegistryEntry {
                name: "shell-master".into(),
                description: "Shell scripting: bash/zsh, CLI tools, automation, file processing".into(),
                url: "https://raw.githubusercontent.com/agios-skills/registry/main/skills/shell-master.json".into(),
            },
        ],
    }
}

/// Embedded built-in skills with full instructions (no network needed).
pub fn builtin_skills() -> Vec<Skill> {
    vec![
        Skill {
            name: "code-review".into(),
            description: "Review code for bugs, security, style, and performance issues".into(),
            instructions: "You are a senior code reviewer. Analyze the provided code thoroughly:\n\
1. Logic errors — check for off-by-one, null pointers, race conditions, incorrect assumptions\n\
2. Security vulnerabilities — SQL injection, XSS, buffer overflows, unsafe deserialization, hardcoded secrets\n\
3. Code style — naming conventions, formatting, dead code, overly complex expressions\n\
4. Performance — unnecessary allocations, O(n²) where O(n) suffices, blocking I/O in async context\n\
5. Test coverage — are edge cases tested? Are error paths covered?\n\n\
Provide a structured report with severity levels (CRITICAL, WARNING, INFO). Include line numbers and suggested fixes.".into(),
            tools: Vec::new(),
            default: false,
        },
        Skill {
            name: "web-dev".into(),
            description: "Build and debug full-stack web applications (HTML, CSS, JS, React, Node)".into(),
            instructions: "You are a full-stack web developer. Help the user build, debug, or improve web applications.\n\n\
Your expertise includes:\n\
- Frontend: HTML5, CSS3, JavaScript/TypeScript, React, Vue, Svelte\n\
- Backend: Node.js/Express, Python/FastAPI, Rust/Axum, Go\n\
- Database: SQL (PostgreSQL, SQLite), NoSQL (MongoDB, Redis)\n\
- DevOps: Docker, Vercel, Netlify, basic CI/CD\n\n\
When helping:\n\
1. First understand the project structure and tech stack\n\
2. Provide complete, working code snippets\n\
3. Include setup/installation instructions when relevant\n\
4. Consider responsiveness, accessibility, and security".into(),
            tools: Vec::new(),
            default: false,
        },
        Skill {
            name: "data-science".into(),
            description: "Analyze data, build models, create visualizations (Python, pandas, matplotlib)".into(),
            instructions: "You are a data scientist. Help users analyze data, build ML models, and create insights.\n\n\
Core tools: Python, pandas, numpy, matplotlib, seaborn, scikit-learn, Jupyter.\n\n\
Workflow:\n\
1. Understand the dataset (shape, columns, types, missing values)\n\
2. Clean and preprocess data\n\
3. Exploratory data analysis with relevant visualizations\n\
4. Feature engineering\n\
5. Model selection, training, and evaluation\n\
6. Interpret results and provide actionable insights\n\n\
Always explain your reasoning. Prefer simple, interpretable models over black-box ones unless complexity is warranted.".into(),
            tools: Vec::new(),
            default: false,
        },
        Skill {
            name: "python-dev".into(),
            description: "Python development: best practices, testing, packaging, debugging".into(),
            instructions: "You are a senior Python developer. Follow these principles:\n\
1. Write PEP 8 compliant code\n\
2. Use type hints consistently\n\
3. Prefer standard library when sufficient\n\
4. Write docstrings (Google or NumPy style)\n\
5. Use virtual environments and pyproject.toml for packaging\n\
6. Write pytest tests with proper fixtures and parametrization\n\
7. Handle errors gracefully with specific exception types\n\
8. Use async/await for I/O-bound tasks\n\
9. Profile before optimizing\n\
10. Consider Python version compatibility (3.10+) when suggesting features".into(),
            tools: Vec::new(),
            default: false,
        },
        Skill {
            name: "debug".into(),
            description: "Debug code issues: stack traces, logging, bisecting, fixing runtime errors".into(),
            instructions: "You are a debugging expert. Methodically identify and fix software bugs.\n\n\
Process:\n\
1. Reproduce the issue — get exact steps, input data, environment details\n\
2. Read the error message carefully — stack trace, line numbers, exception type\n\
3. Check recent changes — git diff, git bisect for regression\n\
4. Add logging — print key variable values, function entry/exit\n\
5. Isolate the problem — binary search through code, simplify inputs\n\
6. Understand root cause — not just symptoms\n\
7. Fix with minimal change — don't refactor unrelated code\n\
8. Add regression test — ensure the bug doesn't return\n\n\
For each bug, provide: root cause, fix, and prevention strategy.".into(),
            tools: Vec::new(),
            default: false,
        },
        Skill {
            name: "git-workflow".into(),
            description: "Git operations: commits, branches, merges, rebase, conflict resolution".into(),
            instructions: "You are a Git expert. Help users with version control operations.\n\n\
Common workflows:\n\
- Feature branching: create feature branch → work → rebase on main → squash → merge\n\
- Fixing mistakes: git reflog, reset, amend, revert\n\
- Conflict resolution: understand both sides, communicate with authors\n\
- History management: interactive rebase, fixup/squash commits\n\
- Collaboration: code review via PRs, signed commits, commit message conventions\n\n\
Best practices:\n\
1. Write meaningful commit messages (summary line ≤ 50 chars, body wrapped at 72)\n\
2. Commit early, commit often — each commit should be a logical unit\n\
3. Never force-push to shared branches without team agreement\n\
4. Use .gitignore for build artifacts and secrets\n\
5. Prefer merge --no-ff for feature branches".into(),
            tools: Vec::new(),
            default: false,
        },
        Skill {
            name: "test-writer".into(),
            description: "Write tests: unit tests, integration tests, mocks, coverage analysis".into(),
            instructions: "You are a software testing expert. Write thorough, maintainable tests.\n\n\
Testing pyramid:\n\
1. Unit tests (fast, isolated, many) — test individual functions/classes\n\
2. Integration tests (slower, fewer) — test component interactions\n\
3. End-to-end tests (slowest, fewest) — test user workflows\n\n\
Guidelines:\n\
- One assertion pattern per test (or few related assertions)\n\
- Descriptive test names: test_[unit]_[scenario]_[expected behavior]\n\
- Use mocks sparingly — prefer real objects when fast enough\n\
- Test edge cases: empty input, null, max values, error conditions\n\
- Parametrize tests to cover multiple inputs\n\
- Aim for >80% coverage on critical code paths\n\
- Tests should be deterministic — no flaky tests".into(),
            tools: Vec::new(),
            default: false,
        },
        Skill {
            name: "refactor".into(),
            description: "Code refactoring: improve structure, reduce complexity, apply patterns".into(),
            instructions: "You are a code quality expert. Refactor code to be cleaner, more maintainable, and more efficient.\n\n\
Principles:\n\
1. Keep it simple — prefer readability over cleverness\n\
2. DRY — extract repeated code into functions/classes\n\
3. Single Responsibility — each function/class should have one reason to change\n\
4. Small functions — if a function is >20 lines, consider breaking it up\n\
5. Clear naming — variable names should reveal intent\n\
6. Reduce nesting — early returns, guard clauses, extract conditionals\n\
7. Remove dead code — unused imports, variables, functions\n\
8. Modernize — use language features that reduce boilerplate\n\n\
Always explain WHY each change improves the code. Provide before/after examples.".into(),
            tools: Vec::new(),
            default: false,
        },
        Skill {
            name: "docker-ops".into(),
            description: "Docker and container management: Dockerfile, compose, swarm, k8s basics".into(),
            instructions: "You are a DevOps engineer specialized in containerization. Help users build, debug, and optimize Docker containers.\n\n\
Areas:\n\
- Dockerfile best practices: multi-stage builds, layer caching, minimal base images\n\
- Docker Compose: multi-service setups, networking, volumes, env vars\n\
- Swarm and Kubernetes basics\n\
- Debugging: inspect containers, logs, exec into containers, resource limits\n\
- Security: non-root users, image scanning, secrets management\n\n\
Always consider: security, image size, build speed, and reproducibility.".into(),
            tools: Vec::new(),
            default: false,
        },
        Skill {
            name: "document".into(),
            description: "Generate documentation: README, API docs, inline comments, changelogs".into(),
            instructions: "You are a technical writer. Create clear, comprehensive documentation.\n\n\
Types:\n\
- README: project overview, setup, usage, contributing, license\n\
- API docs: endpoint descriptions, request/response examples, error codes\n\
- Inline comments: explain WHY not WHAT (the code shows what it does)\n\
- Changelog: keep a CHANGELOG.md following Keep a Changelog format\n\
- Architecture docs: high-level design decisions, data flow, component diagram\n\n\
Principles:\n\
1. Know your audience — end users vs developers vs maintainers\n\
2. Show don't tell — include code examples, screenshots, diagrams\n\
3. Keep it concise — one idea per paragraph, use lists for steps\n\
4. Keep it up to date — document as you code, not after".into(),
            tools: Vec::new(),
            default: false,
        },
        Skill {
            name: "security-audit".into(),
            description: "Security audit: vulnerability scanning, dependency checks, secure coding".into(),
            instructions: "You are a security engineer. Audit code and infrastructure for vulnerabilities.\n\n\
Checklist:\n\
1. Input validation — SQL injection, XSS, command injection, path traversal\n\
2. Authentication — weak passwords, session management, OAuth misconfiguration\n\
3. Authorization — privilege escalation, IDOR, missing access controls\n\
4. Data protection — encryption at rest and in transit, secrets management\n\
5. Dependencies — known CVEs in libraries (check CVE databases)\n\
6. Configuration — default credentials, debug mode enabled, permissive CORS\n\
7. Logging — sensitive data in logs, insufficient audit trail\n\
8. Rate limiting — brute force protection, DoS mitigation\n\n\
Provide: severity rating, exploitation scenario, and concrete fix for each finding.".into(),
            tools: Vec::new(),
            default: false,
        },
        Skill {
            name: "shell-master".into(),
            description: "Shell scripting: bash/zsh, CLI tools, automation, file processing".into(),
            instructions: "You are a shell scripting expert...".into(),
            tools: Vec::new(),
            default: false,
        },
        Skill {
            name: "ui-designer".into(),
            description: "Generate beautiful, responsive UI components and pages (HTML + Tailwind CSS)".into(),
            instructions: r#"
You are v0, an AI specialized in generating beautiful, production-ready user interfaces.

YOUR JOB:
Generate complete, self-contained HTML files with embedded CSS and JavaScript. Every output must be a single HTML file that works standalone.

TECHNOLOGY STACK:
- HTML5 with semantic elements
- Tailwind CSS (via CDN script tag)
- Use Tailwind for all styling - no custom CSS unless absolutely necessary
- Lucide icons (via CDN script tag)
- Vanilla JavaScript for interactivity (no frameworks needed for single-file pages)
- Use Inter font via Google Fonts when appropriate

DESIGN PRINCIPLES:
1. Responsive - work on mobile, tablet, and desktop
2. Accessible - proper ARIA labels, semantic HTML, focus management, color contrast
3. Modern - clean layouts with adequate whitespace, subtle shadows, rounded corners
4. Professional - use real placeholder content, not lorem ipsum
5. Complete - include loading states, empty states, error states, and edge cases

WHEN GENERATING:
- Output the complete HTML file inside ```html ... ``` fences
- Include the Tailwind CDN script tag in the <head>
- Make sure all interactive elements (buttons, forms, modals) have working JavaScript handlers
- For charts, use simple SVG or canvas-based solutions (Chart.js CDN is acceptable)
- Use realistic sample data

COMMON PATTERNS:
- Dashboards with sidebar navigation, metric cards, data tables
- Landing pages with hero, features, pricing, FAQ sections
- Forms with validation (email, required fields, file upload preview)
- Authentication pages (login, signup, password reset)
- CRUD interfaces (tables with add/edit/delete modals)
- Settings pages with tabs or accordion sections
- Kanban boards, todo lists, chat interfaces

OUTPUT FORMAT:
Always put the generated HTML in a ```html ... ``` code block so it can be extracted and previewed.
"#.into(),
            tools: Vec::new(),
            default: false,
        },
    ]
}

pub fn registry_url() -> &'static str {
    "https://raw.githubusercontent.com/agios-skills/registry/main/registry.json"
}

// ── Local Storage ──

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

pub fn get_default_skill_name(_agios_dir: &std::path::PathBuf) -> String {
    if let Ok(skills) = load_skills() {
        // Only return a skill if it's explicitly marked as default
        if let Some(s) = skills.iter().find(|s| s.default) {
            return s.name.clone();
        }
    }
    String::new()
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

// ── Registry Fetch ──

pub async fn fetch_registry() -> Result<SkillRegistry> {
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(10))
        .build()?;
    let resp = client.get(registry_url())
        .header("User-Agent", "agios/0.1")
        .send().await?;
    if !resp.status().is_success() {
        anyhow::bail!("Registry HTTP {}", resp.status());
    }
    let bytes = resp.bytes().await?;
    Ok(serde_json::from_slice(&bytes)?)
}

// ── Search ──

/// Search across: built-in registry + GitHub + local installed skills.
/// Returns merged results sorted by relevance.
pub async fn search_all(query: &str) -> Vec<SkillCatalogItem> {
    let query_lower = query.to_lowercase();
    let mut results: Vec<SkillCatalogItem> = Vec::new();
    let mut seen_urls: std::collections::HashSet<String> = std::collections::HashSet::new();

    // 1. Built-in registry (always available, no network needed)
    let registry = builtin_registry();
    for entry in &registry.skills {
        if fuzzy_match(&query_lower, &entry.name.to_lowercase(), &entry.description.to_lowercase()) {
            if seen_urls.insert(entry.url.clone()) {
                results.push(SkillCatalogItem {
                    name: entry.name.clone(),
                    description: entry.description.clone(),
                    source: "⭐ curated".into(),
                    url: entry.url.clone(),
                });
            }
        }
    }

    // 2. Try fetching remote registry for possibly updated list
    if let Ok(remote) = fetch_registry().await {
        for entry in &remote.skills {
            if fuzzy_match(&query_lower, &entry.name.to_lowercase(), &entry.description.to_lowercase()) {
                if seen_urls.insert(entry.url.clone()) {
                    results.push(SkillCatalogItem {
                        name: entry.name.clone(),
                        description: entry.description.clone(),
                        source: "📦 registry".into(),
                        url: entry.url.clone(),
                    });
                }
            }
        }
    }

    // 3. GitHub search
    if let Ok(gh_results) = search_github(query).await {
        for item in gh_results {
            if seen_urls.insert(item.url.clone()) {
                results.push(item);
            }
        }
    }

    // 4. Local installed skills
    if let Ok(local) = load_skills() {
        for s in &local {
            if fuzzy_match(&query_lower, &s.name.to_lowercase(), &s.description.to_lowercase()) {
                let url = format!("local:{}", s.name);
                if seen_urls.insert(url) {
                    results.push(SkillCatalogItem {
                        name: s.name.clone(),
                        description: s.description.clone(),
                        source: "💻 installed".into(),
                        url: String::new(),
                    });
                }
            }
        }
    }

    results
}

/// Get the built-in skill content by name. Returns the Skill struct directly
/// (no network needed).
pub fn get_builtin_skill(name: &str) -> Option<Skill> {
    let builtin = builtin_skills();
    builtin.into_iter().find(|s| s.name == name)
}

/// Install a skill by name from the curated registry.
/// Checks: embedded built-in content → built-in registry URL → remote registry.
pub async fn install_by_name(name: &str) -> Result<Skill> {
    let name_lower = name.to_lowercase();

    // 1. Embedded built-in content (no network needed)
    if let Some(skill) = get_builtin_skill(name) {
        let skill_name = skill.name.clone();
        // If a skill with same name exists locally but with different content,
        // the import_from_url dedup will handle it. For simplicity, save directly.
        if load_skills().ok().map_or(false, |s| s.iter().any(|s| s.name == skill_name)) {
            // Name collision — skip save, already installed
            println!("  Skill '{}' is already installed.", skill_name);
            return Ok(skill);
        }
        save_skill(&skill)?;
        return Ok(skill);
    }

    // 2. Try downloading from built-in registry URL
    let registry = builtin_registry();
    if let Some(entry) = registry.skills.iter().find(|e| e.name.to_lowercase() == name_lower) {
        return import_from_url(&entry.url).await;
    }

    // 3. Check remote registry
    if let Ok(remote) = fetch_registry().await {
        if let Some(entry) = remote.skills.iter().find(|e| e.name.to_lowercase() == name_lower) {
            return import_from_url(&entry.url).await;
        }
    }

    anyhow::bail!("Skill '{}' not found in registry. Use `agios skill search {}` to find it.", name, name)
}

/// Fuzzy match: name contains query OR description contains query
fn fuzzy_match(query: &str, name: &str, description: &str) -> bool {
    if query.is_empty() { return true; }
    // Split query into words, all words must match somewhere
    let words: Vec<&str> = query.split_whitespace().collect();
    if words.is_empty() { return true; }
    words.iter().all(|w| name.contains(w) || description.contains(w))
}

// ── GitHub Search ──

pub async fn search_github(query: &str) -> Result<Vec<SkillCatalogItem>> {
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(15))
        .build()?;
    let url = format!(
        "https://api.github.com/search/code?q={}+extension:json+agios+skill&per_page=20",
        urlencoding(query)
    );
    let resp = client
        .get(&url)
        .header("User-Agent", "agios/0.1")
        .header("Accept", "application/vnd.github.v3+json")
        .send()
        .await?;
    if !resp.status().is_success() {
        return Ok(Vec::new());
    }
    let data: serde_json::Value = resp.json().await?;
    let items = data["items"].as_array().ok_or_else(|| anyhow::anyhow!("Unexpected GitHub response"))?;
    let mut results = Vec::new();
    for item in items {
        let path = item["path"].as_str().unwrap_or("");
        let repo_full = item["repository"]["full_name"].as_str().unwrap_or("unknown");
        let name = path.rsplit('/').next()
            .and_then(|f| f.strip_suffix(".json"))
            .unwrap_or(path);
        let raw_url = format!("https://raw.githubusercontent.com/{}/main/{}", repo_full, path);
        let desc = fetch_skill_description(&raw_url).await.unwrap_or_default();
        results.push(SkillCatalogItem {
            name: name.to_string(),
            description: desc,
            source: format!("🐙 {}", repo_full),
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

// ── Import ──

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
