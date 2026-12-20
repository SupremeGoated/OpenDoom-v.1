//! Persistent chat sessions (GUI + CLI resume) and long-term memory notes.
use crate::config::data_dir;
use crate::persistence::atomic_write;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

pub fn now_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

pub fn format_age(ts: u64) -> String {
    let diff = now_secs().saturating_sub(ts);
    if diff < 60 {
        "just now".into()
    } else if diff < 3600 {
        format!("{}m ago", diff / 60)
    } else if diff < 86400 {
        format!("{}h ago", diff / 3600)
    } else {
        format!("{}d ago", diff / 86400)
    }
}

pub fn chats_dir() -> PathBuf {
    let d = data_dir().join("chats");
    let _ = fs::create_dir_all(&d);
    d
}

pub fn memory_file() -> PathBuf {
    data_dir().join("memory.json")
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ChatMessage {
    pub is_user: bool,
    pub text: String,
    #[serde(default)]
    pub slot: usize,
    #[serde(default)]
    pub hidden: bool,
    #[serde(default)]
    pub ts: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ChatSession {
    pub id: String,
    pub title: String,
    pub created_at: u64,
    pub updated_at: u64,
    pub messages: Vec<ChatMessage>,
}

impl ChatSession {
    pub fn new() -> Self {
        let ts = now_secs();
        let pid = std::process::id();
        Self {
            id: format!("{ts}-{pid}-{}", next_seq()),
            title: "New chat".into(),
            created_at: ts,
            updated_at: ts,
            messages: vec![],
        }
    }

    pub fn update_title_if_default(&mut self) {
        if self.title == "New chat" {
            if let Some(m) = self.messages.iter().find(|m| m.is_user && !m.text.starts_with("[result]")) {
                let first: String = m.text.lines().next().unwrap_or("").trim().chars().take(42).collect();
                if !first.is_empty() {
                    self.title = first;
                }
            }
        }
    }

    pub fn to_history(&self) -> Vec<(bool, String)> {
        self.messages.iter().map(|m| (m.is_user, m.text.clone())).collect()
    }
}

impl Default for ChatSession {
    fn default() -> Self {
        Self::new()
    }
}

static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
fn next_seq() -> u64 {
    SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

#[derive(Clone, Debug)]
pub struct ChatSummary {
    pub id: String,
    pub title: String,
    pub updated_at: u64,
    pub msg_count: usize,
}

pub fn save_chat(session: &ChatSession) {
    if session.messages.is_empty() {
        return;
    }
    let mut s = session.clone();
    s.updated_at = now_secs();
    s.update_title_if_default();
    let path = chats_dir().join(format!("{}.json", s.id));
    if let Ok(json) = serde_json::to_string_pretty(&s) {
        let _ = atomic_write(&path, json.as_bytes());
    }
}

pub fn load_chat(id: &str) -> Option<ChatSession> {
    let clean = id.trim().trim_end_matches(".json");
    if clean.contains('/') || clean.contains('\\') || clean.contains("..") {
        return None;
    }
    let path = chats_dir().join(format!("{clean}.json"));
    let txt = fs::read_to_string(path).ok()?;
    serde_json::from_str(&txt).ok()
}

pub fn delete_chat(id: &str) {
    let clean = id.trim().trim_end_matches(".json");
    if clean.contains('/') || clean.contains('\\') || clean.contains("..") {
        return;
    }
    let _ = fs::remove_file(chats_dir().join(format!("{clean}.json")));
}

pub fn list_chats() -> Vec<ChatSummary> {
    let mut v = Vec::new();
    let Ok(rd) = fs::read_dir(chats_dir()) else { return v };
    for e in rd.flatten() {
        let path = e.path();
        if path.extension().and_then(|s| s.to_str()) != Some("json") {
            continue;
        }
        if let Ok(txt) = fs::read_to_string(&path) {
            if let Ok(s) = serde_json::from_str::<ChatSession>(&txt) {
                v.push(ChatSummary {
                    id: s.id,
                    title: s.title,
                    updated_at: s.updated_at,
                    msg_count: s.messages.len(),
                });
            }
        }
    }
    v.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
    v
}

pub fn load_latest_chat() -> Option<ChatSession> {
    let first = list_chats().into_iter().next()?;
    load_chat(&first.id)
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MemoryNote {
    pub id: u64,
    pub text: String,
    pub created_at: u64,
}

pub fn load_memory() -> Vec<MemoryNote> {
    fs::read_to_string(memory_file())
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn save_memory(notes: &[MemoryNote]) {
    if let Ok(json) = serde_json::to_string_pretty(notes) {
        let _ = atomic_write(&memory_file(), json.as_bytes());
    }
}

pub fn add_memory(text: &str) -> Vec<MemoryNote> {
    let clean = text.trim();
    let mut notes = load_memory();
    if clean.is_empty() {
        return notes;
    }
    if notes.iter().any(|n| n.text.eq_ignore_ascii_case(clean)) {
        return notes;
    }
    let next_id = notes.iter().map(|n| n.id).max().unwrap_or(0) + 1;
    notes.push(MemoryNote { id: next_id, text: clean.to_string(), created_at: now_secs() });
    save_memory(&notes);
    notes
}

pub fn remove_memory(id: u64) -> Vec<MemoryNote> {
    let mut notes = load_memory();
    notes.retain(|n| n.id != id);
    save_memory(&notes);
    notes
}

pub fn clear_memory() {
    save_memory(&[]);
}

pub fn memory_prompt_block(notes: &[MemoryNote]) -> String {
    if notes.is_empty() {
        return String::new();
    }
    let mut out = String::from(" Remembered user facts:\n");
    for n in notes.iter().rev().take(25).rev() {
        out.push_str(&format!("- {}\n", n.text));
    }
    out
}
