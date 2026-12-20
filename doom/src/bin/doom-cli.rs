//! doom (CLI): shares config, 6 model slots, Ollama/API providers, chats, and memory with the GUI.
use open_doom::*;
use std::io::{self, Write};
use std::process::Child;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};

const HELP: &str = "OPEN DOOM CLI (pure Rust — fast, low storage, Linux-friendly)
  doom \"your task\"            run one task (auto-saved to chat history)
  doom                        interactive mode (type /help for commands)
  doom gui                    open the desktop application
  doom --show \"task\"          visible mode (allows opening apps/pages on screen)
  doom --slot N \"task\"        force model slot 1..6 (default: auto-route)
  doom --resume [ID]          resume latest saved chat (or specific chat ID)
  doom --new                  start a fresh chat session
  doom --chats                list saved chats (shared with GUI)
  doom --models               show PC specs, detected GGUF files, and Ollama models
  doom --memory               list saved long-term memory notes
  doom --remember \"fact\"      save a fact to persistent memory
  doom --status               show config paths, active slots, and providers

Interactive commands:
  /new  /chats  /resume [id]  /memory  /remember <fact>  /forget <id>
  /models  /slot <1-6|auto>  /show  /bg  /help  exit";

fn print_models(cfg: &Config) {
    let hw = HardwareInfo::detect();
    println!("PC: {}", hw.summary());
    println!("\nGGUF search folders:");
    for d in models_dirs() {
        println!("  {}", d.display());
    }
    println!("\nLocal & catalog models:");
    for m in list_models() {
        let tag = if m.local_path.is_some() { "READY" } else { "download" };
        println!("  [{tag}] {}", m.label);
    }
    println!("\nOllama ({}):", cfg.ollama_url);
    match detect_ollama_models(&cfg.ollama_url) {
        Ok(list) if list.is_empty() => println!("  (running, no models pulled)"),
        Ok(list) => {
            for m in list {
                println!("  [ollama] {m}");
            }
        }
        Err(e) => println!("  ({e})"),
    }
}

fn print_status(cfg: &Config) {
    let hw = HardwareInfo::detect();
    println!("PC: {}", hw.summary());
    println!("Data dir:   {}", data_dir().display());
    println!("Engine dir: {}", engine_dir().display());
    println!("Work dir:   {}", workdir(cfg).display());
    println!("Source repo: {}", find_source_repo(cfg).map(|p| p.display().to_string()).unwrap_or_else(|| "(not detected)".into()));
    println!("Config:     {}", config_path().display());
    println!("Memory:     {} note(s) at {}", load_memory().len(), memory_file().display());
    println!("Chats:      {} saved at {}", list_chats().len(), chats_dir().display());
    println!("Default mode: {}", if cfg.visible_default { "visible (show)" } else { "background" });
    println!("API key set: {}", if cfg.effective_api_key().is_empty() { "no" } else { "yes" });
    println!("\nSlots (1..6):");
    for (i, sl) in cfg.slots.iter().enumerate() {
        let en = if sl.enabled { "ON " } else { "off" };
        println!(
            "  S{} [{en}] {:<7} ({:<10}) model={}  role={}",
            i + 1,
            sl.name,
            sl.backend.label(),
            if sl.model.is_empty() { &cfg.api_model } else { &sl.model },
            sl.role
        );
    }
}

fn print_chats() {
    let chats = list_chats();
    if chats.is_empty() {
        println!("No saved chats yet.");
        return;
    }
    for c in chats.iter().take(20) {
        println!("  {} | {:>3} msgs | {:<9} | {}", c.id, c.msg_count, format_age(c.updated_at), c.title);
    }
}

fn print_memory() {
    let notes = load_memory();
    if notes.is_empty() {
        println!("No memory notes saved yet. Use: doom --remember \"fact\"");
        return;
    }
    for n in notes {
        println!("  #{}: {}", n.id, n.text);
    }
}

fn ask_permission(a: &Act, key: &Option<String>, perms: &mut Perms) -> bool {
    eprintln!("\nDOOM needs permission:\n{}", a.describe());
    match key {
        Some(k) => eprint!("[t] this time  [s] this session  [a] always {}  [n] no > ", pretty(k)),
        None => eprint!("[t] this time  [n] no > "),
    }
    let _ = io::stderr().flush();
    let mut l = String::new();
    io::stdin().read_line(&mut l).ok();
    match (l.trim().to_lowercase().as_str(), key) {
        ("t", _) | ("y", _) | ("yes", _) => true,
        ("s", Some(k)) => {
            perms.session.insert(k.clone());
            true
        }
        ("a", Some(k)) => {
            save_perm(k);
            perms.always.insert(k.clone());
            true
        }
        _ => false,
    }
}

#[allow(clippy::too_many_arguments)]
fn run_task(
    cfg: &Config,
    rx: &Receiver<Ev>,
    tx: &Sender<Ev>,
    session: &mut ChatSession,
    perms: &mut Perms,
    memory: &mut Vec<MemoryNote>,
    ready: [bool; MAX_SLOTS],
    text: String,
    force_show: bool,
) {
    let visible = force_show || cfg.visible_default || text.to_lowercase().contains("show me");
    session.messages.push(ChatMessage {
        is_user: true,
        text: text.clone(),
        slot: 0,
        hidden: false,
        ts: now_secs(),
    });
    save_chat(session);

    route_slot(text, cfg, ready, tx.clone());
    let slot = loop {
        match rx.recv() {
            Ok(Ev::Routed(l)) => break l,
            Ok(Ev::Err(e)) => {
                eprintln!("{e}");
                return;
            }
            Ok(_) => {}
            Err(_) => return,
        }
    };
    eprintln!("[S{}:{} ({})]", slot + 1, cfg.slot_name(slot), cfg.slots[slot].backend.label());
    let wd = workdir(cfg);
    let live = visible || !cfg.agent;
    let unlimited = cfg.hyper || cfg.slots[slot].backend == Backend::Api;
    let mut steps = 0;

    loop {
        let sys = system_prompt(cfg, slot, false, visible, memory);
        chat_slot(session.to_history(), sys, unlimited, cfg, slot, tx.clone());
        let mut full = String::new();
        loop {
            match rx.recv() {
                Ok(Ev::Token(_, t)) => {
                    if live {
                        print!("{t}");
                        let _ = io::stdout().flush();
                    }
                    full.push_str(&t);
                }
                Ok(Ev::Done(_)) => break,
                Ok(Ev::Err(e)) => {
                    eprintln!("\n{e}");
                    return;
                }
                Ok(_) => {}
                Err(_) => return,
            }
        }
        session.messages.push(ChatMessage {
            is_user: false,
            text: full.clone(),
            slot,
            hidden: false,
            ts: now_secs(),
        });
        save_chat(session);

        let act = if cfg.agent { parse_act(&full) } else { None };
        match act {
            None => {
                if live {
                    println!();
                } else {
                    println!("{}", strip_blocks(&full));
                }
                if cfg.voice {
                    let _ = speak(strip_blocks(&full)).join();
                }
                return;
            }
            Some(a) => {
                let result = if matches!(a, Act::Open(_)) && !visible {
                    "Background mode is active. Use shell commands or files, or pass --show / say 'show me'.".to_string()
                } else {
                    let key = perm_key(&a, &wd);
                    let ok = key.as_ref().map(|k| perms.allowed(k)).unwrap_or(false);
                    if ok || ask_permission(&a, &key, perms) {
                        if visible {
                            println!("\n[action] {}", a.short());
                        } else {
                            eprintln!("[working] {}", a.short());
                        }
                        exec_with_repo(a.clone(), wd.clone(), find_source_repo(cfg), tx.clone());
                        loop {
                            match rx.recv() {
                                Ok(Ev::ActionResult(o)) => break o,
                                Ok(Ev::Remembered(_)) => {
                                    *memory = load_memory();
                                }
                                Ok(Ev::Status(s)) => eprintln!("[status] {s}"),
                                Ok(_) => {}
                                Err(_) => return,
                            }
                        }
                    } else {
                        "The user did not allow this action.".to_string()
                    }
                };
                if visible {
                    println!("{result}");
                }
                session.messages.push(ChatMessage {
                    is_user: true,
                    text: format!("[result]\n{result}"),
                    slot,
                    hidden: !visible,
                    ts: now_secs(),
                });
                save_chat(session);
                steps += 1;
                if !unlimited && steps >= cfg.max_steps {
                    eprintln!("Step limit ({}) reached.", cfg.max_steps);
                    return;
                }
            }
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "-h" || a == "--help") {
        println!("{HELP}");
        return;
    }
    if args.first().map(|a| a == "gui").unwrap_or(false) {
        let name = if cfg!(windows) { "doom-gui.exe" } else { "doom-gui" };
        let beside = std::env::current_exe()
            .ok()
            .and_then(|e| e.parent().map(|d| d.join(name)))
            .filter(|p| p.exists());
        let ok = match beside {
            Some(p) => std::process::Command::new(p).spawn().is_ok(),
            None => std::process::Command::new(name).spawn().is_ok(),
        };
        if !ok {
            eprintln!("Could not find {name}.");
        }
        return;
    }

    let mut cfg = load_config();

    if args.iter().any(|a| a == "--models") {
        print_models(&cfg);
        return;
    }
    if args.iter().any(|a| a == "--status") {
        print_status(&cfg);
        return;
    }
    if args.iter().any(|a| a == "--chats") {
        print_chats();
        return;
    }
    if args.iter().any(|a| a == "--memory") {
        print_memory();
        return;
    }
    if let Some(pos) = args.iter().position(|a| a == "--remember") {
        let fact = args[pos + 1..].join(" ");
        if fact.trim().is_empty() {
            eprintln!("Usage: doom --remember \"fact\"");
        } else {
            add_memory(&fact);
            println!("Saved to memory: {fact}");
        }
        return;
    }

    let mut force_show = false;
    let mut resume_id: Option<Option<String>> = None;
    let mut start_new = false;
    let mut task_parts = Vec::new();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--show" => force_show = true,
            "--new" => start_new = true,
            "--resume" => {
                if let Some(next) = args.get(i + 1) {
                    if !next.starts_with('-') && load_chat(next).is_some() {
                        resume_id = Some(Some(next.clone()));
                        i += 1;
                    } else {
                        resume_id = Some(None);
                    }
                } else {
                    resume_id = Some(None);
                }
            }
            "--slot" => {
                if let Some(n) = args.get(i + 1).and_then(|s| s.parse::<usize>().ok()) {
                    if (1..=MAX_SLOTS).contains(&n) {
                        cfg.force_slot = Some(n - 1);
                    }
                    i += 1;
                }
            }
            other if !other.starts_with("--") => task_parts.push(other.to_string()),
            _ => {}
        }
        i += 1;
    }
    let task = task_parts.join(" ");

    let mut session = if start_new {
        ChatSession::new()
    } else if let Some(opt_id) = resume_id {
        match opt_id {
            Some(id) => load_chat(&id).unwrap_or_default(),
            None => load_latest_chat().unwrap_or_default(),
        }
    } else if !task.trim().is_empty() {
        ChatSession::new()
    } else {
        load_latest_chat().unwrap_or_default()
    };

    if !session.messages.is_empty() {
        eprintln!("Resumed chat: {} ({} msgs)", session.title, session.messages.len());
    }

    let hw = HardwareInfo::detect();
    let models = list_models();
    let (tx, rx) = channel();
    let servers: [Arc<Mutex<Option<Child>>>; MAX_SLOTS] =
        std::array::from_fn(|_| Arc::new(Mutex::new(None)));

    let enabled: Vec<usize> = cfg.active_slot_indices();
    if enabled.is_empty() {
        eprintln!("No slots enabled. Open `doom gui` -> Settings -> Models.");
        return;
    }
    for &s in &enabled {
        start_slot(s, &cfg, &models, &hw, tx.clone(), servers[s].clone());
    }

    let mut ready = [false; MAX_SLOTS];
    let mut done_count = 0usize;
    while done_count < enabled.len() {
        match rx.recv() {
            Ok(Ev::Ready(l)) => {
                ready[l] = true;
                done_count += 1;
                eprintln!("\r[S{}:{}] ready ({}).      ", l + 1, cfg.slot_name(l), cfg.slots[l].backend.label());
            }
            Ok(Ev::SlotErr(l, e)) => {
                done_count += 1;
                eprintln!("\n[S{}:{}] skipped: {e}", l + 1, cfg.slot_name(l));
            }
            Ok(Ev::Status(s)) => {
                eprint!("\r{s}          ");
                let _ = io::stderr().flush();
            }
            Ok(Ev::Err(e)) => eprintln!("\nWarning: {e}"),
            _ => {}
        }
    }
    if ready.iter().all(|r| !*r) {
        eprintln!("No slots became ready.");
        for s in &servers {
            if let Some(mut c) = s.lock().unwrap_or_else(|e| e.into_inner()).take() {
                let _ = c.kill();
                let _ = c.wait();
            }
        }
        return;
    }
    let mut perms = Perms::new();
    let mut memory = load_memory();

    if !task.trim().is_empty() {
        run_task(&cfg, &rx, &tx, &mut session, &mut perms, &mut memory, ready, task, force_show);
    } else {
        eprintln!("OPEN DOOM ready. Type /help for commands, exit to quit.");
        let stdin = io::stdin();
        loop {
            let mode = if force_show || cfg.visible_default { "show" } else { "bg" };
            let pin = cfg
                .force_slot
                .map(|s| format!("S{}", s + 1))
                .unwrap_or_else(|| "auto".into());
            eprint!("doom[{pin}|{mode}]> ");
            let _ = io::stderr().flush();
            let mut l = String::new();
            if stdin.read_line(&mut l).unwrap_or(0) == 0 {
                break;
            }
            let l = l.trim().to_string();
            if l.is_empty() {
                continue;
            }
            if l == "exit" || l == "quit" {
                break;
            }
            if l == "/help" {
                println!("{HELP}");
                continue;
            }
            if l == "/new" {
                session = ChatSession::new();
                println!("Started new chat.");
                continue;
            }
            if l == "/chats" {
                print_chats();
                continue;
            }
            if let Some(rest) = l.strip_prefix("/resume") {
                let id = rest.trim();
                let next = if id.is_empty() { load_latest_chat() } else { load_chat(id) };
                match next {
                    Some(s) => {
                        println!("Resumed: {} ({} msgs)", s.title, s.messages.len());
                        session = s;
                    }
                    None => println!("Chat not found."),
                }
                continue;
            }
            if l == "/memory" {
                print_memory();
                continue;
            }
            if let Some(fact) = l.strip_prefix("/remember ") {
                memory = add_memory(fact);
                println!("Saved to memory.");
                continue;
            }
            if let Some(id_s) = l.strip_prefix("/forget ") {
                if let Ok(id) = id_s.trim().parse::<u64>() {
                    memory = remove_memory(id);
                    println!("Removed memory #{id}.");
                }
                continue;
            }
            if l == "/models" {
                print_models(&cfg);
                continue;
            }
            if l == "/show" {
                force_show = true;
                println!("Visible mode ON.");
                continue;
            }
            if l == "/bg" {
                force_show = false;
                println!("Background mode ON (default).");
                continue;
            }
            if let Some(arg) = l.strip_prefix("/slot ") {
                let arg = arg.trim();
                if arg.eq_ignore_ascii_case("auto") {
                    cfg.force_slot = None;
                    println!("Slot routing set to AUTO.");
                } else if let Ok(n) = arg.parse::<usize>() {
                    if (1..=MAX_SLOTS).contains(&n) && ready[n - 1] {
                        cfg.force_slot = Some(n - 1);
                        println!("Pinned to S{n}:{}.", cfg.slot_name(n - 1));
                    } else {
                        println!("Slot {n} is not ready.");
                    }
                }
                continue;
            }
            run_task(&cfg, &rx, &tx, &mut session, &mut perms, &mut memory, ready, l, force_show);
        }
    }

    save_chat(&session);
    for s in &servers {
        if let Some(mut c) = s.lock().unwrap_or_else(|e| e.into_inner()).take() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}
