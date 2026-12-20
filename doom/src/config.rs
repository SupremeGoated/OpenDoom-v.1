//! Configuration, 6-slot definitions, paths, and GGUF model discovery.
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use crate::persistence::atomic_write;

pub const MAX_SLOTS: usize = 6;
pub const PERSONA_NAMES: [&str; 3] = ["CALM", "SHARP", "DOOM"];

// (label, file name, url). Any other .gguf inside engine/ or engine/models/ is auto-detected.
pub const CATALOG: &[(&str, &str, &str)] = &[
    (
        "Qwen2.5 1.5B (fast, ~1 GB)",
        "qwen2.5-1.5b.gguf",
        "https://huggingface.co/bartowski/Qwen2.5-1.5B-Instruct-GGUF/resolve/main/Qwen2.5-1.5B-Instruct-Q4_K_M.gguf",
    ),
    (
        "Llama 3.2 1B (tiny, ~0.8 GB)",
        "llama3.2-1b.gguf",
        "https://huggingface.co/bartowski/Llama-3.2-1B-Instruct-GGUF/resolve/main/Llama-3.2-1B-Instruct-Q4_K_M.gguf",
    ),
    (
        "Llama 3.2 3B (smarter, ~2 GB)",
        "llama3.2-3b.gguf",
        "https://huggingface.co/bartowski/Llama-3.2-3B-Instruct-GGUF/resolve/main/Llama-3.2-3B-Instruct-Q4_K_M.gguf",
    ),
    (
        "Qwen2.5 3B (multilingual, ~2 GB)",
        "qwen2.5-3b.gguf",
        "https://huggingface.co/bartowski/Qwen2.5-3B-Instruct-GGUF/resolve/main/Qwen2.5-3B-Instruct-Q4_K_M.gguf",
    ),
    (
        "Qwen2.5 Coder 3B (code, ~2 GB)",
        "qwen2.5-coder-3b.gguf",
        "https://huggingface.co/bartowski/Qwen2.5-Coder-3B-Instruct-GGUF/resolve/main/Qwen2.5-Coder-3B-Instruct-Q4_K_M.gguf",
    ),
    (
        "Qwen2.5 7B (deep, ~4.7 GB)",
        "qwen2.5-7b.gguf",
        "https://huggingface.co/bartowski/Qwen2.5-7B-Instruct-GGUF/resolve/main/Qwen2.5-7B-Instruct-Q4_K_M.gguf",
    ),
];

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Backend {
    Local,
    Ollama,
    Api,
}

impl Backend {
    pub fn label(self) -> &'static str {
        match self {
            Backend::Local => "Local GGUF",
            Backend::Ollama => "Ollama",
            Backend::Api => "API Key",
        }
    }
    pub fn all() -> [Backend; 3] {
        [Backend::Local, Backend::Ollama, Backend::Api]
    }
}

impl Default for Backend {
    fn default() -> Self {
        Backend::Local
    }
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct SlotConfig {
    pub name: String,
    pub role: String,
    pub enabled: bool,
    pub backend: Backend,
    pub model: String,
    pub port: u16,
    pub threads: usize, // 0 = auto
    /// Optional per-slot API base URL override; falls back to Config::api_base_url.
    pub api_base_url: String,
}

impl Default for SlotConfig {
    fn default() -> Self {
        SlotConfig {
            name: "SLOT".into(),
            role: "general".into(),
            enabled: false,
            backend: Backend::Local,
            model: "qwen2.5-1.5b.gguf".into(),
            port: 8089,
            threads: 0,
            api_base_url: String::new(),
        }
    }
}

pub fn default_slots() -> [SlotConfig; MAX_SLOTS] {
    [
        SlotConfig {
            name: "FAST".into(),
            role: "chat, quick facts, routing, short commands".into(),
            enabled: true,
            backend: Backend::Local,
            model: "qwen2.5-1.5b.gguf".into(),
            port: 8089,
            threads: 0,
            api_base_url: String::new(),
        },
        SlotConfig {
            name: "DEEP".into(),
            role: "complex reasoning, planning, research, analysis".into(),
            enabled: false,
            backend: Backend::Local,
            model: "qwen2.5-3b.gguf".into(),
            port: 8090,
            threads: 0,
            api_base_url: String::new(),
        },
        SlotConfig {
            name: "CODER".into(),
            role: "coding, debugging, rust, python, scripts, terminal".into(),
            enabled: false,
            backend: Backend::Local,
            model: "qwen2.5-coder-3b.gguf".into(),
            port: 8091,
            threads: 0,
            api_base_url: String::new(),
        },
        SlotConfig {
            name: "WRITER".into(),
            role: "writing, summaries, emails, docs, translation".into(),
            enabled: false,
            backend: Backend::Local,
            model: "llama3.2-3b.gguf".into(),
            port: 8092,
            threads: 0,
            api_base_url: String::new(),
        },
        SlotConfig {
            name: "HELPER".into(),
            role: "lightweight background tasks, classification".into(),
            enabled: false,
            backend: Backend::Local,
            model: "llama3.2-1b.gguf".into(),
            port: 8093,
            threads: 0,
            api_base_url: String::new(),
        },
        SlotConfig {
            name: "CLOUD".into(),
            role: "heavy tasks, web-scale reasoning via API or Ollama".into(),
            enabled: false,
            backend: Backend::Api,
            model: String::new(),
            port: 8094,
            threads: 0,
            api_base_url: String::new(),
        },
    ]
}

pub const API_PRESETS: &[(&str, &str, &str)] = &[
    ("OpenAI", "https://api.openai.com/v1", "gpt-4o-mini"),
    ("OpenRouter", "https://openrouter.ai/api/v1", "openai/gpt-4o-mini"),
    ("NVIDIA NIM", "https://integrate.api.nvidia.com/v1", "meta/llama-3.1-8b-instruct"),
    ("Groq", "https://api.groq.com/openai/v1", "llama-3.3-70b-versatile"),
];

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub persona: usize,
    pub accent: [u8; 3],
    pub pixel: bool,
    pub pixel_font: bool,
    pub mascot_px: u32,
    pub font_size: f32,
    pub bubble_width: f32,
    pub auto_route: bool,
    pub force_slot: Option<usize>, // None = auto, Some(0..6) = pinned
    pub agent: bool,
    pub hyper: bool,
    pub voice: bool,
    pub visible_default: bool,
    pub max_steps: usize,
    pub max_tokens: u32,
    pub ctx: u32,
    pub ctx_hyper: u32,
    pub extra_args: String,
    pub workdir: String,
    pub repo_dir: String,
    // Providers
    pub ollama_url: String,
    pub api_base_url: String,
    pub api_key: String,
    pub api_model: String,
    // Up to 6 configurable model slots (Local GGUF / Ollama / API Key)
    pub slots: [SlotConfig; MAX_SLOTS],
    // Legacy v0.2 fields kept for automatic migration when loading older config.json
    pub fast_model: String,
    pub deep_model: String,
    pub deep_on: bool,
    pub think: bool,
    pub fast_threads: usize,
    pub deep_threads: usize,
    pub fast_port: u16,
    pub deep_port: u16,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            persona: 2,
            accent: [57, 255, 20],
            pixel: false,
            pixel_font: true,
            mascot_px: 5,
            font_size: 15.0,
            bubble_width: 0.78,
            auto_route: true,
            force_slot: None,
            agent: true,
            hyper: false,
            voice: true,
            visible_default: false,
            max_steps: 6,
            max_tokens: 768,
            ctx: 4096,
            ctx_hyper: 16384,
            extra_args: String::new(),
            workdir: String::new(),
            repo_dir: String::new(),
            ollama_url: "http://127.0.0.1:11434".into(),
            api_base_url: "https://openrouter.ai/api/v1".into(),
            api_key: String::new(),
            api_model: "openai/gpt-4o-mini".into(),
            slots: default_slots(),
            fast_model: "qwen2.5-1.5b.gguf".into(),
            deep_model: "qwen2.5-3b.gguf".into(),
            deep_on: false,
            think: false,
            fast_threads: 0,
            deep_threads: 0,
            fast_port: 8089,
            deep_port: 8090,
        }
    }
}

impl Config {
    pub fn slot_name(&self, idx: usize) -> &str {
        self.slots.get(idx).map(|s| s.name.as_str()).unwrap_or("FAST")
    }

    pub fn effective_api_key(&self) -> String {
        if !self.api_key.trim().is_empty() {
            return self.api_key.trim().to_string();
        }
        for env in ["OPENDOOM_API_KEY", "OPENAI_API_KEY", "OPENROUTER_API_KEY", "NVIDIA_API_KEY", "GROQ_API_KEY"] {
            if let Ok(v) = std::env::var(env) {
                if !v.trim().is_empty() {
                    return v.trim().to_string();
                }
            }
        }
        String::new()
    }

    pub fn api_base_for(&self, slot: usize) -> String {
        let s = self.slots.get(slot).map(|x| x.api_base_url.trim()).unwrap_or("");
        let base = if !s.is_empty() { s } else { self.api_base_url.trim() };
        base.trim_end_matches('/').to_string()
    }

    pub fn api_model_for(&self, slot: usize) -> String {
        let m = self.slots.get(slot).map(|x| x.model.trim()).unwrap_or("");
        if !m.is_empty() { m.to_string() } else { self.api_model.trim().to_string() }
    }

    pub fn sync_legacy_flags(&mut self) {
        self.deep_on = self.slots[1].enabled;
        self.fast_model = self.slots[0].model.clone();
        self.deep_model = self.slots[1].model.clone();
        self.fast_port = self.slots[0].port;
        self.deep_port = self.slots[1].port;
        self.fast_threads = self.slots[0].threads;
        self.deep_threads = self.slots[1].threads;
        self.think = self.force_slot == Some(1);
    }

    /// Key for detecting when local llama-server processes need restarting.
    pub fn restart_key(&self) -> String {
        let mut s = format!("{}|{}|{}|{}", self.hyper, self.ctx, self.ctx_hyper, self.extra_args);
        for (i, sl) in self.slots.iter().enumerate() {
            if sl.enabled && sl.backend == Backend::Local {
                s.push_str(&format!("|{i}:{}:{}:{}", sl.model, sl.port, sl.threads));
            } else {
                s.push_str(&format!("|{i}:off"));
            }
        }
        s
    }

    pub fn local_enabled_count(&self) -> usize {
        self.slots.iter().filter(|s| s.enabled && s.backend == Backend::Local).count()
    }

    pub fn active_slot_indices(&self) -> Vec<usize> {
        self.slots.iter().enumerate().filter(|(_, s)| s.enabled).map(|(i, _)| i).collect()
    }
}

pub fn config_path() -> PathBuf {
    data_dir().join("config.json")
}

pub fn load_config() -> Config {
    let raw = match fs::read_to_string(config_path()) {
        Ok(s) => s,
        Err(_) => return Config::default(),
    };
    let mut cfg: Config = serde_json::from_str(&raw).unwrap_or_default();
    // Migrate legacy v0.2 configs that lacked a `slots` field
    if let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) {
        if val.get("slots").is_none() {
            cfg.slots[0].model = cfg.fast_model.clone();
            cfg.slots[0].port = cfg.fast_port;
            cfg.slots[0].threads = cfg.fast_threads;
            cfg.slots[0].enabled = true;
            cfg.slots[1].model = cfg.deep_model.clone();
            cfg.slots[1].port = cfg.deep_port;
            cfg.slots[1].threads = cfg.deep_threads;
            cfg.slots[1].enabled = cfg.deep_on;
            if cfg.think {
                cfg.force_slot = Some(1);
                cfg.slots[1].enabled = true;
            }
        }
    }
    if cfg.slots.iter().all(|s| !s.enabled) {
        cfg.slots[0].enabled = true;
    }
    cfg
}

pub fn save_config(c: &Config) {
    let mut copy = c.clone();
    copy.sync_legacy_flags();
    if let Ok(s) = serde_json::to_string_pretty(&copy) {
        let _ = atomic_write(&config_path(), s.as_bytes());
    }
}

pub fn data_dir() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("XDG_DATA_HOME").map(PathBuf::from))
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
        .unwrap_or_else(|| PathBuf::from("."));
    let d = base.join("OpenDOOM");
    let _ = fs::create_dir_all(&d);
    d
}

fn check_repo_candidate(dir: &Path) -> Option<PathBuf> {
    if dir.join("doom").join("Cargo.toml").is_file() {
        return Some(dir.to_path_buf());
    }
    let direct = dir.join("Cargo.toml");
    if direct.is_file() {
        if let Ok(txt) = fs::read_to_string(&direct) {
            if txt.contains("name = \"open-doom\"") {
                return dir.parent().map(|p| p.to_path_buf()).or_else(|| Some(dir.to_path_buf()));
            }
        }
    }
    None
}

/// Auto-detects the OPEN DOOM source repository root for self-coding (`doom/Cargo.toml`).
pub fn find_source_repo(c: &Config) -> Option<PathBuf> {
    let custom = c.repo_dir.trim();
    if !custom.is_empty() {
        if let Some(found) = check_repo_candidate(Path::new(custom)) {
            return Some(found);
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        let mut cur = Some(cwd.as_path());
        for _ in 0..5 {
            let Some(d) = cur else { break };
            if let Some(found) = check_repo_candidate(d) {
                return Some(found);
            }
            cur = d.parent();
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        let mut cur = exe.parent();
        for _ in 0..6 {
            let Some(d) = cur else { break };
            if let Some(found) = check_repo_candidate(d) {
                return Some(found);
            }
            cur = d.parent();
        }
    }
    None
}

pub fn engine_dir() -> PathBuf {
    let d = data_dir().join("engine");
    let _ = fs::create_dir_all(d.join("models"));
    d
}

/// Searches data dir `engine/models`, data dir `engine`, executable-adjacent `engine/models`,
/// executable-adjacent `engine`, and current-working-dir `engine/models` + `engine` so users can
/// drop `.gguf` files anywhere obvious inside `engine/`.
pub fn models_dirs() -> Vec<PathBuf> {
    let mut v = vec![engine_dir().join("models"), engine_dir()];
    if let Some(d) = std::env::current_exe().ok().and_then(|e| e.parent().map(|d| d.to_path_buf())) {
        v.push(d.join("engine").join("models"));
        v.push(d.join("engine"));
    }
    if let Ok(cwd) = std::env::current_dir() {
        let e = cwd.join("engine");
        if e.exists() {
            v.push(e.join("models"));
            v.push(e);
        }
    }
    let mut dedup = Vec::new();
    for p in v {
        if !dedup.contains(&p) {
            dedup.push(p);
        }
    }
    dedup
}

pub fn workdir(c: &Config) -> PathBuf {
    let d = if c.workdir.trim().is_empty() {
        std::env::var_os("USERPROFILE")
            .or_else(|| std::env::var_os("HOME"))
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."))
            .join("DOOM")
    } else {
        PathBuf::from(c.workdir.trim())
    };
    let _ = fs::create_dir_all(&d);
    d
}

#[derive(Clone, Debug)]
pub struct ModelEntry {
    pub label: String,
    pub file: String,
    pub url: Option<String>,
    pub local_path: Option<PathBuf>,
    pub size_mb: u64,
}

fn scan_gguf_dir(dir: &Path, depth: usize, out: &mut Vec<ModelEntry>) {
    if depth > 2 {
        return;
    }
    let Ok(rd) = fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let path = e.path();
        if path.is_dir() {
            scan_gguf_dir(&path, depth + 1, out);
            continue;
        }
        let name = e.file_name().to_string_lossy().to_string();
        if name.to_lowercase().ends_with(".gguf") {
            let size_mb = crate::hardware::file_size_mb(&path);
            if let Some(existing) = out.iter_mut().find(|m| m.file == name) {
                if existing.local_path.is_none() {
                    existing.local_path = Some(path);
                    existing.size_mb = size_mb;
                    if !existing.label.contains("[local]") {
                        existing.label = format!("{} [local]", existing.label);
                    }
                }
            } else {
                let sz = if size_mb >= 1024 {
                    format!("{:.1} GB", size_mb as f64 / 1024.0)
                } else {
                    format!("{size_mb} MB")
                };
                out.push(ModelEntry {
                    label: format!("{name} ({sz}) [local]"),
                    file: name,
                    url: None,
                    local_path: Some(path),
                    size_mb,
                });
            }
        }
    }
}

pub fn list_models() -> Vec<ModelEntry> {
    let mut v: Vec<ModelEntry> = CATALOG
        .iter()
        .map(|c| ModelEntry {
            label: c.0.into(),
            file: c.1.into(),
            url: Some(c.2.into()),
            local_path: None,
            size_mb: 0,
        })
        .collect();
    for d in models_dirs() {
        scan_gguf_dir(&d, 0, &mut v);
    }
    v
}

pub fn model_for(models: &[ModelEntry], file: &str) -> ModelEntry {
    models
        .iter()
        .find(|m| m.file == file)
        .cloned()
        .unwrap_or_else(|| models[0].clone())
}

fn find_file_in_dir(dir: &Path, file: &str, depth: usize) -> Option<PathBuf> {
    if depth > 2 {
        return None;
    }
    let candidate = dir.join(file);
    if candidate.is_file() {
        return Some(candidate);
    }
    let Ok(rd) = fs::read_dir(dir) else { return None };
    for e in rd.flatten() {
        let sub = e.path();
        if sub.is_dir() {
            if let Some(hit) = find_file_in_dir(&sub, file, depth + 1) {
                return Some(hit);
            }
        }
    }
    None
}

pub fn find_model(file: &str) -> Option<PathBuf> {
    let p = PathBuf::from(file);
    if p.is_absolute() && p.exists() {
        return Some(p);
    }
    for d in models_dirs() {
        if let Some(hit) = find_file_in_dir(&d, file, 0) {
            return Some(hit);
        }
    }
    None
}

pub fn open_path(p: &str) {
    let mut cmd = if cfg!(windows) {
        let mut x = std::process::Command::new("explorer");
        x.arg(p);
        x
    } else if cfg!(target_os = "macos") {
        let mut x = std::process::Command::new("open");
        x.arg(p);
        x
    } else {
        let mut x = std::process::Command::new("xdg-open");
        x.arg(p);
        x
    };
    let _ = cmd.spawn();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_config_migrates_into_slots() {
        let mut cfg: Config = serde_json::from_str(
            r#"{"fast_model":"a.gguf","deep_model":"b.gguf","deep_on":true,"think":true}"#,
        )
        .unwrap();
        assert_eq!(cfg.slots.len(), MAX_SLOTS);
        cfg.slots[0].model = cfg.fast_model.clone();
        cfg.slots[1].model = cfg.deep_model.clone();
        cfg.slots[1].enabled = cfg.deep_on;
        assert_eq!(cfg.slots[0].model, "a.gguf");
        assert!(cfg.slots[1].enabled);
    }

    #[test]
    fn find_source_repo_detects_custom_path() {
        let root = std::env::temp_dir().join(format!("opendoom-repo-{}", std::process::id()));
        let _ = fs::create_dir_all(root.join("doom"));
        fs::write(root.join("doom").join("Cargo.toml"), "[package]\nname = \"open-doom\"\n").unwrap();
        let mut cfg = Config::default();
        cfg.repo_dir = root.to_string_lossy().to_string();
        assert_eq!(find_source_repo(&cfg), Some(root.clone()));
        let _ = fs::remove_dir_all(root);
    }
}
