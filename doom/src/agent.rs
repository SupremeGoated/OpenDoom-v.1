//! Agent persona prompts, safe self-coding action parsing, permission gating, execution, and voice.
use crate::config::{data_dir, find_source_repo, workdir, Config};
use crate::engine::Ev;
use crate::storage::{add_memory, memory_prompt_block, MemoryNote};
use std::collections::HashSet;
use std::fs;
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::Sender;
use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};

const PERSONA_PROMPTS: [&str; 3] = [
    "You are DOOM in Calm mode: steady, clear, and direct. Give concise, factual answers and never invent details.",
    "You are DOOM in Sharp mode: fast, analytical, and precise. Focus on rigor, edge cases, and practical fixes. Only state facts you know. Be brief.",
    "You are DOOM: a focused, high-rigor local AI assistant. Combine calm clarity with sharp execution. Only state facts you know and never invent details. Be short.",
];

pub fn hidden_flags(cmd: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    let _ = cmd;
}

pub fn system_prompt(
    cfg: &Config,
    slot: usize,
    side: bool,
    visible: bool,
    memory: &[MemoryNote],
) -> String {
    let mut s = PERSONA_PROMPTS[cfg.persona.min(2)].to_string();
    s.push_str(&memory_prompt_block(memory));
    if side {
        s.push_str(" Another task is running on another slot. Answer briefly and do not emit action blocks.");
        return s;
    }
    if let Some(sl) = cfg.slots.get(slot) {
        s.push_str(&format!(" You are slot {} ({}) specialized in: {}.", slot + 1, sl.name, sl.role));
    }
    if cfg.agent {
        let os = if cfg!(windows) {
            "Windows (shell blocks run in PowerShell)"
        } else {
            "Linux/Unix (shell blocks run in sh; prefer non-interactive flags like -y)"
        };
        s.push_str(&format!(
            " You are an agent on the user's {os} computer. Working directory: {}. To act, output exactly ONE action block, then stop and wait for the result.\n\
Shell command:\n```sh\nCOMMAND\n```\n\
List directory (optional path, default workdir):\n```list PATH\n```\n\
Read a file (returns line numbers):\n```read PATH\n```\n\
Targeted search-and-replace edit (must match uniquely; auto-backs up):\n```patch PATH\n<<<SEARCH\nOLD EXACT TEXT\n===\nNEW TEXT\n>>>\n```\n\
Create or replace a whole file (use 4 backticks ```` if the file contains ```):\n````write PATH\nFILE CONTENT\n````\n\
Run self-build check & unit tests (cargo check + cargo test --lib):\n```verify\n```\n\
Open something on screen:\n```open URL_OR_PATH\n```\n\
Save a lasting fact to memory:\n```remember\nFACT\n```\n\
When the task is done, reply with a short summary and NO action block. Never use sudo or delete things unless explicitly asked.",
            workdir(cfg).display()
        ));
        if let Some(repo) = find_source_repo(cfg) {
            s.push_str(&format!(
                " Self-coding repo detected at: {} (Rust crate: {}). Use `@repo/PATH` (for example `@repo/doom/src/agent.rs`) to inspect or edit your own source code. Always read before editing, prefer `patch` for surgical changes, and run `verify` after edits to confirm compilation and tests pass.",
                repo.display(),
                repo.join("doom").display()
            ));
        }
        if visible {
            s.push_str(" Visible mode is ON ('show me'): you may open pages, apps, or files on screen and explain briefly what you do.");
        } else {
            s.push_str(" Background mode is ON (default): work silently in the background; do NOT use `open`, use shell commands and files instead.");
        }
    }
    s
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Act {
    Sh(String),
    Read(String),
    List(String),
    Write(String, String),
    Patch(String, String, String),
    Verify,
    Open(String),
    Remember(String),
}

impl Act {
    pub fn short(&self) -> String {
        let t = match self {
            Act::Sh(c) => c.clone(),
            Act::Read(p) => format!("read {p}"),
            Act::List(p) if p.is_empty() => "list workdir".into(),
            Act::List(p) => format!("list {p}"),
            Act::Write(p, _) => format!("write {p}"),
            Act::Patch(p, _, _) => format!("patch {p}"),
            Act::Verify => "cargo verify (check + test)".into(),
            Act::Open(u) => format!("open {u}"),
            Act::Remember(m) => format!("remember {m}"),
        };
        t.chars().take(58).collect()
    }
    pub fn describe(&self) -> String {
        match self {
            Act::Sh(c) => format!("Run command:\n{c}"),
            Act::Read(p) => format!("Read file: {p}"),
            Act::List(p) if p.is_empty() => "List files in working directory".into(),
            Act::List(p) => format!("List files in: {p}"),
            Act::Write(p, b) => format!(
                "Write file: {p} ({} bytes)\n{}",
                b.len(),
                b.chars().take(240).collect::<String>()
            ),
            Act::Patch(p, old, new) => format!(
                "Patch file: {p}\n- {}\n+ {}",
                old.chars().take(120).collect::<String>(),
                new.chars().take(120).collect::<String>()
            ),
            Act::Verify => "Verify self-build: run `cargo check` and `cargo test --lib` in repo/doom".into(),
            Act::Open(u) => format!("Open on screen: {u}"),
            Act::Remember(m) => format!("Save to memory: {m}"),
        }
    }
}

fn parse_fence_open(line: &str) -> Option<(char, usize, String)> {
    let trimmed = line.trim_start();
    let mut chars = trimmed.chars();
    let first = chars.next()?;
    if first != '`' && first != '~' {
        return None;
    }
    let len = trimmed.chars().take_while(|&c| c == first).count();
    if len < 3 {
        return None;
    }
    let header = trimmed[len..].trim().to_string();
    Some((first, len, header))
}

fn is_fence_close(line: &str, ch: char, min_len: usize) -> bool {
    let trimmed = line.trim();
    let count = trimmed.chars().take_while(|&c| c == ch).count();
    count >= min_len && count == trimmed.len()
}

/// Parses fenced blocks while properly supporting nested ``` inside 4+ backtick/tilde fences.
fn parse_fenced_blocks(t: &str) -> Vec<(bool, String, String)> {
    let mut out = Vec::new();
    let mut cur_outside: Vec<&str> = Vec::new();
    let mut active: Option<(char, usize, String, Vec<&str>)> = None;

    for raw_line in t.lines() {
        let line = raw_line.trim_end_matches('\r');
        if let Some((ch, min_len, header, mut body)) = active.take() {
            if is_fence_close(line, ch, min_len) {
                out.push((true, header, body.join("\n")));
            } else {
                body.push(line);
                active = Some((ch, min_len, header, body));
            }
        } else if let Some((ch, len, header)) = parse_fence_open(line) {
            if !cur_outside.is_empty() {
                out.push((false, String::new(), cur_outside.join("\n")));
                cur_outside.clear();
            }
            active = Some((ch, len, header, Vec::new()));
        } else {
            cur_outside.push(line);
        }
    }
    if let Some((_, _, header, body)) = active {
        // Keep unclosed block as outside text so partial streams stay visible
        let mut s = format!("```{header}\n{}", body.join("\n"));
        if !cur_outside.is_empty() {
            s = format!("{}\n{s}", cur_outside.join("\n"));
        }
        out.push((false, String::new(), s));
    } else if !cur_outside.is_empty() {
        out.push((false, String::new(), cur_outside.join("\n")));
    }
    out
}

fn parse_patch_body(body: &str) -> Option<(String, String)> {
    let mut mode = 0u8; // 0 = before search, 1 = in search, 2 = in replace
    let mut old_lines = Vec::new();
    let mut new_lines = Vec::new();
    for line in body.lines() {
        let tr = line.trim();
        if mode == 0 && (tr == "<<<SEARCH" || tr == "<<<<<<< SEARCH") {
            mode = 1;
        } else if mode == 1 && (tr == "===" || tr == "=======") {
            mode = 2;
        } else if mode == 2 && (tr == ">>>" || tr == ">>>>>>> REPLACE" || tr == ">>>REPLACE") {
            return Some((old_lines.join("\n"), new_lines.join("\n")));
        } else if mode == 1 {
            old_lines.push(line);
        } else if mode == 2 {
            new_lines.push(line);
        }
    }
    None
}

fn is_action_header(head: &str) -> bool {
    let h = head.trim();
    let low = h.to_lowercase();
    matches!(
        low.as_str(),
        "sh" | "bash" | "shell" | "powershell" | "pwsh" | "cmd" | "verify" | "check" | "list" | "open" | "remember"
    ) || h.starts_with("write ")
        || h.starts_with("patch ")
        || h.starts_with("read ")
        || h.starts_with("list ")
        || h.starts_with("open ")
        || h.starts_with("remember ")
}

pub fn parse_act(t: &str) -> Option<Act> {
    for (is_code, head, body) in parse_fenced_blocks(t) {
        if !is_code {
            continue;
        }
        let head = head.trim();
        let body_trim = body.trim_end();
        if let Some(path) = head.strip_prefix("write ") {
            let p = path.trim();
            if !p.is_empty() {
                return Some(Act::Write(p.to_string(), body_trim.to_string()));
            }
        }
        if let Some(path) = head.strip_prefix("patch ") {
            let p = path.trim();
            if !p.is_empty() {
                if let Some((old, new)) = parse_patch_body(&body) {
                    return Some(Act::Patch(p.to_string(), old, new));
                }
            }
        }
        if let Some(path) = head.strip_prefix("read ") {
            let p = path.trim();
            if !p.is_empty() {
                return Some(Act::Read(p.to_string()));
            }
        }
        if head == "list" || head.starts_with("list ") {
            let p = head.strip_prefix("list").unwrap_or("").trim();
            let p = if p.is_empty() { body.trim() } else { p };
            return Some(Act::List(p.to_string()));
        }
        if matches!(head.to_lowercase().as_str(), "verify" | "check") {
            return Some(Act::Verify);
        }
        if head == "open" || head.starts_with("open ") {
            let u = head.strip_prefix("open").unwrap_or("").trim();
            let u = if u.is_empty() { body.trim() } else { u };
            if !u.is_empty() {
                return Some(Act::Open(u.to_string()));
            }
        }
        if head == "remember" || head.starts_with("remember ") {
            let m = head.strip_prefix("remember").unwrap_or("").trim();
            let m = if m.is_empty() { body.trim() } else { m };
            if !m.is_empty() {
                return Some(Act::Remember(m.to_string()));
            }
        }
        if matches!(
            head.to_lowercase().as_str(),
            "sh" | "bash" | "shell" | "powershell" | "pwsh" | "cmd"
        ) && !body.trim().is_empty()
        {
            return Some(Act::Sh(body.trim().to_string()));
        }
    }
    None
}

/// Strips action blocks (including nested fences) while keeping normal prose/code examples visible.
pub fn strip_blocks(t: &str) -> String {
    let mut parts = Vec::new();
    for (is_code, head, body) in parse_fenced_blocks(t) {
        if is_code {
            if !is_action_header(&head) {
                parts.push(format!("```{head}\n{body}\n```"));
            }
        } else if !body.trim().is_empty() {
            parts.push(body);
        }
    }
    parts.join("\n").trim().to_string()
}

fn has_parent_dir(p: &str) -> bool {
    Path::new(p.trim())
        .components()
        .any(|c| matches!(c, Component::ParentDir))
}

fn resolve_simple(wd: &Path, p: &str) -> PathBuf {
    let pb = PathBuf::from(p.trim());
    if pb.is_absolute() { pb } else { wd.join(pb) }
}

fn resolve_path(wd: &Path, repo: Option<&Path>, p: &str) -> Result<PathBuf, String> {
    let raw = p.trim();
    if raw == "@repo" || raw.starts_with("@repo/") || raw.starts_with("@repo\\") {
        let Some(r) = repo else {
            return Err("No OPEN DOOM source repo configured. Set 'Source repo' in Settings -> Agent & Limits.".into());
        };
        let rest = raw.strip_prefix("@repo").unwrap_or("").trim_start_matches(['/', '\\']);
        if has_parent_dir(rest) {
            return Err("Refusing parent-directory ('..') path inside @repo.".into());
        }
        return Ok(if rest.is_empty() { r.to_path_buf() } else { r.join(rest) });
    }
    Ok(resolve_simple(wd, raw))
}

const RISKY: &[&str] = &[
    "sudo", "su", "rm", "dd", "mkfs", "fdisk", "shutdown", "reboot", "chmod", "chown",
    "kill", "killall", "mv", "format", "del", "rmdir", "rd", "remove-item", "stop-process",
    "passwd", "iex", "invoke-expression",
];

/// What "always / this session" can remember. None = ask every time.
pub fn perm_key(a: &Act, wd: &PathBuf) -> Option<String> {
    match a {
        Act::Sh(c) => {
            if c.chars().any(|ch| "&;|`><$\n".contains(ch)) {
                return None;
            }
            let w = c.split_whitespace().next()?.to_lowercase();
            let w = w.rsplit(|ch| ch == '/' || ch == '\\').next()?.to_string();
            if RISKY.contains(&w.as_str()) {
                None
            } else {
                Some(format!("app:{w}"))
            }
        }
        Act::Read(p) | Act::List(p) => {
            if has_parent_dir(p) {
                None
            } else {
                Some("read:files".into())
            }
        }
        Act::Write(p, _) | Act::Patch(p, _, _) => {
            let trimmed = p.trim();
            if has_parent_dir(trimmed) {
                return None;
            }
            if trimmed == "@repo" || trimmed.starts_with("@repo/") || trimmed.starts_with("@repo\\") {
                return Some("repo:edit".into());
            }
            let full = resolve_simple(wd, trimmed);
            Some(format!("dir:{}", full.parent()?.to_string_lossy()))
        }
        Act::Verify => Some("app:cargo-verify".into()),
        Act::Open(_) => Some("open:any".into()),
        Act::Remember(_) => Some("mem:save".into()),
    }
}

pub fn pretty(k: &str) -> String {
    if let Some(a) = k.strip_prefix("app:") {
        if a == "cargo-verify" {
            "running cargo check/test".into()
        } else {
            format!("'{a}'")
        }
    } else if let Some(d) = k.strip_prefix("dir:") {
        format!("this folder ({d})")
    } else if k == "read:files" {
        "reading & listing files".into()
    } else if k == "repo:edit" {
        "editing the OPEN DOOM repo".into()
    } else if k == "mem:save" {
        "saving memory".into()
    } else {
        "opening things".into()
    }
}

pub fn perm_file() -> PathBuf {
    data_dir().join("permissions.txt")
}

pub fn load_perms() -> HashSet<String> {
    fs::read_to_string(perm_file())
        .map(|s| s.lines().map(String::from).filter(|l| !l.is_empty()).collect())
        .unwrap_or_default()
}

pub fn save_perm(k: &str) {
    if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(perm_file()) {
        let _ = writeln!(f, "{k}");
    }
}

pub struct Perms {
    pub session: HashSet<String>,
    pub always: HashSet<String>,
}

impl Perms {
    pub fn new() -> Self {
        Perms { session: HashSet::new(), always: load_perms() }
    }
    pub fn allowed(&self, key: &str) -> bool {
        self.session.iter().chain(self.always.iter()).any(|e| {
            if key == e {
                return true;
            }
            match (key.strip_prefix("dir:"), e.strip_prefix("dir:")) {
                (Some(k), Some(d)) => Path::new(k).starts_with(d),
                _ => false,
            }
        })
    }
}

impl Default for Perms {
    fn default() -> Self {
        Self::new()
    }
}

fn backup_file_if_source(target: &Path) -> Option<PathBuf> {
    if !target.is_file() {
        return None;
    }
    let ext = target.extension().and_then(|s| s.to_str()).unwrap_or("").to_lowercase();
    if !matches!(
        ext.as_str(),
        "rs" | "toml" | "yml" | "yaml" | "sh" | "ps1" | "md" | "json" | "txt" | "wxs" | "py" | "js" | "ts"
    ) {
        return None;
    }
    let bdir = data_dir().join("backups");
    fs::create_dir_all(&bdir).ok()?;
    let fname = target.file_name().and_then(|s| s.to_str()).unwrap_or("file");
    let ts = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    let dest = bdir.join(format!("{fname}.{ts}.bak"));
    fs::copy(target, &dest).ok()?;
    Some(dest)
}

fn cap_output(s: &str, max_chars: usize) -> String {
    let total = s.chars().count();
    if total <= max_chars {
        return s.to_string();
    }
    let head_len = max_chars / 3;
    let tail_len = max_chars - head_len;
    let head: String = s.chars().take(head_len).collect();
    let tail: String = s.chars().skip(total - tail_len).collect();
    let omitted = total - head_len - tail_len;
    format!("{head}\n...[truncated {omitted} chars]...\n{tail}")
}

fn list_dir_recursive(root: &Path, base: &Path, depth: usize, out: &mut Vec<String>) {
    if depth > 3 || out.len() >= 300 {
        return;
    }
    let Ok(rd) = fs::read_dir(root) else { return };
    let mut entries: Vec<_> = rd.flatten().collect();
    entries.sort_by_key(|e| e.file_name());
    for e in entries {
        if out.len() >= 300 {
            out.push("... (capped at 300 entries)".into());
            return;
        }
        let name = e.file_name().to_string_lossy().to_string();
        if matches!(name.as_str(), "target" | ".git" | "node_modules" | "__pycache__") {
            continue;
        }
        let path = e.path();
        let rel = path.strip_prefix(base).unwrap_or(&path).display().to_string();
        if path.is_dir() {
            out.push(format!("{rel}/"));
            list_dir_recursive(&path, base, depth + 1, out);
        } else {
            let sz = fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
            out.push(format!("{rel} ({sz} B)"));
        }
    }
}

pub fn exec(act: Act, wd: PathBuf, tx: Sender<Ev>) {
    exec_with_repo(act, wd, None, tx);
}

pub fn exec_with_repo(act: Act, wd: PathBuf, repo: Option<PathBuf>, tx: Sender<Ev>) {
    thread::spawn(move || {
        let mut cap = 12_000usize;
        let out = match act {
            Act::Sh(c) => {
                let mut cmd = if cfg!(windows) {
                    let mut x = Command::new("powershell");
                    x.args(["-NoProfile", "-Command", &c]);
                    x
                } else {
                    let mut x = Command::new("sh");
                    x.arg("-c").arg(&c);
                    x
                };
                cmd.current_dir(&wd);
                hidden_flags(&mut cmd);
                match cmd.output() {
                    Ok(o) => {
                        let mut text = format!(
                            "{}{}",
                            String::from_utf8_lossy(&o.stdout),
                            String::from_utf8_lossy(&o.stderr)
                        );
                        if !o.status.success() {
                            if let Some(code) = o.status.code() {
                                text.push_str(&format!("\n[exit code: {code}]"));
                            } else {
                                text.push_str("\n[terminated by signal]");
                            }
                        }
                        text
                    }
                    Err(e) => format!("Failed to run: {e}"),
                }
            }
            Act::List(p) => {
                let target = if p.trim().is_empty() {
                    Ok(wd.clone())
                } else {
                    resolve_path(&wd, repo.as_deref(), &p)
                };
                match target {
                    Ok(dir) if dir.is_dir() => {
                        let mut rows = Vec::new();
                        list_dir_recursive(&dir, &dir, 0, &mut rows);
                        if rows.is_empty() {
                            format!("(empty directory: {})", dir.display())
                        } else {
                            format!("Files in {}:\n{}", dir.display(), rows.join("\n"))
                        }
                    }
                    Ok(dir) => format!("Directory not found: {}", dir.display()),
                    Err(e) => e,
                }
            }
            Act::Read(p) => {
                cap = 14_000;
                match resolve_path(&wd, repo.as_deref(), &p) {
                    Ok(f) => match fs::read(&f) {
                        Ok(bytes) => {
                            let text = String::from_utf8_lossy(&bytes);
                            let numbered: Vec<String> = text
                                .lines()
                                .enumerate()
                                .map(|(i, l)| format!("{:4}: {l}", i + 1))
                                .collect();
                            format!("File {} ({} bytes):\n{}", f.display(), bytes.len(), numbered.join("\n"))
                        }
                        Err(e) => format!("Read failed ({}): {e}", f.display()),
                    },
                    Err(e) => e,
                }
            }
            Act::Write(p, body) => match resolve_path(&wd, repo.as_deref(), &p) {
                Ok(f) => {
                    let bak = backup_file_if_source(&f);
                    if let Some(d) = f.parent() {
                        let _ = fs::create_dir_all(d);
                    }
                    match fs::write(&f, &body) {
                        Ok(()) => match bak {
                            Some(bp) => format!(
                                "Wrote {} bytes to {} (backup: {})",
                                body.len(),
                                f.display(),
                                bp.display()
                            ),
                            None => format!("Wrote {} bytes to {}", body.len(), f.display()),
                        },
                        Err(e) => format!("Write failed: {e}"),
                    }
                }
                Err(e) => e,
            },
            Act::Patch(p, old, new) => match resolve_path(&wd, repo.as_deref(), &p) {
                Ok(f) => {
                    if old.is_empty() {
                        "Patch failed: SEARCH block is empty.".into()
                    } else {
                        match fs::read_to_string(&f) {
                            Ok(src) => {
                                let count = src.matches(&old).count();
                                if count == 0 {
                                    format!(
                                        "Patch failed: exact SEARCH block not found in {}. Read the file first and match indentation/text exactly.",
                                        f.display()
                                    )
                                } else if count > 1 {
                                    format!(
                                        "Patch failed: SEARCH block matched {count} places in {}. Include more surrounding lines so it is unique.",
                                        f.display()
                                    )
                                } else {
                                    let bak = backup_file_if_source(&f);
                                    let updated = src.replacen(&old, &new, 1);
                                    match fs::write(&f, &updated) {
                                        Ok(()) => match bak {
                                            Some(bp) => format!(
                                                "Patched {} cleanly (backup: {}).",
                                                f.display(),
                                                bp.display()
                                            ),
                                            None => format!("Patched {} cleanly.", f.display()),
                                        },
                                        Err(e) => format!("Patch write failed: {e}"),
                                    }
                                }
                            }
                            Err(e) => format!("Patch read failed ({}): {e}", f.display()),
                        }
                    }
                }
                Err(e) => e,
            },
            Act::Verify => match repo {
                None => "No OPEN DOOM source repo configured. Set 'Source repo' in Settings -> Agent & Limits.".into(),
                Some(r) => {
                    let crate_dir = if r.join("doom").join("Cargo.toml").is_file() {
                        r.join("doom")
                    } else {
                        r
                    };
                    let _ = tx.send(Ev::Status(format!("Running cargo check in {}...", crate_dir.display())));
                    let mut chk = Command::new("cargo");
                    chk.current_dir(&crate_dir).args(["check", "--message-format=short"]);
                    hidden_flags(&mut chk);
                    match chk.output() {
                        Err(e) => format!("Could not run cargo: {e} (install Rust via https://rustup.rs/)"),
                        Ok(o) if !o.status.success() => format!(
                            "cargo check FAILED ({}):\n{}{}",
                            crate_dir.display(),
                            String::from_utf8_lossy(&o.stdout),
                            String::from_utf8_lossy(&o.stderr)
                        ),
                        Ok(_) => {
                            let _ = tx.send(Ev::Status("cargo check passed! Running cargo test --lib...".into()));
                            let mut tst = Command::new("cargo");
                            tst.current_dir(&crate_dir).args(["test", "--lib"]);
                            hidden_flags(&mut tst);
                            match tst.output() {
                                Err(e) => format!("cargo check PASSED, but cargo test failed to start: {e}"),
                                Ok(to) => {
                                    let head = if to.status.success() {
                                        "cargo check & cargo test --lib PASSED"
                                    } else {
                                        "cargo check PASSED, cargo test --lib FAILED"
                                    };
                                    format!(
                                        "{head} ({}):\n{}{}",
                                        crate_dir.display(),
                                        String::from_utf8_lossy(&to.stdout),
                                        String::from_utf8_lossy(&to.stderr)
                                    )
                                }
                            }
                        }
                    }
                }
            },
            Act::Open(u) => {
                let mut cmd = if cfg!(windows) {
                    let mut x = Command::new("cmd");
                    x.args(["/C", "start", "", &u]);
                    x
                } else if cfg!(target_os = "macos") {
                    let mut x = Command::new("open");
                    x.arg(&u);
                    x
                } else {
                    let mut x = Command::new("xdg-open");
                    x.arg(&u);
                    x
                };
                hidden_flags(&mut cmd);
                match cmd.spawn() {
                    Ok(_) => format!("Opened {u}"),
                    Err(e) => format!("Could not open: {e}"),
                }
            }
            Act::Remember(fact) => {
                add_memory(&fact);
                let _ = tx.send(Ev::Remembered(fact.clone()));
                format!("Saved to memory: {fact}")
            }
        };
        let out = cap_output(out.trim(), cap);
        let _ = tx.send(Ev::ActionResult(if out.is_empty() {
            "(done, no output)".into()
        } else {
            out
        }));
    });
}

// ---------- voice ----------
fn ps(script: &str, text: &str) -> Result<String, String> {
    if !cfg!(windows) {
        return Err("Mic input works on Windows only for now (Linux TTS uses espeak-ng/spd-say).".into());
    }
    let mut cmd = Command::new("powershell");
    cmd.args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", script])
        .env("DOOM_TEXT", text);
    hidden_flags(&mut cmd);
    let o = cmd.output().map_err(|e| e.to_string())?;
    Ok(String::from_utf8_lossy(&o.stdout).trim().to_string())
}

pub fn speak(text: String) -> thread::JoinHandle<()> {
    thread::spawn(move || {
        if text.trim().is_empty() {
            return;
        }
        if cfg!(windows) {
            let _ = ps(
                "Add-Type -AssemblyName System.Speech; $s=New-Object System.Speech.Synthesis.SpeechSynthesizer; $s.Speak($env:DOOM_TEXT)",
                &text,
            );
        } else if Command::new("espeak-ng").arg(&text).status().is_err() {
            let _ = Command::new("spd-say").arg(&text).status();
        }
    })
}

pub fn listen(tx: Sender<Ev>) {
    thread::spawn(move || {
        let s = "Add-Type -AssemblyName System.Speech; $r=New-Object System.Speech.Recognition.SpeechRecognitionEngine; $r.LoadGrammar((New-Object System.Speech.Recognition.DictationGrammar)); $r.SetInputToDefaultAudioDevice(); $x=$r.Recognize([TimeSpan]::FromSeconds(8)); if($x){$x.Text}";
        let _ = tx.send(match ps(s, "") {
            Ok(t) if !t.is_empty() => Ev::Heard(t),
            Ok(_) => Ev::Err("Heard nothing.".into()),
            Err(e) => Ev::Err(e),
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_actions_without_false_positive_openssl() {
        assert_eq!(parse_act("```openssl\nfoo\n```"), None);
        assert_eq!(
            parse_act("```open https://example.com\n```"),
            Some(Act::Open("https://example.com".into()))
        );
        assert_eq!(
            parse_act("```remember\nUser prefers Linux\n```"),
            Some(Act::Remember("User prefers Linux".into()))
        );
        assert_eq!(
            parse_act("```sh\necho hi\n```"),
            Some(Act::Sh("echo hi".into()))
        );
        assert_eq!(
            parse_act("```write hello.txt\nworld\n```"),
            Some(Act::Write("hello.txt".into(), "world".into()))
        );
        assert_eq!(parse_act("```read @repo/doom/src/agent.rs\n```"), Some(Act::Read("@repo/doom/src/agent.rs".into())));
        assert_eq!(parse_act("```list @repo/doom/src\n```"), Some(Act::List("@repo/doom/src".into())));
        assert_eq!(parse_act("```verify\n```"), Some(Act::Verify));
    }

    #[test]
    fn parses_nested_backticks_inside_four_backtick_write() {
        let msg = "Updating agent:\n````write @repo/doom/src/demo.md\nUse:\n```sh\necho hi\n```\nDone.\n````\n";
        assert_eq!(
            parse_act(msg),
            Some(Act::Write(
                "@repo/doom/src/demo.md".into(),
                "Use:\n```sh\necho hi\n```\nDone.".into()
            ))
        );
        assert_eq!(strip_blocks(msg), "Updating agent:");
    }

    #[test]
    fn parses_patch_block() {
        let msg = "```patch @repo/doom/src/lib.rs\n<<<SEARCH\nlet x = 1;\n===\nlet x = 2;\n>>>\n```";
        assert_eq!(
            parse_act(msg),
            Some(Act::Patch("@repo/doom/src/lib.rs".into(), "let x = 1;".into(), "let x = 2;".into()))
        );
    }

    #[test]
    fn perm_key_blocks_risky_shell_and_chaining_and_traversal() {
        let wd = PathBuf::from("/tmp/doom");
        assert_eq!(perm_key(&Act::Sh("ls -la".into()), &wd), Some("app:ls".into()));
        assert_eq!(perm_key(&Act::Sh("rm -rf foo".into()), &wd), None);
        assert_eq!(perm_key(&Act::Sh("echo hi && ls".into()), &wd), None);
        assert_eq!(perm_key(&Act::Patch("@repo/../secret".into(), "a".into(), "b".into()), &wd), None);
        assert_eq!(perm_key(&Act::Patch("@repo/doom/src/agent.rs".into(), "a".into(), "b".into()), &wd), Some("repo:edit".into()));
    }
}
