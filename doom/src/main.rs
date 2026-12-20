#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
use eframe::egui::{self, Color32, RichText};
use open_doom::*;
use std::path::PathBuf;
use std::process::Child;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const PIXEL_FONT: &[u8] = include_bytes!("../assets/PressStart2P-Regular.ttf"); // OFL licensed
const APP_ICON_64: &[u8] = include_bytes!("../assets/open-doom-64.rgba");

fn app_icon() -> egui::IconData {
    egui::IconData { rgba: APP_ICON_64.to_vec(), width: 64, height: 64 }
}

// ---------- styling ----------
fn accent(c: &Config) -> Color32 {
    Color32::from_rgb(c.accent[0], c.accent[1], c.accent[2])
}
fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t) as u8;
    Color32::from_rgb(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()))
}
fn persona_col(c: &Config) -> Color32 {
    let a = accent(c);
    match c.persona {
        0 => mix(a, Color32::WHITE, 0.4),
        1 => mix(a, Color32::BLACK, 0.3),
        _ => a,
    }
}
fn pixel_font_on(c: &Config) -> bool {
    c.pixel && c.pixel_font
}
fn font_sz(c: &Config) -> f32 {
    if pixel_font_on(c) {
        (c.font_size * 0.72).max(8.0)
    } else {
        c.font_size
    }
}

fn setup_fonts(ctx: &egui::Context) {
    let mut fd = egui::FontDefinitions::default();
    fd.font_data.insert("pixel".into(), egui::FontData::from_static(PIXEL_FONT));
    fd.families.insert(
        egui::FontFamily::Name("pixel".into()),
        vec!["pixel".into(), "Ubuntu-Light".into()],
    );
    ctx.set_fonts(fd);
}

fn apply_style(ctx: &egui::Context, cfg: &Config) {
    let acc = accent(cfg);
    let px = cfg.pixel;
    let r = egui::Rounding::same(if px { 0.0 } else { 10.0 });
    let mut v = egui::Visuals::dark();
    v.panel_fill = Color32::from_rgb(7, 13, 9);
    v.extreme_bg_color = Color32::from_rgb(11, 20, 13);
    v.window_rounding = egui::Rounding::same(if px { 0.0 } else { 14.0 });
    v.widgets.noninteractive.rounding = r;
    for w in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active] {
        w.rounding = r;
        if px {
            w.bg_stroke = egui::Stroke::new(2.0_f32, mix(acc, Color32::BLACK, 0.5));
        }
    }
    v.widgets.inactive.bg_fill = Color32::from_rgb(18, 34, 22);
    v.widgets.inactive.weak_bg_fill = Color32::from_rgb(18, 34, 22);
    v.widgets.hovered.bg_fill = Color32::from_rgb(28, 54, 34);
    v.widgets.hovered.weak_bg_fill = Color32::from_rgb(28, 54, 34);
    v.selection.bg_fill = mix(acc, Color32::BLACK, 0.55);
    let mut s = egui::Style::default();
    s.visuals = v;
    s.spacing.item_spacing = egui::vec2(8.0, 6.0);
    s.spacing.button_padding = egui::vec2(12.0, 6.0);
    let size = font_sz(cfg);
    let fam = if pixel_font_on(cfg) {
        egui::FontFamily::Name("pixel".into())
    } else {
        egui::FontFamily::Proportional
    };
    let mono = if pixel_font_on(cfg) {
        egui::FontFamily::Name("pixel".into())
    } else {
        egui::FontFamily::Monospace
    };
    use egui::TextStyle::*;
    s.text_styles.insert(Heading, egui::FontId::new(size * 1.25, fam.clone()));
    s.text_styles.insert(Body, egui::FontId::new(size * 0.9, fam.clone()));
    s.text_styles.insert(Button, egui::FontId::new(size * 0.85, fam.clone()));
    s.text_styles.insert(Small, egui::FontId::new(size * 0.72, fam));
    s.text_styles.insert(Monospace, egui::FontId::new(size * 0.82, mono));
    ctx.set_style(s);
}

#[derive(PartialEq, Clone, Copy)]
enum Mood {
    Idle,
    Think,
    Talk,
}

#[derive(PartialEq, Clone, Copy)]
enum SettingsTab {
    Models,
    Providers,
    Look,
    Agent,
    Memory,
}

const BODY: [&str; 12] = [
    "....GGGGGG....",
    "..GGGGGGGGGG..",
    ".GGGGGGGGGGGG.",
    ".GGGGGGGGGGGG.",
    "GGGGGGGGGGGGGG",
    "GGGGGGGGGGGGGG",
    "GGGGGGGGGGGGGG",
    ".GGGGGGGGGGGG.",
    ".GGGGGGGGGGGG.",
    "..GGGGGGGGGG..",
    "...GGGGGGGG...",
    "....GGGGGG....",
];

fn mascot(ui: &mut egui::Ui, col: Color32, px: f32, mood: Mood, t: f32) {
    let (resp, p) = ui.allocate_painter(egui::vec2(18.0 * px, 14.0 * px), egui::Sense::hover());
    let o = resp.rect.min;
    let dy = if mood != Mood::Idle && (t * 5.0).sin() > 0.0 { 0.0 } else { px };
    let cell = |x: i32, y: i32, c: Color32| {
        p.rect_filled(
            egui::Rect::from_min_size(
                egui::pos2(o.x + x as f32 * px, o.y + y as f32 * px + dy),
                egui::vec2(px, px),
            ),
            0.0,
            c,
        );
    };
    let g = |x: i32, y: i32| -> bool {
        y >= 0 && y < 12 && x >= 0 && x < 14 && BODY[y as usize].as_bytes()[x as usize] == b'G'
    };
    let steel = Color32::from_rgb(44, 58, 48);
    let steel_hi = Color32::from_rgb(76, 98, 82);
    let steel_dk = Color32::from_rgb(20, 28, 22);
    let hot = mix(col, Color32::WHITE, 0.72);
    let dark = Color32::from_rgb(7, 11, 8);
    for y in 0..12 {
        for x in 0..14 {
            if g(x, y) {
                let edge = !(g(x - 1, y) && g(x + 1, y) && g(x, y - 1) && g(x, y + 1));
                let fill = if edge {
                    steel_dk
                } else if y <= 2 && x <= 7 {
                    steel_hi
                } else {
                    steel
                };
                cell(x, y, fill);
            }
        }
    }
    // Helmet crest stripe + glowing ear pips
    cell(6, 1, col);
    cell(7, 1, col);
    cell(6, 2, col);
    cell(7, 2, col);
    cell(0, 5, col);
    cell(13, 5, col);
    // Dark recessed visor slot
    for x in 2..12 {
        cell(x, 4, dark);
        cell(x, 5, dark);
    }
    // Fierce glowing slanted optic visor
    let blink = mood == Mood::Idle && (t % 4.0) < 0.14;
    if blink {
        for x in [2, 3, 4, 9, 10, 11] {
            cell(x, 5, col);
        }
    } else {
        for x in [2, 3, 4, 5] {
            cell(x, 4, col);
        }
        for x in [3, 4, 5] {
            cell(x, 5, if mood == Mood::Think { hot } else { col });
        }
        for x in [8, 9, 10, 11] {
            cell(x, 4, col);
        }
        for x in [8, 9, 10] {
            cell(x, 5, if mood == Mood::Think { hot } else { col });
        }
        cell(4, 4, hot);
        cell(9, 4, hot);
        cell(6, 5, mix(col, Color32::BLACK, 0.35));
        cell(7, 5, mix(col, Color32::BLACK, 0.35));
    }
    // Respirator vent grille
    for x in 4..10 {
        cell(x, 8, dark);
        cell(x, 9, dark);
    }
    let vent_col = if mood == Mood::Talk && (t * 10.0) % 2.0 < 1.0 { hot } else { col };
    for x in [5, 7, 8] {
        cell(x, 8, vent_col);
    }
    cell(6, 9, steel_hi);
    cell(7, 9, steel_hi);
    if mood == Mood::Think {
        let n = ((t * 2.0) as i32) % 4;
        for i in 0..3 {
            if n > i {
                cell(15 + i, 1, col);
            }
        }
    }
}

struct App {
    cfg: Config,
    hw: HardwareInfo,
    models: Vec<ModelEntry>,
    ollama_models: Vec<String>,
    applied: String,
    restart_needed: bool,
    settings_open: bool,
    settings_tab: SettingsTab,
    sidebar_open: bool,

    // Persistent chats + shared memory
    session: ChatSession,
    chat_list: Vec<ChatSummary>,
    memory: Vec<MemoryNote>,
    memory_draft: String,

    // Streaming slot bookkeeping
    msg_slot: [Option<usize>; MAX_SLOTS],
    slot_ready: [bool; MAX_SLOTS],
    slot_err: [Option<String>; MAX_SLOTS],
    servers: [Arc<Mutex<Option<Child>>>; MAX_SLOTS],

    // Turn state
    input: String,
    status: String,
    progress: f32,
    listening: bool,
    visible: bool,
    steps: usize,
    stop: bool,
    running: bool,
    busy: bool,
    routing: bool,
    side_active: bool,
    side_slot: usize,
    task_slot: usize,
    awaiting: Option<Act>,
    perms: Perms,
    t0: std::time::Instant,
    tx: Sender<Ev>,
    rx: Receiver<Ev>,
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        setup_fonts(&cc.egui_ctx);
        let cfg = load_config();
        apply_style(&cc.egui_ctx, &cfg);
        let hw = HardwareInfo::detect();
        let (tx, rx) = channel();
        let _ = engine_dir();
        let servers = std::array::from_fn(|_| Arc::new(Mutex::new(None)));
        let chat_list = list_chats();
        let session = load_latest_chat().unwrap_or_default();
        let memory = load_memory();
        let models = list_models();
        let visible = cfg.visible_default;

        let mut a = App {
            applied: cfg.restart_key(),
            cfg,
            hw,
            models,
            ollama_models: vec![],
            restart_needed: false,
            settings_open: false,
            settings_tab: SettingsTab::Models,
            sidebar_open: true,
            session,
            chat_list,
            memory,
            memory_draft: String::new(),
            msg_slot: [None; MAX_SLOTS],
            slot_ready: [false; MAX_SLOTS],
            slot_err: std::array::from_fn(|_| None),
            servers,
            input: String::new(),
            status: "Starting enabled slots...".into(),
            progress: 0.0,
            listening: false,
            visible,
            steps: 0,
            stop: false,
            running: false,
            busy: false,
            routing: false,
            side_active: false,
            side_slot: 0,
            task_slot: 0,
            awaiting: None,
            perms: Perms::new(),
            t0: std::time::Instant::now(),
            tx,
            rx,
        };
        a.boot_enabled_slots();
        a
    }

    fn workdir(&self) -> PathBuf {
        workdir(&self.cfg)
    }

    fn any_ready(&self) -> bool {
        (0..MAX_SLOTS).any(|i| self.cfg.slots[i].enabled && self.slot_ready[i])
    }

    fn first_ready(&self) -> Option<usize> {
        (0..MAX_SLOTS).find(|&i| self.cfg.slots[i].enabled && self.slot_ready[i])
    }

    fn boot_slot(&mut self, slot: usize) {
        if !self.cfg.slots[slot].enabled {
            self.stop_slot(slot);
            return;
        }
        self.slot_ready[slot] = false;
        self.slot_err[slot] = None;
        self.progress = 0.0;
        start_slot(
            slot,
            &self.cfg,
            &self.models,
            &self.hw,
            self.tx.clone(),
            self.servers[slot].clone(),
        );
    }

    fn stop_slot(&mut self, slot: usize) {
        if let Some(mut c) = self.servers[slot].lock().unwrap_or_else(|e| e.into_inner()).take() {
            let _ = c.kill();
            let _ = c.wait();
        }
        self.slot_ready[slot] = false;
        self.slot_err[slot] = None;
    }

    fn boot_enabled_slots(&mut self) {
        for i in 0..MAX_SLOTS {
            if self.cfg.slots[i].enabled {
                self.boot_slot(i);
            } else {
                self.stop_slot(i);
            }
        }
    }

    fn apply_engines(&mut self) {
        self.applied = self.cfg.restart_key();
        self.restart_needed = false;
        self.save_and_style_no_ctx();
        self.boot_enabled_slots();
    }

    fn save_and_style_no_ctx(&self) {
        save_config(&self.cfg);
    }

    fn save_and_style(&self, ctx: &egui::Context) {
        save_config(&self.cfg);
        apply_style(ctx, &self.cfg);
    }

    fn persist_chat(&mut self) {
        save_chat(&self.session);
        self.chat_list = list_chats();
    }

    fn new_chat(&mut self) {
        self.persist_chat();
        self.session = ChatSession::new();
        self.msg_slot = [None; MAX_SLOTS];
        self.awaiting = None;
        self.stop = true;
        self.busy = false;
        self.running = false;
        self.routing = false;
        self.side_active = false;
        self.status = "New chat ready.".into();
    }

    fn open_chat(&mut self, id: &str) {
        if id == self.session.id {
            return;
        }
        self.persist_chat();
        if let Some(s) = load_chat(id) {
            self.session = s;
            self.msg_slot = [None; MAX_SLOTS];
            self.awaiting = None;
            self.status = format!("Resumed: {}", self.session.title);
        }
    }

    fn mood(&self) -> Mood {
        let talking = self.side_active
            || (self.busy
                && self.msg_slot[self.task_slot]
                    .and_then(|i| self.session.messages.get(i))
                    .map(|m| !m.text.is_empty())
                    .unwrap_or(false));
        if talking {
            Mood::Talk
        } else if self.busy || self.running || self.routing || !self.any_ready() {
            Mood::Think
        } else {
            Mood::Idle
        }
    }

    fn push_msg(&mut self, is_user: bool, text: String, slot: usize, hidden: bool) -> usize {
        self.session.messages.push(ChatMessage {
            is_user,
            text,
            slot,
            hidden,
            ts: now_secs(),
        });
        self.session.messages.len() - 1
    }

    fn start_turn(&mut self) {
        let slot = self.task_slot;
        self.busy = true;
        let sys = system_prompt(&self.cfg, slot, false, self.visible, &self.memory);
        let unlimited = self.cfg.hyper || self.cfg.slots[slot].backend == Backend::Api;
        chat_slot(self.session.to_history(), sys, unlimited, &self.cfg, slot, self.tx.clone());
        let i = self.push_msg(false, String::new(), slot, false);
        self.msg_slot[slot] = Some(i);
    }

    fn start_side(&mut self, text: String, side_slot: usize) {
        self.push_msg(true, text, side_slot, false);
        self.persist_chat();
        self.side_active = true;
        self.side_slot = side_slot;
        let sys = system_prompt(&self.cfg, side_slot, true, false, &self.memory);
        chat_slot(self.session.to_history(), sys, false, &self.cfg, side_slot, self.tx.clone());
        let i = self.push_msg(false, String::new(), side_slot, false);
        self.msg_slot[side_slot] = Some(i);
    }

    fn send(&mut self, text: String) {
        if text.trim().is_empty() || !self.any_ready() || self.routing || self.side_active {
            return;
        }
        if self.busy || self.running || self.awaiting.is_some() {
            // Multitasking: if another ready slot is free, chat on it while the task runs!
            if let Some(other) = (0..MAX_SLOTS)
                .find(|&i| i != self.task_slot && self.cfg.slots[i].enabled && self.slot_ready[i])
            {
                self.start_side(text, other);
            }
            return;
        }
        self.stop = false;
        self.steps = 0;
        let lower = text.to_lowercase();
        self.visible = self.cfg.visible_default || lower.contains("show me");
        self.push_msg(true, text.clone(), 0, false);
        self.persist_chat();
        self.routing = true;
        self.status = "Routing to best slot...".into();
        route_slot(text, &self.cfg, self.slot_ready, self.tx.clone());
    }

    fn handle(&mut self, a: Act) {
        if matches!(a, Act::Open(_)) && !self.visible {
            let v = self.visible;
            self.feed(
                "Background mode is active. Use shell commands or files, or ask the user to say 'show me'.".into(),
                v,
            );
            return;
        }
        let ok = perm_key(&a, &self.workdir()).map(|k| self.perms.allowed(&k)).unwrap_or(false);
        if ok {
            self.run(a);
        } else {
            self.awaiting = Some(a);
        }
    }

    fn run(&mut self, a: Act) {
        self.running = true;
        self.status = format!("{} working: {}", self.cfg.slot_name(self.task_slot), a.short());
        exec_with_repo(a, self.workdir(), find_source_repo(&self.cfg), self.tx.clone());
    }

    fn feed(&mut self, out: String, show: bool) {
        self.push_msg(true, format!("[result]\n{out}"), self.task_slot, !show);
        self.persist_chat();
        self.next_step();
    }

    fn next_step(&mut self) {
        if self.stop {
            self.status = "Stopped.".into();
            return;
        }
        if !self.cfg.hyper && self.steps >= self.cfg.max_steps {
            self.status = format!(
                "Step limit ({}) reached. Adjust in Settings or turn on Hyper.",
                self.cfg.max_steps
            );
            return;
        }
        self.steps += 1;
        self.start_turn();
    }

    fn orb(&self, ui: &mut egui::Ui, col: Color32) {
        let (resp, p) = ui.allocate_painter(egui::vec2(44.0, 44.0), egui::Sense::hover());
        let c = resp.rect.center();
        let t = self.t0.elapsed().as_secs_f32();
        let sp = if self.mood() != Mood::Idle { 5.0 } else { 1.6 };
        let pulse = 1.0 + (t * sp).sin() * 0.08;
        p.circle_filled(c, 19.0 * pulse, Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), 30));
        p.circle_stroke(c, 16.0, egui::Stroke::new(2.0_f32, col));
        for i in 0..8 {
            let a = i as f32 / 8.0 * std::f32::consts::TAU + t * sp * 0.4;
            let d = egui::vec2(a.cos(), a.sin());
            p.line_segment([c + d * 9.0, c + d * 13.0], egui::Stroke::new(2.0_f32, col));
        }
        p.circle_filled(c, 5.0 * pulse, col);
    }

    fn avatar(&self, ui: &mut egui::Ui, col: Color32, scale: f32) {
        if self.cfg.pixel {
            mascot(ui, col, self.cfg.mascot_px as f32 * scale, self.mood(), self.t0.elapsed().as_secs_f32());
        } else {
            self.orb(ui, col);
        }
    }

    fn sidebar_ui(&mut self, ctx: &egui::Context, col: Color32) {
        let panel = Color32::from_rgb(8, 15, 10);
        let mut to_open: Option<String> = None;
        let mut to_del: Option<String> = None;
        let mut make_new = false;
        let mut mem_del: Option<u64> = None;
        let mut mem_add = false;

        egui::SidePanel::left("sidebar")
            .default_width(235.0)
            .min_width(190.0)
            .frame(egui::Frame::none().fill(panel).inner_margin(egui::Margin::symmetric(10.0, 10.0)))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("CHATS").strong().color(col));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("+ New").clicked() {
                            make_new = true;
                        }
                    });
                });
                ui.separator();
                egui::ScrollArea::vertical()
                    .id_source("chat_list_scroll")
                    .max_height(ui.available_height() * 0.56)
                    .show(ui, |ui| {
                        if self.chat_list.is_empty() {
                            ui.label(RichText::new("No saved chats yet.").small().color(Color32::GRAY));
                        }
                        for c in &self.chat_list {
                            let active = c.id == self.session.id;
                            ui.horizontal(|ui| {
                                let label = if c.title.chars().count() > 22 {
                                    format!("{}…", c.title.chars().take(21).collect::<String>())
                                } else {
                                    c.title.clone()
                                };
                                if ui.selectable_label(active, label).clicked() {
                                    to_open = Some(c.id.clone());
                                }
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    if ui.small_button("x").on_hover_text("Delete chat").clicked() {
                                        to_del = Some(c.id.clone());
                                    }
                                });
                            });
                            ui.label(
                                RichText::new(format!("{} msgs · {}", c.msg_count, format_age(c.updated_at)))
                                    .small()
                                    .color(Color32::from_rgb(120, 145, 128)),
                            );
                        }
                    });

                ui.add_space(6.0);
                ui.separator();
                ui.label(RichText::new("MEMORY (GUI + CLI)").small().strong().color(col));
                ui.horizontal(|ui| {
                    let r = ui.add(
                        egui::TextEdit::singleline(&mut self.memory_draft)
                            .desired_width(ui.available_width() - 48.0)
                            .hint_text("Remember fact..."),
                    );
                    let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if ui.small_button("Add").clicked() || enter {
                        mem_add = true;
                    }
                });
                egui::ScrollArea::vertical()
                    .id_source("mem_sidebar_scroll")
                    .max_height(130.0)
                    .show(ui, |ui| {
                        for n in &self.memory {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(format!("• {}", n.text)).small());
                                if ui.small_button("x").clicked() {
                                    mem_del = Some(n.id);
                                }
                            });
                        }
                    });

                ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
                    ui.label(
                        RichText::new(format!(
                            "PC: {}c | {:.0}GB | rec {} GGUF",
                            self.hw.cpu_cores,
                            self.hw.total_ram_mb as f64 / 1024.0,
                            self.hw.max_recommended_slots
                        ))
                        .small()
                        .color(Color32::from_rgb(130, 160, 138)),
                    );
                    ui.separator();
                });
            });

        if make_new {
            self.new_chat();
        }
        if let Some(id) = to_open {
            self.open_chat(&id);
        }
        if let Some(id) = to_del {
            delete_chat(&id);
            self.chat_list = list_chats();
            if id == self.session.id {
                self.session = ChatSession::new();
                self.msg_slot = [None; MAX_SLOTS];
            }
        }
        if mem_add && !self.memory_draft.trim().is_empty() {
            let txt = std::mem::take(&mut self.memory_draft);
            self.memory = add_memory(&txt);
        }
        if let Some(id) = mem_del {
            self.memory = remove_memory(id);
        }
    }

    fn settings_ui(&mut self, ctx: &egui::Context) {
        if !self.settings_open {
            return;
        }
        let mut open = self.settings_open;
        let mut c = self.cfg.clone();
        let labels: Vec<String> = self.models.iter().map(|m| m.label.clone()).collect();
        let files: Vec<String> = self.models.iter().map(|m| m.file.clone()).collect();
        let ollama = self.ollama_models.clone();
        let hw_summary = self.hw.summary();
        let rec = self.hw.max_recommended_slots;
        let need = self.restart_needed;
        let col = persona_col(&self.cfg);
        let (mut apply, mut reset, mut perm_reset, mut rescan, mut probe_ollama) =
            (false, false, false, false, false);
        let mut mem_add = false;
        let mut mem_del: Option<u64> = None;
        let mut mem_clear = false;

        egui::Window::new("OPEN DOOM Settings")
            .open(&mut open)
            .default_width(600.0)
            .default_height(600.0)
            .show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    for (tab, name) in [
                        (SettingsTab::Models, "Models (1-6)"),
                        (SettingsTab::Providers, "Ollama & API"),
                        (SettingsTab::Look, "Look"),
                        (SettingsTab::Agent, "Agent & Limits"),
                        (SettingsTab::Memory, "Memory"),
                    ] {
                        if ui.selectable_label(self.settings_tab == tab, name).clicked() {
                            self.settings_tab = tab;
                        }
                    }
                });
                ui.separator();

                egui::ScrollArea::vertical().id_source("settings_scroll").show(ui, |ui| {
                    match self.settings_tab {
                        SettingsTab::Models => {
                            ui.label(RichText::new(format!("Detected PC: {hw_summary}")).small().color(col));
                            let local_on = c.local_enabled_count();
                            if local_on > rec {
                                ui.label(
                                    RichText::new(format!(
                                        "Heads up: {local_on} local GGUF slots enabled, PC recommends up to {rec}. Use Ollama or API Key for extra slots."
                                    ))
                                    .small()
                                    .color(Color32::from_rgb(255, 196, 80)),
                                );
                            }
                            ui.horizontal_wrapped(|ui| {
                                if ui.button("Open engine/models folder").clicked() {
                                    open_path(&engine_dir().join("models").to_string_lossy());
                                }
                                if ui.button("Rescan GGUF models").clicked() {
                                    rescan = true;
                                }
                                if ui.button("Detect Ollama models").clicked() {
                                    probe_ollama = true;
                                }
                            });
                            ui.label(
                                RichText::new(format!(
                                    "Drop any .gguf files into {} (or any subfolder inside engine/). Detected: {} model(s).",
                                    engine_dir().join("models").display(),
                                    self.models.len()
                                ))
                                .small()
                                .color(Color32::GRAY),
                            );
                            ui.separator();

                            for i in 0..MAX_SLOTS {
                                let sl = &mut c.slots[i];
                                egui::Frame::none()
                                    .fill(Color32::from_rgb(13, 24, 16))
                                    .rounding(if c.pixel { 0.0 } else { 8.0 })
                                    .inner_margin(egui::Margin::symmetric(10.0, 8.0))
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            ui.checkbox(&mut sl.enabled, RichText::new(format!("Slot {}", i + 1)).strong());
                                            ui.add(egui::TextEdit::singleline(&mut sl.name).desired_width(90.0));
                                            egui::ComboBox::from_id_source(format!("backend_{i}"))
                                                .selected_text(sl.backend.label())
                                                .show_ui(ui, |ui| {
                                                    for b in Backend::all() {
                                                        ui.selectable_value(&mut sl.backend, b, b.label());
                                                    }
                                                });
                                            if self.slot_ready[i] {
                                                ui.label(RichText::new("READY").small().color(col));
                                            } else if let Some(err) = &self.slot_err[i] {
                                                ui.label(RichText::new("ERR").small().color(Color32::from_rgb(255, 110, 110)))
                                                    .on_hover_text(err);
                                            }
                                        });
                                        ui.horizontal(|ui| {
                                            ui.label("Role:");
                                            ui.add(egui::TextEdit::singleline(&mut sl.role).desired_width(ui.available_width() - 4.0));
                                        });
                                        match sl.backend {
                                            Backend::Local => {
                                                let mut idx = files.iter().position(|f| *f == sl.model).unwrap_or(0);
                                                egui::ComboBox::from_id_source(format!("model_{i}"))
                                                    .selected_text(labels.get(idx).cloned().unwrap_or_default())
                                                    .width(340.0)
                                                    .show_ui(ui, |ui| {
                                                        for (mi, ml) in labels.iter().enumerate() {
                                                            ui.selectable_value(&mut idx, mi, ml.clone());
                                                        }
                                                    });
                                                if let Some(f) = files.get(idx) {
                                                    sl.model = f.clone();
                                                }
                                                ui.horizontal(|ui| {
                                                    ui.label("Port");
                                                    ui.add(egui::DragValue::new(&mut sl.port).clamp_range(1024..=65535));
                                                    ui.label("Threads (0=auto)");
                                                    ui.add(egui::DragValue::new(&mut sl.threads).clamp_range(0..=128));
                                                });
                                            }
                                            Backend::Ollama => {
                                                ui.horizontal(|ui| {
                                                    ui.label("Ollama model:");
                                                    ui.add(egui::TextEdit::singleline(&mut sl.model).desired_width(180.0).hint_text("e.g. llama3.2:3b"));
                                                    if !ollama.is_empty() {
                                                        egui::ComboBox::from_id_source(format!("oll_{i}"))
                                                            .selected_text("Pick")
                                                            .show_ui(ui, |ui| {
                                                                for om in &ollama {
                                                                    ui.selectable_value(&mut sl.model, om.clone(), om.clone());
                                                                }
                                                            });
                                                    }
                                                });
                                            }
                                            Backend::Api => {
                                                ui.horizontal(|ui| {
                                                    ui.label("Model:");
                                                    ui.add(egui::TextEdit::singleline(&mut sl.model).desired_width(220.0).hint_text("blank = default API model"));
                                                });
                                                ui.horizontal(|ui| {
                                                    ui.label("Base URL override:");
                                                    ui.add(egui::TextEdit::singleline(&mut sl.api_base_url).desired_width(260.0).hint_text("blank = default provider"));
                                                });
                                            }
                                        }
                                    });
                                ui.add_space(4.0);
                            }

                            ui.checkbox(&mut c.auto_route, "Auto-route prompts across enabled slots");
                            if need && ui.button(RichText::new("Apply & restart engines").strong().color(col)).clicked() {
                                apply = true;
                            }
                            if ui.button("Restart / reconnect all enabled slots").clicked() {
                                apply = true;
                            }
                        }
                        SettingsTab::Providers => {
                            ui.heading("Ollama (local)");
                            ui.horizontal(|ui| {
                                ui.label("Ollama URL");
                                ui.text_edit_singleline(&mut c.ollama_url);
                                if ui.button("Detect").clicked() {
                                    probe_ollama = true;
                                }
                            });
                            if ollama.is_empty() {
                                ui.label(RichText::new("No Ollama models detected yet. Start Ollama and click Detect.").small().color(Color32::GRAY));
                            } else {
                                ui.label(RichText::new(format!("Ollama models: {}", ollama.join(", "))).small().color(col));
                            }
                            ui.separator();
                            ui.heading("API Key Provider (OpenAI-compatible)");
                            ui.horizontal_wrapped(|ui| {
                                ui.label("Presets:");
                                for (name, base, model) in API_PRESETS {
                                    if ui.button(*name).clicked() {
                                        c.api_base_url = (*base).to_string();
                                        c.api_model = (*model).to_string();
                                    }
                                }
                            });
                            ui.horizontal(|ui| {
                                ui.label("Base URL");
                                ui.text_edit_singleline(&mut c.api_base_url);
                            });
                            ui.horizontal(|ui| {
                                ui.label("Default model");
                                ui.text_edit_singleline(&mut c.api_model);
                            });
                            ui.horizontal(|ui| {
                                ui.label("API Key");
                                ui.add(egui::TextEdit::singleline(&mut c.api_key).password(true).hint_text("or use env var"));
                            });
                            ui.label(
                                RichText::new("Tip: you can leave API Key blank and set OPENDOOM_API_KEY, OPENAI_API_KEY, OPENROUTER_API_KEY, NVIDIA_API_KEY, or GROQ_API_KEY.")
                                    .small()
                                    .color(Color32::GRAY),
                            );
                            if ui.button("Apply provider settings").clicked() {
                                apply = true;
                            }
                        }
                        SettingsTab::Look => {
                            ui.checkbox(&mut c.pixel, "Pixel mode (square UI + pixel mascot)");
                            ui.checkbox(&mut c.pixel_font, "Pixel font in Pixel mode");
                            ui.add(egui::Slider::new(&mut c.mascot_px, 2..=10).text("Mascot size"));
                            ui.horizontal(|ui| {
                                ui.label("Accent color");
                                ui.color_edit_button_srgb(&mut c.accent);
                            });
                            ui.add(egui::Slider::new(&mut c.font_size, 10.0..=24.0).text("Text size"));
                            ui.add(egui::Slider::new(&mut c.bubble_width, 0.4..=0.95).text("Bubble width"));
                            ui.separator();
                            egui::ComboBox::from_label("Persona")
                                .selected_text(PERSONA_NAMES[c.persona.min(2)])
                                .show_ui(ui, |ui| {
                                    for (i, n) in PERSONA_NAMES.iter().enumerate() {
                                        ui.selectable_value(&mut c.persona, i, *n);
                                    }
                                });
                        }
                        SettingsTab::Agent => {
                            ui.checkbox(&mut c.agent, "Agent mode (run commands, write files, remember facts)");
                            ui.checkbox(&mut c.visible_default, "Show actions on screen by default (otherwise background unless you say 'show me')");
                            ui.checkbox(&mut c.hyper, "Hyper (big context, no token cap, no step limit)");
                            ui.checkbox(&mut c.voice, "Speak replies (Linux uses espeak-ng / spd-say)");
                            ui.separator();
                            ui.add(egui::Slider::new(&mut c.max_steps, 1..=200).text("Max steps per task"));
                            ui.horizontal(|ui| {
                                ui.label("Max tokens per reply");
                                ui.add(egui::DragValue::new(&mut c.max_tokens).clamp_range(64..=16384));
                            });
                            ui.horizontal(|ui| {
                                ui.label("Context");
                                ui.add(egui::DragValue::new(&mut c.ctx).speed(256.0).clamp_range(1024..=131072));
                            });
                            ui.horizontal(|ui| {
                                ui.label("Hyper context");
                                ui.add(egui::DragValue::new(&mut c.ctx_hyper).speed(256.0).clamp_range(1024..=131072));
                            });
                            ui.horizontal(|ui| {
                                ui.label("Extra engine args");
                                ui.text_edit_singleline(&mut c.extra_args);
                            });
                            ui.horizontal(|ui| {
                                ui.label("Work folder");
                                ui.add(egui::TextEdit::singleline(&mut c.workdir).hint_text("empty = ~/DOOM"));
                            });
                            ui.horizontal(|ui| {
                                ui.label("Source repo (self-coding)");
                                ui.add(egui::TextEdit::singleline(&mut c.repo_dir).hint_text("empty = auto-detect OpenDoom-v.1"));
                            });
                            match find_source_repo(&c) {
                                Some(r) => {
                                    ui.label(RichText::new(format!("Self-coding repo ready: {}", r.display())).small().color(col));
                                }
                                None => {
                                    ui.label(RichText::new("Self-coding repo not detected yet (optional).").small().color(Color32::GRAY));
                                }
                            }
                            ui.separator();
                            ui.horizontal(|ui| {
                                if ui.button("Reset permissions").clicked() {
                                    perm_reset = true;
                                }
                                if ui.button("Reset all settings").clicked() {
                                    reset = true;
                                }
                            });
                        }
                        SettingsTab::Memory => {
                            ui.label(RichText::new("Shared persistent memory injected into every chat and CLI run.").small().color(Color32::GRAY));
                            ui.horizontal(|ui| {
                                ui.add(egui::TextEdit::singleline(&mut self.memory_draft).desired_width(360.0).hint_text("Add a fact DOOM should remember..."));
                                if ui.button("Save").clicked() {
                                    mem_add = true;
                                }
                                if ui.button("Clear all").clicked() {
                                    mem_clear = true;
                                }
                            });
                            ui.separator();
                            for n in &self.memory {
                                ui.horizontal(|ui| {
                                    ui.label(format!("#{}  {}", n.id, n.text));
                                    if ui.small_button("Delete").clicked() {
                                        mem_del = Some(n.id);
                                    }
                                });
                            }
                            if self.memory.is_empty() {
                                ui.label(RichText::new("No memory notes yet.").small().color(Color32::GRAY));
                            }
                        }
                    }
                });
            });

        self.settings_open = open;
        if reset {
            c = Config::default();
        }
        if c.slots.iter().all(|s| !s.enabled) {
            c.slots[0].enabled = true;
        }
        if c != self.cfg {
            self.cfg = c;
            self.save_and_style(ctx);
            self.restart_needed = self.cfg.restart_key() != self.applied;
        }
        if rescan {
            self.models = list_models();
            self.status = format!("Found {} GGUF/catalog model(s).", self.models.len());
        }
        if probe_ollama {
            probe_ollama_async(self.cfg.ollama_url.clone(), self.tx.clone());
        }
        if perm_reset {
            self.perms.session.clear();
            self.perms.always.clear();
            let _ = std::fs::remove_file(perm_file());
        }
        if mem_add && !self.memory_draft.trim().is_empty() {
            let txt = std::mem::take(&mut self.memory_draft);
            self.memory = add_memory(&txt);
        }
        if let Some(id) = mem_del {
            self.memory = remove_memory(id);
        }
        if mem_clear {
            clear_memory();
            self.memory = vec![];
        }
        if apply {
            self.apply_engines();
        }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _f: &mut eframe::Frame) {
        let mut persona_key = None;
        ctx.input(|i| {
            if i.modifiers.command {
                if i.key_pressed(egui::Key::Num1) {
                    persona_key = Some(0);
                }
                if i.key_pressed(egui::Key::Num2) {
                    persona_key = Some(1);
                }
                if i.key_pressed(egui::Key::Num3) {
                    persona_key = Some(2);
                }
            }
        });
        if let Some(p) = persona_key {
            self.cfg.persona = p;
            self.save_and_style(ctx);
        }

        while let Ok(ev) = self.rx.try_recv() {
            match ev {
                Ev::Status(s) => self.status = s,
                Ev::Progress(p) => self.progress = p,
                Ev::Ready(l) => {
                    self.slot_ready[l] = true;
                    self.slot_err[l] = None;
                    self.progress = 1.0;
                    self.status = format!("{} ({}) ready.", self.cfg.slot_name(l), self.cfg.slots[l].backend.label());
                }
                Ev::SlotErr(l, e) => {
                    self.slot_ready[l] = false;
                    self.slot_err[l] = Some(e.clone());
                    self.status = e;
                }
                Ev::OllamaModels(list) => self.ollama_models = list,
                Ev::Remembered(_) => self.memory = load_memory(),
                Ev::Routed(l) => {
                    self.routing = false;
                    self.task_slot = l;
                    self.status = format!("{} took the task.", self.cfg.slot_name(l));
                    self.start_turn();
                }
                Ev::Token(l, t) => {
                    if !self.stop {
                        if let Some(i) = self.msg_slot[l] {
                            if let Some(m) = self.session.messages.get_mut(i) {
                                m.text.push_str(&t);
                            }
                        }
                    }
                }
                Ev::Done(l) => {
                    let last = self.msg_slot[l]
                        .and_then(|i| self.session.messages.get(i))
                        .map(|m| m.text.clone())
                        .unwrap_or_default();
                    self.persist_chat();
                    if self.side_active && l == self.side_slot {
                        self.side_active = false;
                        if self.cfg.voice {
                            let _ = speak(strip_blocks(&last));
                        }
                    } else {
                        self.busy = false;
                        let act = if self.cfg.agent && !self.stop {
                            parse_act(&last)
                        } else {
                            None
                        };
                        match act {
                            Some(a) => self.handle(a),
                            None => {
                                if self.stop {
                                    self.status = "Stopped.".into();
                                } else {
                                    self.status = "Ready.".into();
                                    if self.cfg.voice {
                                        let _ = speak(strip_blocks(&last));
                                    }
                                }
                            }
                        }
                    }
                }
                Ev::ActionResult(o) => {
                    self.running = false;
                    if self.stop {
                        self.busy = false;
                        self.status = "Stopped.".into();
                    } else {
                        self.status = "Ready.".into();
                        let v = self.visible;
                        self.feed(o, v);
                    }
                }
                Ev::Heard(t) => {
                    self.listening = false;
                    self.send(t);
                }
                Ev::Err(e) => {
                    self.busy = false;
                    self.running = false;
                    self.routing = false;
                    self.side_active = false;
                    self.listening = false;
                    self.status = e;
                    self.persist_chat();
                }
            }
        }

        let col = persona_col(&self.cfg);
        let px = self.cfg.pixel;
        let panel = Color32::from_rgb(9, 17, 11);

        if self.sidebar_open {
            self.sidebar_ui(ctx, col);
        }

        egui::TopBottomPanel::top("top")
            .frame(egui::Frame::none().fill(panel).inner_margin(egui::Margin::symmetric(14.0, 8.0)))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    self.avatar(ui, col, 0.9);
                    ui.vertical(|ui| {
                        ui.label(RichText::new("OPEN DOOM").strong().size(if px { 15.0 } else { 19.0 }).color(col));
                        ui.label(RichText::new(&self.status).small().color(Color32::GRAY));
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Settings").clicked() {
                            self.settings_open = !self.settings_open;
                        }
                        if ui.selectable_label(self.sidebar_open, "Chats").clicked() {
                            self.sidebar_open = !self.sidebar_open;
                        }
                        if self.busy || self.running || self.awaiting.is_some() || self.routing {
                            if ui.button(RichText::new("Stop").strong().color(col)).clicked() {
                                self.stop = true;
                                self.routing = false;
                                self.side_active = false;
                                if self.awaiting.take().is_some() {
                                    let v = self.visible;
                                    self.push_msg(true, "[result]
Stopped by user.".into(), self.task_slot, !v);
                                    self.persist_chat();
                                    self.busy = false;
                                    self.running = false;
                                    self.status = "Stopped.".into();
                                } else if !self.busy && !self.running {
                                    self.status = "Stopped.".into();
                                } else {
                                    self.status = "Stopping...".into();
                                }
                            }
                        }
                        for (i, n) in PERSONA_NAMES.iter().enumerate().rev() {
                            if ui.selectable_label(self.cfg.persona == i, *n).clicked() {
                                self.cfg.persona = i;
                                self.save_and_style(ctx);
                            }
                        }
                    });
                });

                // 6-slot status pills (click to pin/unpin or open Settings)
                ui.horizontal_wrapped(|ui| {
                    let auto_sel = self.cfg.force_slot.is_none();
                    if ui.selectable_label(auto_sel, "AUTO").clicked() {
                        self.cfg.force_slot = None;
                        self.save_and_style(ctx);
                    }
                    for i in 0..MAX_SLOTS {
                        let sl = &self.cfg.slots[i];
                        let bk = match sl.backend {
                            Backend::Local => "GGUF",
                            Backend::Ollama => "OLL",
                            Backend::Api => "API",
                        };
                        let st = if !sl.enabled {
                            "off"
                        } else if self.slot_ready[i] {
                            "ON"
                        } else if self.slot_err[i].is_some() {
                            "ERR"
                        } else {
                            "..."
                        };
                        let text = format!("{}:{} [{bk}] {st}", i + 1, sl.name);
                        let pinned = self.cfg.force_slot == Some(i);
                        let r = ui.selectable_label(pinned, RichText::new(text).small());
                        let r = if let Some(err) = &self.slot_err[i] {
                            r.on_hover_text(err)
                        } else {
                            r.on_hover_text(format!("Role: {}", sl.role))
                        };
                        if r.clicked() {
                            if sl.enabled {
                                self.cfg.force_slot = if pinned { None } else { Some(i) };
                                self.save_and_style(ctx);
                            } else {
                                self.settings_open = true;
                                self.settings_tab = SettingsTab::Models;
                            }
                        }
                    }
                });

                // Mode toggles
                ui.horizontal_wrapped(|ui| {
                    let before = self.cfg.clone();
                    ui.checkbox(&mut self.cfg.agent, "Agent");
                    ui.checkbox(&mut self.cfg.hyper, "Hyper");
                    ui.checkbox(&mut self.cfg.voice, "Voice");
                    ui.checkbox(&mut self.cfg.visible_default, "Show on screen");
                    ui.checkbox(&mut self.cfg.pixel, "Pixel");
                    if self.cfg != before {
                        self.save_and_style(ctx);
                        if self.cfg.hyper != before.hyper {
                            self.apply_engines();
                        }
                    }
                });

                let loading = (0..MAX_SLOTS).any(|i| self.cfg.slots[i].enabled && !self.slot_ready[i] && self.slot_err[i].is_none());
                if loading {
                    ui.add(egui::ProgressBar::new(self.progress).show_percentage().animate(true));
                }
            });

        egui::TopBottomPanel::bottom("in")
            .frame(egui::Frame::none().fill(panel).inner_margin(egui::Margin::symmetric(14.0, 10.0)))
            .show(ctx, |ui| {
                if let Some(a) = self.awaiting.clone() {
                    let key = perm_key(&a, &self.workdir());
                    ui.label(RichText::new("DOOM needs permission").small().strong().color(col));
                    ui.label(RichText::new(a.describe()).monospace());
                    ui.horizontal_wrapped(|ui| {
                        if ui.button(RichText::new("Allow this time").strong().color(col)).clicked() {
                            self.awaiting = None;
                            self.run(a.clone());
                        }
                        if let Some(k) = &key {
                            if ui.button("Allow this session").clicked() {
                                self.perms.session.insert(k.clone());
                                self.awaiting = None;
                                self.run(a.clone());
                            }
                            if ui.button(format!("Always allow {}", pretty(k))).clicked() {
                                self.perms.always.insert(k.clone());
                                save_perm(k);
                                self.awaiting = None;
                                self.run(a.clone());
                            }
                        }
                        if ui.button("Don't allow").clicked() {
                            self.awaiting = None;
                            let v = self.visible;
                            self.feed("The user did not allow this action.".into(), v);
                        }
                    });
                    ui.separator();
                }
                ui.horizontal(|ui| {
                    let w = (ui.available_width() - 180.0).max(100.0);
                    let r = ui.add(
                        egui::TextEdit::singleline(&mut self.input)
                            .desired_width(w)
                            .margin(egui::vec2(12.0, 9.0))
                            .hint_text("Tell DOOM what to do... (add 'show me' to watch on screen)"),
                    );
                    let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    let can = self.any_ready() && !self.routing && !self.side_active;
                    if ui.add_enabled(can, egui::Button::new(RichText::new("Send").strong().color(col))).clicked() || enter {
                        let t = std::mem::take(&mut self.input);
                        self.send(t);
                        r.request_focus();
                    }
                    let lbl = if self.listening { "Listening..." } else { "Mic" };
                    if ui.add_enabled(self.first_ready().is_some() && !self.listening, egui::Button::new(lbl)).clicked() {
                        self.listening = true;
                        listen(self.tx.clone());
                    }
                });
            });

        egui::CentralPanel::default().show(ctx, |ui| {
            if px {
                let r = ui.max_rect();
                let p = ui.painter();
                let dotc = Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), 22);
                let mut y = r.top();
                while y < r.bottom() {
                    let mut x = r.left();
                    while x < r.right() {
                        p.rect_filled(egui::Rect::from_min_size(egui::pos2(x, y), egui::vec2(2.0, 2.0)), 0.0, dotc);
                        x += 16.0;
                    }
                    y += 16.0;
                }
            }
            egui::ScrollArea::vertical()
                .id_source("messages_scroll")
                .stick_to_bottom(true)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.add_space(8.0);
                    if self.session.messages.is_empty() {
                        ui.add_space(40.0);
                        ui.vertical_centered(|ui| {
                            self.avatar(ui, col, 2.0);
                            ui.label(RichText::new("Tell me what to do.").size(if px { 14.0 } else { 22.0 }).color(col));
                            ui.label(RichText::new("Background by default. Say \"show me\" to watch actions on screen.").small().color(Color32::GRAY));
                            ui.label(RichText::new("Chats and memory auto-save and stay shared with the `doom` CLI.").small().color(Color32::GRAY));
                            ui.label(RichText::new(format!("GGUF folder: {}", engine_dir().join("models").display())).small().color(Color32::GRAY));
                        });
                    }
                    let blink = (self.t0.elapsed().as_millis() / 450) % 2 == 0;
                    let maxw = ui.available_width() * self.cfg.bubble_width;
                    let rd = if px { 0.0 } else { 14.0 };
                    let sw = if px { 2.0_f32 } else { 1.0_f32 };
                    for (i, m) in self.session.messages.iter().enumerate() {
                        if m.hidden {
                            continue;
                        }
                        let is_result = m.is_user && m.text.starts_with("[result]");
                        let mut body = if m.is_user {
                            m.text.trim_start_matches("[result]\n").to_string()
                        } else if self.visible {
                            m.text.clone()
                        } else {
                            strip_blocks(&m.text)
                        };
                        let streaming = (self.busy && self.msg_slot[self.task_slot] == Some(i) && self.task_slot == m.slot)
                            || (self.side_active && self.msg_slot[self.side_slot] == Some(i));
                        if !m.is_user && body.trim().is_empty() && !streaming {
                            continue;
                        }
                        if streaming {
                            body.push_str(if blink { " _" } else { "  " });
                        }
                        if body.trim().is_empty() {
                            body = "...".into();
                        }
                        let layout = if m.is_user && !is_result {
                            egui::Layout::right_to_left(egui::Align::TOP)
                        } else {
                            egui::Layout::left_to_right(egui::Align::TOP)
                        };
                        let (fill, who, c) = if is_result {
                            (Color32::from_rgb(8, 24, 12), "ACTION".to_string(), mix(col, Color32::BLACK, 0.2))
                        } else if m.is_user {
                            (Color32::from_rgb(20, 42, 26), "YOU".to_string(), Color32::from_rgb(200, 235, 210))
                        } else {
                            (
                                Color32::from_rgb(11, 21, 14),
                                format!("{} - S{}:{}", PERSONA_NAMES[self.cfg.persona.min(2)], m.slot + 1, self.cfg.slot_name(m.slot)),
                                col,
                            )
                        };
                        let size = font_sz(&self.cfg);
                        ui.with_layout(layout, |ui| {
                            egui::Frame::none()
                                .fill(fill)
                                .rounding(rd)
                                .inner_margin(egui::Margin::symmetric(14.0, 10.0))
                                .stroke(egui::Stroke::new(
                                    sw,
                                    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), if px { 140 } else { 50 }),
                                ))
                                .show(ui, |ui| {
                                    ui.set_max_width(maxw);
                                    ui.label(RichText::new(who).small().strong().color(c));
                                    let rt = if is_result {
                                        RichText::new(body).monospace().size(size * 0.85)
                                    } else {
                                        RichText::new(body).size(size)
                                    };
                                    ui.add(egui::Label::new(rt).wrap(true));
                                });
                        });
                        ui.add_space(6.0);
                    }
                });
        });

        self.settings_ui(ctx);
        ctx.request_repaint_after(Duration::from_millis(33));
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.persist_chat();
        for l in 0..MAX_SLOTS {
            if let Some(mut c) = self.servers[l].lock().unwrap_or_else(|e| e.into_inner()).take() {
                let _ = c.kill();
                let _ = c.wait();
            }
        }
    }
}

fn main() -> Result<(), eframe::Error> {
    let opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1160.0, 760.0])
            .with_min_inner_size([680.0, 440.0])
            .with_icon(Arc::new(app_icon()))
            .with_title("OPEN DOOM"),
        ..Default::default()
    };
    eframe::run_native("OPEN DOOM", opts, Box::new(|cc| Box::new(App::new(cc))))
}
