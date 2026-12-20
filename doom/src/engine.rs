//! Multi-backend inference engine: Local GGUF (llama.cpp), Ollama, and OpenAI-compatible APIs.
use crate::agent::hidden_flags;
use crate::config::{data_dir, engine_dir, find_model, model_for, Backend, Config, ModelEntry, MAX_SLOTS};
use crate::hardware::HardwareInfo;
use serde_json::{json, Value};
use std::fs::{self, File, OpenOptions};
use std::io::{BufRead, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

static ENGINE_LOCK: Mutex<()> = Mutex::new(());

pub enum Ev {
    Status(String),
    Progress(f32),
    Ready(usize),
    SlotErr(usize, String),
    Token(usize, String),
    Done(usize),
    Routed(usize),
    OllamaModels(Vec<String>),
    ActionResult(String),
    Remembered(String),
    Heard(String),
    Err(String),
}

fn download(url: &str, dest: &PathBuf, tx: &Sender<Ev>, label: &str) -> Result<(), String> {
    let resp = ureq::get(url)
        .set("User-Agent", "OpenDOOM/3.0.2")
        .call()
        .map_err(|e| format!("{label}: {e}"))?;
    let total: f32 = resp.header("Content-Length").and_then(|s| s.parse().ok()).unwrap_or(0.0);
    let mut reader = resp.into_reader();
    let part = dest.with_extension("part");
    let mut f = File::create(&part).map_err(|e| e.to_string())?;
    let (mut buf, mut got, mut last) = (vec![0u8; 256 * 1024], 0f32, 0f32);
    loop {
        let n = reader.read(&mut buf).map_err(|e| format!("{label}: {e}"))?;
        if n == 0 {
            break;
        }
        f.write_all(&buf[..n]).map_err(|e| e.to_string())?;
        got += n as f32;
        if total > 0.0 && got - last > 2_000_000.0 {
            last = got;
            let _ = tx.send(Ev::Progress(got / total));
            let _ = tx.send(Ev::Status(format!(
                "Downloading {label}: {:.0} / {:.0} MB",
                got / 1e6,
                total / 1e6
            )));
        }
    }
    drop(f);
    fs::rename(&part, dest).map_err(|e| e.to_string())
}

fn bundled_engine() -> Option<PathBuf> {
    let name = if cfg!(windows) { "llama-server.exe" } else { "llama-server" };
    let mut bases: Vec<PathBuf> = vec![];
    if let Some(d) = std::env::current_exe().ok().and_then(|e| e.parent().map(|d| d.to_path_buf())) {
        bases.push(d.clone());
        bases.push(d.join("../lib"));
    }
    bases.push(PathBuf::from("/usr/lib"));
    for b in bases {
        let direct = b.join("engine").join(name);
        if direct.exists() {
            return Some(direct);
        }
        if let Ok(rd) = fs::read_dir(&b) {
            for e in rd.flatten() {
                let p = e.path().join("engine").join(name);
                if p.exists() {
                    return Some(p);
                }
            }
        }
    }
    None
}

fn find_engine_url(rel: &Value, key: &str, exts: &[&str]) -> Option<String> {
    rel["assets"].as_array()?.iter().find_map(|x| {
        let n = x["name"].as_str()?;
        (n.starts_with("llama-") && exts.iter().any(|ext| n.ends_with(&format!("-{key}{ext}"))))
            .then(|| x["browser_download_url"].as_str().map(String::from))
            .flatten()
    })
}

fn flatten_extracted(src: &Path, dst: &Path) -> Result<(), String> {
    let rd = fs::read_dir(src).map_err(|e| e.to_string())?;
    for entry in rd.flatten() {
        let p = entry.path();
        if p.is_dir() {
            flatten_extracted(&p, dst)?;
        } else if let Some(name) = p.file_name() {
            let dest = dst.join(name);
            let _ = fs::remove_file(&dest);
            if fs::rename(&p, &dest).is_err() {
                fs::copy(&p, &dest).map_err(|e| e.to_string())?;
            }
        }
    }
    Ok(())
}

fn log_tail(path: &Path, lines: usize) -> String {
    let Ok(txt) = fs::read_to_string(path) else {
        return String::new();
    };
    let all: Vec<&str> = txt.lines().filter(|l| !l.trim().is_empty()).collect();
    let start = all.len().saturating_sub(lines);
    all[start..].join(" | ")
}

pub fn ensure_engine(tx: &Sender<Ev>) -> Result<PathBuf, String> {
    let _g = ENGINE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(p) = bundled_engine() {
        return Ok(p);
    }
    let dir = engine_dir();
    let exe = dir.join(if cfg!(windows) { "llama-server.exe" } else { "llama-server" });
    if exe.exists() {
        return Ok(exe);
    }
    let _ = tx.send(Ev::Status("Finding llama.cpp engine...".into()));
    let (key, exts): (&str, &[&str]) = if cfg!(windows) {
        ("bin-win-cpu-x64", &[".zip"])
    } else {
        ("bin-ubuntu-x64", &[".tar.gz", ".zip"])
    };
    let releases: Value = ureq::get("https://api.github.com/repos/ggml-org/llama.cpp/releases?per_page=20")
        .set("User-Agent", "OpenDOOM/3.0.2")
        .call()
        .map_err(|e| format!("Could not query GitHub releases for llama.cpp ({e}). If offline or rate-limited, place llama-server in engine/."))?
        .into_json()
        .map_err(|e| e.to_string())?;
    let url = releases
        .as_array()
        .and_then(|list| list.iter().find_map(|rel| find_engine_url(rel, key, exts)))
        .ok_or("No llama.cpp engine build found for this OS.")?;
    let arc = dir.join(if url.ends_with(".zip") { "engine.zip" } else { "engine.tar.gz" });
    download(&url, &arc, tx, "engine")?;
    let _ = tx.send(Ev::Status("Unpacking engine...".into()));
    if url.ends_with(".zip") {
        let mut z = zip::ZipArchive::new(File::open(&arc).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?;
        for i in 0..z.len() {
            let mut e = z.by_index(i).map_err(|e| e.to_string())?;
            if e.is_dir() {
                continue;
            }
            if let Some(name) = e.enclosed_name().and_then(|p| p.file_name().map(|s| s.to_owned())) {
                let mut out = File::create(dir.join(name)).map_err(|e| e.to_string())?;
                std::io::copy(&mut e, &mut out).map_err(|e| e.to_string())?;
            }
        }
    } else {
        let tmp_dir = dir.join("_tmp_extract");
        let _ = fs::remove_dir_all(&tmp_dir);
        fs::create_dir_all(&tmp_dir).map_err(|e| e.to_string())?;
        let ok = Command::new("tar")
            .args(["-xzf", &arc.to_string_lossy(), "-C", &tmp_dir.to_string_lossy()])
            .status()
            .map_err(|e| e.to_string())?
            .success();
        if !ok {
            let _ = fs::remove_dir_all(&tmp_dir);
            return Err("tar failed to unpack engine.".into());
        }
        flatten_extracted(&tmp_dir, &dir)?;
        let _ = fs::remove_dir_all(&tmp_dir);
    }
    let _ = fs::remove_file(arc);
    #[cfg(unix)]
    if exe.exists() {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(meta) = fs::metadata(&exe) {
            let mut perms = meta.permissions();
            perms.set_mode(0o755);
            let _ = fs::set_permissions(&exe, perms);
        }
    }
    if exe.exists() {
        Ok(exe)
    } else {
        Err("Engine unpacked but llama-server not found.".into())
    }
}

pub fn detect_ollama_models(ollama_url: &str) -> Result<Vec<String>, String> {
    let base = ollama_url.trim().trim_end_matches('/');
    let v: Value = ureq::get(&format!("{base}/api/tags"))
        .timeout(Duration::from_secs(3))
        .call()
        .map_err(|e| format!("Ollama unreachable at {base}: {e}"))?
        .into_json()
        .map_err(|e| format!("Invalid Ollama response: {e}"))?;
    let names = v["models"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|m| m["name"].as_str().map(String::from))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    Ok(names)
}

pub fn probe_ollama_async(ollama_url: String, tx: Sender<Ev>) {
    thread::spawn(move || {
        match detect_ollama_models(&ollama_url) {
            Ok(list) => {
                let count = list.len();
                let _ = tx.send(Ev::OllamaModels(list));
                let _ = tx.send(Ev::Status(format!("Detected {count} Ollama model(s).")));
            }
            Err(e) => {
                let _ = tx.send(Ev::Status(e));
            }
        }
    });
}

/// Starts or validates a single slot (0..6) for Local GGUF, Ollama, or API Key backends.
pub fn start_slot(
    slot: usize,
    cfg: &Config,
    models: &[ModelEntry],
    hw: &HardwareInfo,
    tx: Sender<Ev>,
    server: Arc<Mutex<Option<Child>>>,
) {
    let Some(sl) = cfg.slots.get(slot).cloned() else { return };
    if !sl.enabled {
        return;
    }
    let ollama_url = cfg.ollama_url.trim().trim_end_matches('/').to_string();
    let api_key = cfg.effective_api_key();
    let api_base = cfg.api_base_for(slot);
    let api_model = cfg.api_model_for(slot);
    let active_local = cfg.local_enabled_count().max(1);
    let threads = if sl.threads > 0 {
        sl.threads
    } else {
        (hw.cpu_cores / active_local).max(1)
    };
    let ctx = if cfg.hyper { cfg.ctx_hyper } else { cfg.ctx };
    let extra: Vec<String> = cfg.extra_args.split_whitespace().map(String::from).collect();
    let me = model_for(models, &sl.model);
    let can_fit = hw.can_fit_mb(me.size_mb);

    thread::spawn(move || {
        // Stop any previous local process on this slot first.
        if let Some(mut c) = server.lock().unwrap_or_else(|e| e.into_inner()).take() {
            let _ = c.kill();
            let _ = c.wait();
        }
        let res = match sl.backend {
            Backend::Ollama => {
                let _ = tx.send(Ev::Status(format!("Checking Ollama for {}...", sl.name)));
                match detect_ollama_models(&ollama_url) {
                    Ok(list) => {
                        let _ = tx.send(Ev::OllamaModels(list.clone()));
                        if !sl.model.trim().is_empty() && !list.is_empty() && !list.iter().any(|m| m == &sl.model) {
                            let _ = tx.send(Ev::Status(format!(
                                "Ollama up, '{}' not pulled yet (slot {}).",
                                sl.model, sl.name
                            )));
                        }
                        Ok(())
                    }
                    Err(e) => Err(e),
                }
            }
            Backend::Api => {
                if api_key.is_empty() {
                    Err(format!("Slot {} needs an API key (Settings -> Providers).", sl.name))
                } else if api_base.is_empty() || api_model.is_empty() {
                    Err(format!("Slot {} needs an API base URL and model name.", sl.name))
                } else {
                    Ok(())
                }
            }
            Backend::Local => (|| -> Result<(), String> {
                if !can_fit && me.size_mb > 0 {
                    let _ = tx.send(Ev::Status(format!(
                        "Warning: {} ({} MB) may be tight for free RAM.",
                        sl.name, me.size_mb
                    )));
                }
                let exe = ensure_engine(&tx)?;
                let model_path = match find_model(&me.file).or(me.local_path.clone()) {
                    Some(p) => p,
                    None => {
                        let url = me.url.as_deref().ok_or("Model file missing from engine/models.")?;
                        let dest = engine_dir().join("models").join(&me.file);
                        download(url, &dest, &tx, &me.label)?;
                        dest
                    }
                };
                let _ = tx.send(Ev::Status(format!("Starting {} ({})...", sl.name, me.file)));
                let mut cmd = Command::new(&exe);
                let eng_dir = exe.parent().unwrap();
                let ld_path = match std::env::var("LD_LIBRARY_PATH") {
                    Ok(prev) if !prev.is_empty() => format!("{}:{prev}", eng_dir.display()),
                    _ => eng_dir.display().to_string(),
                };
                let log_path = data_dir().join(format!("engine-{}.log", sl.port));
                let stderr_cfg = OpenOptions::new()
                    .create(true)
                    .write(true)
                    .truncate(true)
                    .open(&log_path)
                    .map(Stdio::from)
                    .unwrap_or_else(|_| Stdio::null());
                cmd.current_dir(eng_dir)
                    .env("LD_LIBRARY_PATH", ld_path)
                    .args([
                        "-m",
                        &model_path.to_string_lossy(),
                        "--host",
                        "127.0.0.1",
                        "--port",
                        &sl.port.to_string(),
                        "-c",
                        &ctx.to_string(),
                        "-t",
                        &threads.to_string(),
                    ])
                    .args(&extra)
                    .stdout(Stdio::null())
                    .stderr(stderr_cfg);
                hidden_flags(&mut cmd);
                *server.lock().unwrap_or_else(|e| e.into_inner()) = Some(
                    cmd.spawn().map_err(|e| format!("Engine start failed ({}): {e}", sl.name))?,
                );
                for _ in 0..180 {
                    {
                        let mut guard = server.lock().unwrap_or_else(|e| e.into_inner());
                        if let Some(child) = guard.as_mut() {
                            match child.try_wait() {
                                Ok(Some(status)) => {
                                    let _ = guard.take();
                                    let tail = log_tail(&log_path, 6);
                                    return Err(if tail.is_empty() {
                                        format!("{} exited early ({status}). Log: {}", sl.name, log_path.display())
                                    } else {
                                        format!("{} exited early ({status}): {tail}", sl.name)
                                    });
                                }
                                Ok(None) => {}
                                Err(e) => {
                                    let _ = guard.take();
                                    return Err(format!("{} process check failed: {e}", sl.name));
                                }
                            }
                        }
                    }
                    if ureq::get(&format!("http://127.0.0.1:{}/health", sl.port))
                        .timeout(Duration::from_secs(2))
                        .call()
                        .is_ok()
                    {
                        return Ok(());
                    }
                    thread::sleep(Duration::from_secs(1));
                }
                let tail = log_tail(&log_path, 6);
                if tail.is_empty() {
                    Err(format!("{} engine did not become ready on port {}. Log: {}", sl.name, sl.port, log_path.display()))
                } else {
                    Err(format!("{} engine timed out on port {}: {tail}", sl.name, sl.port))
                }
            })(),
        };
        match res {
            Ok(()) => {
                let _ = tx.send(Ev::Ready(slot));
            }
            Err(e) => {
                let _ = tx.send(Ev::SlotErr(slot, e));
            }
        }
    });
}

pub fn chat_slot(
    history: Vec<(bool, String)>,
    sys: String,
    unlimited: bool,
    cfg: &Config,
    slot: usize,
    tx: Sender<Ev>,
) {
    let Some(sl) = cfg.slots.get(slot).cloned() else {
        let _ = tx.send(Ev::Err("Invalid slot.".into()));
        return;
    };
    let max_tokens = cfg.max_tokens;
    let ollama_url = cfg.ollama_url.trim().trim_end_matches('/').to_string();
    let api_base = cfg.api_base_for(slot);
    let api_key = cfg.effective_api_key();
    let api_model = cfg.api_model_for(slot);

    thread::spawn(move || {
        let mut msgs = vec![json!({"role": "system", "content": sys})];
        let keep = if unlimited { 60 } else { 20 };
        let skip = history.len().saturating_sub(keep);
        for (user, t) in history.into_iter().skip(skip) {
            if !user && t.trim().is_empty() {
                continue;
            }
            msgs.push(json!({"role": if user { "user" } else { "assistant" }, "content": t}));
        }
        let mut body = json!({"messages": msgs, "stream": true});
        if !unlimited {
            body["max_tokens"] = json!(max_tokens);
        }

        let (endpoint, req_builder) = match sl.backend {
            Backend::Local => {
                let url = format!("http://127.0.0.1:{}/v1/chat/completions", sl.port);
                (url.clone(), ureq::post(&url))
            }
            Backend::Ollama => {
                body["model"] = json!(sl.model);
                let url = format!("{ollama_url}/v1/chat/completions");
                (url.clone(), ureq::post(&url))
            }
            Backend::Api => {
                body["model"] = json!(api_model);
                let url = format!("{api_base}/chat/completions");
                let mut r = ureq::post(&url).set("Authorization", &format!("Bearer {api_key}"));
                if api_base.contains("openrouter.ai") {
                    r = r.set("X-Title", "OPEN DOOM");
                }
                (url, r)
            }
        };

        let r = req_builder.timeout(Duration::from_secs(3600)).send_json(body);
        match r {
            Ok(resp) => {
                for line in std::io::BufReader::new(resp.into_reader()).lines() {
                    let Ok(line) = line else { break };
                    let Some(d) = line.strip_prefix("data: ") else { continue };
                    if d.trim() == "[DONE]" {
                        break;
                    }
                    if let Ok(v) = serde_json::from_str::<Value>(d) {
                        if let Some(t) = v["choices"][0]["delta"]["content"].as_str() {
                            let _ = tx.send(Ev::Token(slot, t.to_string()));
                        }
                    }
                }
                let _ = tx.send(Ev::Done(slot));
            }
            Err(e) => {
                let _ = tx.send(Ev::Err(format!("{} ({}) failed at {endpoint}: {e}", sl.name, sl.backend.label())));
            }
        }
    });
}

/// Fast keyword router across enabled ready slots (1..=6). Returns None if ambiguous.
pub fn keyword_route(text: &str, cfg: &Config, ready: &[bool; MAX_SLOTS]) -> Option<usize> {
    let lower = text.to_lowercase();
    let ready_ids: Vec<usize> = (0..MAX_SLOTS).filter(|&i| cfg.slots[i].enabled && ready[i]).collect();
    if ready_ids.is_empty() {
        return None;
    }
    if ready_ids.len() == 1 {
        return Some(ready_ids[0]);
    }
    let score = |slot: usize, words: &[&str]| -> usize {
        if !ready_ids.contains(&slot) {
            return 0;
        }
        words.iter().filter(|w| lower.contains(**w)).count()
    };
    let mut best: Option<(usize, usize)> = None;
    let role_checks: [(usize, &[&str]); 5] = [
        (2, &["code", "rust", "python", "java", "script", "bug", "error", "compile", "cargo", "git", "bash", "linux", "terminal", "function", "debug"]),
        (3, &["write", "essay", "email", "summary", "summarize", "readme", "doc", "translate", "rewrite", "draft"]),
        (1, &["plan", "research", "analyze", "architecture", "design", "deep", "compare", "step by step", "why", "explain thoroughly"]),
        (5, &["api", "cloud", "complex", "latest", "huge", "large project"]),
        (4, &["quick", "classify", "yes or no", "short", "ping"]),
    ];
    for (slot, words) in role_checks {
        let s = score(slot, words);
        if s > 0 && best.map(|(_, b)| s > b).unwrap_or(true) {
            best = Some((slot, s));
        }
    }
    best.map(|(slot, _)| slot)
}

/// Routes a user request to one of the active ready slots (0..6).
pub fn route_slot(text: String, cfg: &Config, ready: [bool; MAX_SLOTS], tx: Sender<Ev>) {
    let forced = cfg.force_slot.filter(|&s| s < MAX_SLOTS && cfg.slots[s].enabled && ready[s]);
    let kw = keyword_route(&text, cfg, &ready);
    let fallback = (0..MAX_SLOTS).find(|&i| cfg.slots[i].enabled && ready[i]).unwrap_or(0);
    let cfg_clone = cfg.clone();

    thread::spawn(move || {
        let chosen = if let Some(s) = forced {
            s
        } else if !cfg_clone.auto_route {
            fallback
        } else if let Some(s) = kw {
            s
        } else {
            // Quick LLM tie-breaker across ready slots when more than one is active
            let ready_ids: Vec<usize> = (0..MAX_SLOTS)
                .filter(|&i| cfg_clone.slots[i].enabled && ready[i])
                .collect();
            if ready_ids.len() <= 1 || cfg_clone.slots[fallback].backend != Backend::Local {
                fallback
            } else {
                let menu = ready_ids
                    .iter()
                    .map(|&i| format!("{}: {} ({})", i + 1, cfg_clone.slots[i].name, cfg_clone.slots[i].role))
                    .collect::<Vec<_>>()
                    .join("\n");
                let r = ureq::post(&format!("http://127.0.0.1:{}/v1/chat/completions", cfg_clone.slots[fallback].port))
                    .timeout(Duration::from_secs(12))
                    .send_json(json!({
                        "messages": [
                            {"role": "system", "content": format!("Pick the best slot number for the user request. Reply with ONLY a single digit.\n{menu}")},
                            {"role": "user", "content": text}
                        ],
                        "stream": false,
                        "max_tokens": 4,
                        "temperature": 0
                    }));
                r.ok()
                    .and_then(|r| r.into_json::<Value>().ok())
                    .and_then(|v| {
                        let s = v["choices"][0]["message"]["content"].as_str()?;
                        let d = s.chars().find(|c| c.is_ascii_digit())?.to_digit(10)? as usize;
                        let idx = d.checked_sub(1)?;
                        ready_ids.contains(&idx).then_some(idx)
                    })
                    .unwrap_or(fallback)
            }
        };
        let _ = tx.send(Ev::Routed(chosen));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_only_cpu_llama_cpp_archives() {
        let rel = json!({
            "assets": [
                {"name": "cudart-llama-b13531-bin-ubuntu-cuda-12.8-x64.tar.gz", "browser_download_url": "https://x/cuda"},
                {"name": "llama-b13531-bin-ubuntu-x64.tar.gz", "browser_download_url": "https://x/linux-cpu"},
                {"name": "llama-b13531-bin-win-cpu-x64.zip", "browser_download_url": "https://x/win-cpu"}
            ]
        });
        assert_eq!(find_engine_url(&rel, "bin-ubuntu-x64", &[".tar.gz", ".zip"]), Some("https://x/linux-cpu".into()));
        assert_eq!(find_engine_url(&rel, "bin-win-cpu-x64", &[".zip"]), Some("https://x/win-cpu".into()));
    }

    #[test]
    fn keyword_router_selects_coder_and_writer() {
        let mut cfg = Config::default();
        cfg.slots[0].enabled = true;
        cfg.slots[2].enabled = true;
        cfg.slots[3].enabled = true;
        let mut ready = [false; MAX_SLOTS];
        ready[0] = true;
        ready[2] = true;
        ready[3] = true;
        assert_eq!(keyword_route("fix this rust compile error", &cfg, &ready), Some(2));
        assert_eq!(keyword_route("write a short email summary", &cfg, &ready), Some(3));
    }
}
