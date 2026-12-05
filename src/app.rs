//! Uygulama durumu ve mantığı. Çizim `ui/` altındaki dosyalarda; onlar `Action` üretir,
//! burada uygulanır. Böylece çizim sırasında durum değişmez, kayma ve titreme olmaz.

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};

use egui::{Id, Key, Modifiers};

use crate::agent::mcp::McpHub;
use crate::agent::permissions::{self, Rule};
use crate::agent::workspace::{self, Skill};
use crate::agent::{self, AgentEvent, Approval, Emitter, TurnConfig};
use crate::config::{self, Motion, Settings};
use crate::model::{Attachment, Message, Mode, Role, Session, ToolCall, ToolStatus};
use crate::theme;
use crate::ui::desk::Desk;
use crate::ui::highlight;
use crate::ui::markdown::MdCache;
use crate::ui::murmuration::Murmuration;
use crate::ui::palette::Palette;
use crate::ui::settings::SettingsUi;

pub struct Live {
    pub session: String,
    pub text: String,
    pub reasoning: String,
    pub started: f64,
    pub step_started: f64,
    /// Başlamış ama sonucu gelmemiş araç çağrıları
    pub running: Vec<(ToolCall, f64)>,
    pub notice: Option<(String, f64)>,
    pub abort: tokio::task::AbortHandle,
}

pub struct PendingApproval {
    pub call: ToolCall,
    pub reply: tokio::sync::oneshot::Sender<Approval>,
}

#[derive(Default)]
pub struct Composer {
    pub text: String,
    pub attachments: Vec<Attachment>,
    pub popup_sel: usize,
    pub focus: bool,
    /// Yukarı okla gezilen önceki mesajlar
    pub history_pos: Option<usize>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ToastKind {
    Info,
    Ok,
    Error,
}

pub struct Toast {
    pub text: String,
    pub kind: ToastKind,
    pub born: f64,
    pub ttl: f64,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Overlay {
    None,
    Palette,
    Settings,
}

/// Arayüzün istediği işler. Çizimden sonra sırayla uygulanır.
pub enum Action {
    NewSession,
    OpenSession(String),
    DeleteSession(String),
    RenameSession(String, String),
    TogglePin(String),
    PickFolder,
    SetWorkspace(PathBuf),
    Send,
    SendText(String),
    Stop,
    Approve(Approval),
    SetMode(Mode),
    SetModel(String),
    SetProvider(String),
    UndoTurn(usize),
    OpenFile(PathBuf),
    AttachPath(PathBuf),
    PickAttachment,
    RemoveAttachment(usize),
    Copy(String),
    EditMessage(String),
    Retry,
    Command(String),
    OpenSettings(Option<crate::ui::settings::Section>),
    OpenPalette,
    CloseOverlay,
    ToggleRail,
    ToggleDesk,
    DeskTab(crate::ui::desk::Tab),
    Toast(String, ToastKind),
    RunConsole(String),
    RevealInExplorer(PathBuf),
    ReloadMcp,
    RefreshWorkspace,
    FetchModels(String),
    TestProvider(String),
    SaveSettings,
    Summarize,
    ExportMarkdown,
}

/// Arka plandaki yan işlerin sonuçları.
pub enum UiMsg {
    Models { provider: String, result: Result<Vec<String>, String>, test: bool },
    Summary { session: String, upto: usize, result: Result<String, String> },
    FileIndex { root: PathBuf, files: Vec<String> },
    McpChanged,
    ConsoleChunk { id: usize, chunk: String },
    ConsoleDone { id: usize, code: i32 },
}

pub struct App {
    pub rt: tokio::runtime::Runtime,
    pub settings: Settings,
    pub sessions: Vec<Session>,
    pub cur: String,
    tx: Sender<AgentEvent>,
    rx: Receiver<AgentEvent>,
    pub ui_tx: Sender<UiMsg>,
    ui_rx: Receiver<UiMsg>,
    pub live: Option<Live>,
    pub approval: Option<PendingApproval>,
    pub composer: Composer,
    pub queue: VecDeque<(String, Vec<Attachment>)>,
    pub desk: Desk,
    pub overlay: Overlay,
    pub palette: Palette,
    pub settings_ui: SettingsUi,
    pub toasts: Vec<Toast>,
    pub mcp: Arc<McpHub>,
    pub skills: Vec<Skill>,
    pub instructions: Vec<(String, String)>,
    pub project_rules: Vec<Rule>,
    pub session_allow: Vec<Rule>,
    rules: Arc<Mutex<Vec<Rule>>>,
    pub hl: highlight::Cache,
    pub md: MdCache,
    pub copied: HashMap<Id, f64>,
    pub flock: Murmuration,
    /// Araç kartlarının açık/kapalı tercihi
    pub expanded: HashMap<String, bool>,
    /// Komut çıktısı ve alt ajan ilerlemesi (çağrı kimliğine göre)
    pub outputs: HashMap<String, String>,
    /// Mesajın ilk görüldüğü an (giriş animasyonu)
    pub appear: HashMap<String, f64>,
    pub file_index: Vec<String>,
    pub actions: Vec<Action>,
    pub dirty: bool,
    last_save: f64,
    pub now: f64,
    pub dt: f32,
    pub summarizing: bool,
    pub rename: Option<(String, String)>,
    pub confirm_delete: Option<(String, f64)>,
    pub rail_filter: String,
    pub scroll_to_bottom: bool,
    pub focused_window: bool,
    pub models_loading: Option<String>,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let ctx = &cc.egui_ctx;
        theme::install_fonts(ctx);
        theme::install_style(ctx);
        egui_extras::install_image_loaders(ctx);

        let settings = config::load_settings();
        ctx.set_zoom_factor(settings.ui_scale.clamp(0.75, 1.6));
        let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(4).enable_all().thread_name("crow-rt").build().expect("tokio");
        let (tx, rx) = channel();
        let (ui_tx, ui_rx) = channel();
        let mut sessions = config::load_sessions();
        let fresh = Session::new(settings.recent_workspaces.first().cloned().filter(|p| p.is_dir()));
        let cur = fresh.id.clone();
        sessions.insert(0, fresh);

        let mut app = Self {
            rt,
            settings,
            sessions,
            cur,
            tx,
            rx,
            ui_tx,
            ui_rx,
            live: None,
            approval: None,
            composer: Composer { focus: true, ..Default::default() },
            queue: VecDeque::new(),
            desk: Desk::default(),
            overlay: Overlay::None,
            palette: Palette::default(),
            settings_ui: SettingsUi::default(),
            toasts: Vec::new(),
            mcp: Arc::new(McpHub::default()),
            skills: Vec::new(),
            instructions: Vec::new(),
            project_rules: Vec::new(),
            session_allow: Vec::new(),
            rules: Arc::new(Mutex::new(Vec::new())),
            hl: highlight::Cache::default(),
            md: MdCache::default(),
            copied: HashMap::new(),
            flock: Murmuration::default(),
            expanded: HashMap::new(),
            outputs: HashMap::new(),
            appear: HashMap::new(),
            file_index: Vec::new(),
            actions: Vec::new(),
            dirty: false,
            last_save: 0.0,
            now: 0.0,
            dt: 0.016,
            summarizing: false,
            rename: None,
            confirm_delete: None,
            rail_filter: String::new(),
            scroll_to_bottom: true,
            focused_window: true,
            models_loading: None,
        };
        app.workspace_changed(ctx);
        app
    }

    // ── Erişim ────────────────────────────────────────────────────────────

    pub fn session(&self) -> &Session {
        self.sessions.iter().find(|s| s.id == self.cur).unwrap_or(&self.sessions[0])
    }

    pub fn session_mut(&mut self) -> &mut Session {
        let idx = self.sessions.iter().position(|s| s.id == self.cur).unwrap_or(0);
        &mut self.sessions[idx]
    }

    fn session_by_id(&mut self, id: &str) -> Option<&mut Session> {
        self.sessions.iter_mut().find(|s| s.id == id)
    }

    pub fn workspace(&self) -> Option<PathBuf> {
        self.session().workspace.clone()
    }

    pub fn busy(&self) -> bool {
        self.live.is_some()
    }

    pub fn busy_here(&self) -> bool {
        self.live.as_ref().map(|l| l.session == self.cur).unwrap_or(false)
    }

    pub fn motion(&self) -> f32 {
        match self.settings.motion {
            Motion::Full => 1.0,
            Motion::Reduced => 0.45,
            Motion::Off => 0.0,
        }
    }

    pub fn toast(&mut self, text: impl Into<String>, kind: ToastKind) {
        let text = text.into();
        self.toasts.retain(|t| t.text != text);
        let ttl = if kind == ToastKind::Error { 6.0 } else { 3.2 };
        self.toasts.push(Toast { text, kind, born: self.now, ttl });
        if self.toasts.len() > 4 {
            self.toasts.remove(0);
        }
    }

    fn note(&mut self, text: impl Into<String>) {
        let m = Message::new(Role::System, text);
        self.appear.insert(m.id.clone(), self.now);
        self.session_mut().messages.push(m);
        self.scroll_to_bottom = true;
    }

    // ── Çalışma klasörü ───────────────────────────────────────────────────

    pub fn workspace_changed(&mut self, ctx: &egui::Context) {
        let ws = self.workspace();
        self.instructions = ws.as_deref().map(workspace::load_instructions).unwrap_or_default();
        self.skills = workspace::load_skills(ws.as_deref(), &config::data_dir());
        self.project_rules = ws.as_deref().map(|w| permissions::from_settings(&workspace::project_settings(w))).unwrap_or_default();
        self.desk.reset(ws.clone());
        self.file_index.clear();
        if let Some(root) = ws.clone() {
            let tx = self.ui_tx.clone();
            let c = ctx.clone();
            std::thread::spawn(move || {
                let mut files = Vec::new();
                for e in ignore::WalkBuilder::new(&root).hidden(false).filter_entry(|e| e.file_name() != ".git").build().flatten() {
                    if e.file_type().map(|t| t.is_file()).unwrap_or(false) {
                        files.push(workspace::relative(&root, e.path()));
                        if files.len() >= 40_000 {
                            break;
                        }
                    }
                }
                files.sort();
                let _ = tx.send(UiMsg::FileIndex { root, files });
                c.request_repaint();
            });
        }
        self.reload_mcp(ctx);
    }

    fn mcp_configs(&self) -> Vec<serde_json::Value> {
        let mut out = Vec::new();
        if let Ok(v) = serde_json::from_str(&self.settings.mcp_json) {
            out.push(v);
        }
        if let Some(w) = self.workspace() {
            for f in [".mcp.json", ".opencrow/mcp.json"] {
                if let Some(v) = std::fs::read_to_string(w.join(f)).ok().and_then(|t| serde_json::from_str(&t).ok()) {
                    out.push(v);
                }
            }
        }
        out
    }

    pub fn reload_mcp(&mut self, ctx: &egui::Context) {
        let configs = self.mcp_configs();
        let hub = self.mcp.clone();
        let tx = self.ui_tx.clone();
        let c = ctx.clone();
        self.rt.spawn(async move {
            hub.reload(configs, move || {
                let _ = tx.send(UiMsg::McpChanged);
                c.request_repaint();
            })
            .await;
        });
    }

    fn set_workspace(&mut self, path: PathBuf, ctx: &egui::Context) {
        if !path.is_dir() {
            self.toast("Klasör bulunamadı", ToastKind::Error);
            return;
        }
        if self.busy_here() {
            self.toast("Ajan çalışırken klasör değiştirilemez", ToastKind::Error);
            return;
        }
        if self.session().is_empty() {
            self.session_mut().workspace = Some(path.clone());
        } else {
            let s = Session::new(Some(path.clone()));
            self.cur = s.id.clone();
            self.sessions.insert(0, s);
        }
        self.settings.remember_workspace(&path);
        config::save_settings(&self.settings);
        self.workspace_changed(ctx);
        self.composer.focus = true;
    }

    // ── Gönderme ──────────────────────────────────────────────────────────

    fn current_rules(&self) -> Vec<Rule> {
        let mut r = permissions::from_lists(&self.settings.allow, &self.settings.ask, &self.settings.deny);
        r.extend(self.project_rules.iter().cloned());
        r.extend(self.session_allow.iter().cloned());
        r
    }

    fn system_extra(&self) -> String {
        let mut parts = Vec::new();
        let style = self.settings.style.instruction();
        if !style.is_empty() {
            parts.push(style.to_string());
        }
        if !self.settings.custom_instructions.trim().is_empty() {
            parts.push(format!("Kullanıcının genel talimatları:\n{}", self.settings.custom_instructions.trim()));
        }
        let ins = workspace::render_instructions(&self.instructions);
        if !ins.is_empty() {
            parts.push(ins);
        }
        if !self.skills.is_empty() {
            let list = self.skills.iter().map(|s| format!("- /{}: {}", s.name, s.description)).collect::<Vec<_>>().join("\n");
            parts.push(format!("Kullanıcının çağırabileceği beceriler (uygunsa önerebilirsin):\n{list}"));
        }
        parts.join("\n\n")
    }

    fn submit(&mut self, ctx: &egui::Context) {
        let text = self.composer.text.trim().to_string();
        let atts = std::mem::take(&mut self.composer.attachments);
        if text.is_empty() && atts.is_empty() {
            return;
        }
        self.composer.text.clear();
        self.composer.history_pos = None;
        if text.starts_with('/') && atts.is_empty() && self.run_command(&text, ctx) {
            return;
        }
        if self.busy() {
            self.queue.push_back((text, atts));
            self.toast(format!("Sıraya alındı ({})", self.queue.len()), ToastKind::Info);
            return;
        }
        self.start_turn(text, atts, ctx);
    }

    pub fn start_turn(&mut self, text: String, atts: Vec<Attachment>, ctx: &egui::Context) {
        if !self.settings.is_ready() {
            self.toast("Önce bir sağlayıcı ve model seç", ToastKind::Error);
            self.actions.push(Action::OpenSettings(Some(crate::ui::settings::Section::Providers)));
            self.composer.text = text;
            self.composer.attachments = atts;
            return;
        }
        let Some(provider) = self.settings.provider().cloned() else { return };
        let model = self.settings.model();

        let mut user = Message::new(Role::User, text.clone());
        user.attachments = atts;
        self.appear.insert(user.id.clone(), self.now);
        {
            let s = self.session_mut();
            if s.messages.iter().all(|m| m.role != Role::User) {
                s.title = agent::title_from(&text);
            }
            s.messages.push(user);
            s.updated = crate::model::now_ms();
            s.model = Some(model.clone());
            s.provider = Some(provider.id.clone());
        }
        self.dirty = true;
        self.scroll_to_bottom = true;

        if let Ok(mut g) = self.rules.lock() {
            *g = self.current_rules();
        }
        let cfg = TurnConfig {
            base_url: provider.base_url.clone(),
            api_key: provider.key(),
            model,
            ask_usage: provider.ask_usage,
            workspace: self.workspace(),
            mode: self.settings.mode,
            rules: self.rules.clone(),
            system_extra: self.system_extra(),
            max_steps: self.settings.max_steps.clamp(4, 200),
            command_timeout: self.settings.command_timeout,
            mcp: self.mcp.clone(),
        };
        let s = self.session();
        let history = s.messages.clone();
        let summary = s.summary.clone();
        let upto = s.summary_upto;
        let emit = Emitter::new(self.tx.clone(), ctx.clone());
        let handle = self.rt.spawn(agent::run_turn(history, summary, upto, cfg, emit));
        self.live = Some(Live {
            session: self.cur.clone(),
            text: String::new(),
            reasoning: String::new(),
            started: self.now,
            step_started: self.now,
            running: Vec::new(),
            notice: None,
            abort: handle.abort_handle(),
        });
    }

    pub fn stop(&mut self) {
        let Some(live) = self.live.take() else { return };
        live.abort.abort();
        self.approval = None;
        let sid = live.session.clone();
        if let Some(s) = self.session_by_id(&sid) {
            if !live.text.trim().is_empty() || !live.reasoning.trim().is_empty() {
                let mut m = Message::new(Role::Assistant, live.text.clone());
                m.reasoning = (!live.reasoning.trim().is_empty()).then(|| live.reasoning.clone());
                s.messages.push(m);
            }
            // Sonucu olmayan çağrılara "durduruldu" ekle; yoksa sonraki istek reddedilir
            let mut missing: Vec<ToolCall> = Vec::new();
            for (i, m) in s.messages.iter().enumerate() {
                if m.role == Role::Assistant {
                    for c in &m.tool_calls {
                        let has = s.messages[i + 1..].iter().any(|r| r.tool_call_id.as_deref() == Some(&c.id));
                        if !has {
                            missing.push(c.clone());
                        }
                    }
                }
            }
            for c in missing {
                s.messages.push(Message::tool_result(&c, "Kullanıcı durdurdu.".into(), ToolStatus::Cancelled, None));
            }
            s.messages.push(Message::new(Role::System, "Durduruldu."));
            s.updated = crate::model::now_ms();
        }
        self.queue.clear();
        self.dirty = true;
    }

    // ── Ajan olayları ─────────────────────────────────────────────────────

    fn drain_events(&mut self, ctx: &egui::Context) {
        let mut finished = false;
        while let Ok(ev) = self.rx.try_recv() {
            let Some(live) = self.live.as_mut() else {
                // Durdurulmuş bir turun gecikmiş olayları: onay isteği gelirse reddet
                if let AgentEvent::Approval { reply, .. } = ev {
                    let _ = reply.send(Approval::Deny);
                }
                continue;
            };
            let sid = live.session.clone();
            match ev {
                AgentEvent::Text(t) => live.text.push_str(&t),
                AgentEvent::Reasoning(t) => live.reasoning.push_str(&t),
                AgentEvent::Assistant(m) => {
                    live.text.clear();
                    live.reasoning.clear();
                    live.step_started = self.now;
                    for c in &m.tool_calls {
                        let auto = matches!(c.name.as_str(), "edit_file" | "write_file" | "run_command" | "todo_write" | "task");
                        self.expanded.entry(c.id.clone()).or_insert(auto);
                    }
                    self.appear.insert(m.id.clone(), self.now);
                    if let Some(s) = self.session_by_id(&sid) {
                        s.messages.push(m);
                    }
                }
                AgentEvent::ToolStart { call, .. } => {
                    live.running.push((call, self.now));
                }
                AgentEvent::Approval { call, reply } => {
                    self.approval = Some(PendingApproval { call, reply });
                    if !self.focused_window {
                        ctx.send_viewport_cmd(egui::ViewportCommand::RequestUserAttention(egui::UserAttentionType::Informational));
                    }
                    self.scroll_to_bottom = true;
                }
                AgentEvent::ToolOutput { call_id, chunk } => {
                    let o = self.outputs.entry(call_id).or_default();
                    if o.len() < 400_000 {
                        o.push_str(&chunk);
                    }
                }
                AgentEvent::ToolResult(m) => {
                    if let Some(id) = &m.tool_call_id {
                        live.running.retain(|(c, _)| &c.id != id);
                        if m.tool_status == Some(ToolStatus::Error) {
                            self.expanded.insert(id.clone(), true);
                        }
                    }
                    if let Some(cp) = &m.checkpoint {
                        self.desk.file_changed(Path::new(&cp.path));
                    }
                    if let Some(s) = self.session_by_id(&sid) {
                        s.messages.push(m);
                    }
                }
                AgentEvent::Todos(t) => {
                    if let Some(s) = self.session_by_id(&sid) {
                        s.todos = t;
                    }
                }
                AgentEvent::Notice(n) => {
                    live.notice = Some((n.clone(), self.now));
                }
                AgentEvent::Error(e) => {
                    let m = Message::new(Role::System, format!("Hata: {e}"));
                    self.appear.insert(m.id.clone(), self.now);
                    if let Some(s) = self.session_by_id(&sid) {
                        s.messages.push(m);
                    }
                }
                AgentEvent::Done => finished = true,
            }
            self.dirty = true;
        }
        if finished {
            if let Some(live) = self.live.take() {
                let sid = live.session.clone();
                if let Some(s) = self.session_by_id(&sid) {
                    s.updated = crate::model::now_ms();
                    config::save_session(s);
                }
                if !self.focused_window {
                    ctx.send_viewport_cmd(egui::ViewportCommand::RequestUserAttention(egui::UserAttentionType::Informational));
                }
                self.desk.refresh_tree();
            }
            self.approval = None;
            if let Some((t, a)) = self.queue.pop_front() {
                self.start_turn(t, a, ctx);
            }
        }
    }

    fn answer_approval(&mut self, a: Approval) {
        let Some(p) = self.approval.take() else { return };
        if matches!(a, Approval::Always) {
            let args = p.call.args();
            if let Some(rule) = permissions::allow_rule_for(&p.call.name, &args) {
                let text = rule.format();
                self.session_allow.push(rule);
                if let Some(w) = self.workspace() {
                    match workspace::persist_allow_rule(&w, &text) {
                        Ok(()) => self.toast(format!("Kural eklendi: {text}"), ToastKind::Ok),
                        Err(e) => self.toast(format!("Kural kaydedilemedi: {e}"), ToastKind::Error),
                    }
                }
            }
        }
        let _ = p.reply.send(a);
    }

    fn drain_ui(&mut self, ctx: &egui::Context) {
        while let Ok(msg) = self.ui_rx.try_recv() {
            match msg {
                UiMsg::Models { provider, result, test } => {
                    self.models_loading = None;
                    match result {
                        Ok(list) => {
                            let n = list.len();
                            if let Some(p) = self.settings.providers.iter_mut().find(|p| p.id == provider) {
                                p.models = list;
                                if p.default_model.is_empty() {
                                    p.default_model = p.models.first().cloned().unwrap_or_default();
                                }
                            }
                            config::save_settings(&self.settings);
                            self.toast(if test { format!("Bağlantı çalışıyor · {n} model") } else { format!("{n} model bulundu") }, ToastKind::Ok);
                        }
                        Err(e) => self.toast(e, ToastKind::Error),
                    }
                }
                UiMsg::Summary { session, upto, result } => {
                    self.summarizing = false;
                    match result {
                        Ok(text) if !text.trim().is_empty() => {
                            if let Some(s) = self.session_by_id(&session) {
                                s.summary = Some(text);
                                s.summary_upto = upto;
                                s.messages.push(Message::new(Role::System, "Bağlam özetlendi. Bundan sonra eski mesajlar yerine özet gönderilir."));
                                config::save_session(s);
                            }
                            self.toast("Konuşma özetlendi", ToastKind::Ok);
                        }
                        Ok(_) => self.toast("Özet boş döndü", ToastKind::Error),
                        Err(e) => self.toast(format!("Özetlenemedi: {e}"), ToastKind::Error),
                    }
                }
                UiMsg::FileIndex { root, files } => {
                    if self.workspace().as_deref() == Some(root.as_path()) {
                        self.file_index = files;
                    }
                }
                UiMsg::McpChanged => {}
                UiMsg::ConsoleChunk { id, chunk } => self.desk.console_chunk(id, &chunk),
                UiMsg::ConsoleDone { id, code } => {
                    self.desk.console_done(id, code);
                    self.desk.refresh_tree();
                }
            }
        }
        let _ = ctx;
    }

    // ── Komutlar ──────────────────────────────────────────────────────────

    /// Slash komutunu çalıştırır. Bilinmeyen komutta false döner (metin olarak gönderilir).
    pub fn run_command(&mut self, input: &str, ctx: &egui::Context) -> bool {
        let body = input.trim().trim_start_matches('/');
        let (name, args) = body.split_once(char::is_whitespace).map(|(a, b)| (a, b.trim())).unwrap_or((body, ""));
        let name = name.to_lowercase();
        match name.as_str() {
            "yeni" | "new" | "clear" => self.actions.push(Action::NewSession),
            "klasor" | "klasör" | "folder" => self.actions.push(Action::PickFolder),
            "model" => {
                if args.is_empty() {
                    self.palette.open_with("model ");
                    self.overlay = Overlay::Palette;
                } else {
                    self.actions.push(Action::SetModel(args.to_string()));
                }
            }
            "mod" | "mode" => match Mode::parse(args) {
                Some(m) => self.actions.push(Action::SetMode(m)),
                None => self.actions.push(Action::SetMode(self.settings.mode.next())),
            },
            "stil" | "style" => {
                self.settings.style = match args.to_lowercase().as_str() {
                    "kisa" | "kısa" | "concise" => config::Style::Concise,
                    "aciklayici" | "açıklayıcı" | "explanatory" => config::Style::Explanatory,
                    "" => match self.settings.style {
                        config::Style::Normal => config::Style::Concise,
                        config::Style::Concise => config::Style::Explanatory,
                        config::Style::Explanatory => config::Style::Normal,
                    },
                    _ => config::Style::Normal,
                };
                config::save_settings(&self.settings);
                self.toast(format!("Yanıt stili: {}", self.settings.style.label()), ToastKind::Info);
            }
            "init" => {
                let prompt = "Bu projeyi incele ve kök klasörde OPENCROW.md dosyası oluştur. İçinde: projenin amacı, klasör yapısı, derleme/test/çalıştırma komutları, kod stili ve dikkat edilecek kurallar olsun. Kısa ve gerçek bilgilere dayalı yaz; emin olmadığın şeyi uydurma.";
                self.start_turn(prompt.into(), Vec::new(), ctx);
            }
            "ozet" | "özet" | "compact" => self.actions.push(Action::Summarize),
            "geri-al" | "geri" | "undo" => {
                let t = self.session().turn_count();
                self.actions.push(Action::UndoTurn(t));
            }
            "degisiklikler" | "değişiklikler" | "diff" => self.actions.push(Action::DeskTab(crate::ui::desk::Tab::Changes)),
            "gorevler" | "görevler" | "todo" => self.actions.push(Action::DeskTab(crate::ui::desk::Tab::Tasks)),
            "konsol" | "terminal" => self.actions.push(Action::DeskTab(crate::ui::desk::Tab::Console)),
            "kopyala" | "copy" => {
                let last = self.session().messages.iter().rev().find(|m| m.role == Role::Assistant && !m.content.trim().is_empty()).map(|m| m.content.clone());
                match last {
                    Some(t) => {
                        ctx.copy_text(t);
                        self.toast("Son yanıt kopyalandı", ToastKind::Ok);
                    }
                    None => self.toast("Kopyalanacak yanıt yok", ToastKind::Info),
                }
            }
            "aktar" | "export" => self.actions.push(Action::ExportMarkdown),
            "ayarlar" | "settings" => self.actions.push(Action::OpenSettings(None)),
            "mcp" => self.actions.push(Action::OpenSettings(Some(crate::ui::settings::Section::Mcp))),
            "bellek" | "memory" => {
                let mut lines = vec!["**Yüklü talimatlar**".to_string()];
                if self.instructions.is_empty() {
                    lines.push("- yok (OPENCROW.md, CLAUDE.md, AGENTS.md aranır)".into());
                }
                for (f, c) in &self.instructions {
                    lines.push(format!("- `{f}` · {} karakter", c.len()));
                }
                lines.push("\n**İzin kuralları**".into());
                let rules = self.current_rules();
                if rules.is_empty() {
                    lines.push("- yok".into());
                }
                for r in rules {
                    let b = match r.behavior {
                        permissions::Behavior::Allow => "izin",
                        permissions::Behavior::Ask => "sor",
                        permissions::Behavior::Deny => "engel",
                    };
                    lines.push(format!("- {b}: `{}`", r.format()));
                }
                self.note(lines.join("\n"));
            }
            "beceriler" | "skills" => {
                if self.skills.is_empty() {
                    self.note("Beceri yok. `.opencrow/skills/<ad>/SKILL.md` ya da `.claude/skills/<ad>/SKILL.md` ekleyebilirsin.");
                } else {
                    let list = self.skills.iter().map(|s| format!("- `/{}` · {}", s.name, s.description)).collect::<Vec<_>>().join("\n");
                    self.note(format!("**Beceriler**\n{list}"));
                }
            }
            "yardim" | "yardım" | "help" => self.note(HELP),
            _ => {
                if let Some(skill) = self.skills.iter().find(|s| s.name == name).cloned() {
                    let prompt = if args.is_empty() {
                        format!("`{}` becerisini uygula.\n\n{}", skill.name, skill.body)
                    } else {
                        format!("`{}` becerisini uygula.\n\n{}\n\nİstek: {args}", skill.name, skill.body)
                    };
                    if self.busy() {
                        self.queue.push_back((prompt, Vec::new()));
                    } else {
                        self.start_turn(prompt, Vec::new(), ctx);
                    }
                    return true;
                }
                return false;
            }
        }
        true
    }

    fn undo_turn(&mut self, turn: usize) {
        if self.busy_here() {
            self.toast("Ajan çalışırken geri alınamaz", ToastKind::Error);
            return;
        }
        let changes = self.session().changes_in_turn(turn);
        if changes.is_empty() {
            self.toast("Bu turda dosya değişikliği yok", ToastKind::Info);
            return;
        }
        let mut ok = 0;
        let mut errors = Vec::new();
        for cp in &changes {
            let p = PathBuf::from(&cp.path);
            let r = match &cp.before {
                None => std::fs::remove_file(&p),
                Some(b) => std::fs::write(&p, b),
            };
            match r {
                Ok(()) => ok += 1,
                Err(e) => errors.push(format!("{}: {e}", p.display())),
            }
            self.desk.file_changed(&p);
        }
        // Geri alınan turun kayıtlarını temizle: aynı tur iki kez geri alınmasın
        {
            let s = self.session_mut();
            let mut t = 0;
            for m in s.messages.iter_mut() {
                if m.role == Role::User {
                    t += 1;
                }
                if t == turn && m.checkpoint.is_some() {
                    m.checkpoint = None;
                }
            }
        }
        self.desk.refresh_tree();
        if errors.is_empty() {
            self.note(format!("{turn}. turdaki {ok} dosya değişikliği geri alındı."));
            self.toast(format!("{ok} dosya geri alındı"), ToastKind::Ok);
        } else {
            self.note(format!("Geri alma kısmen başarısız:\n{}", errors.join("\n")));
            self.toast("Bazı dosyalar geri alınamadı", ToastKind::Error);
        }
        self.dirty = true;
    }

    fn attach_path(&mut self, path: &Path) {
        let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        if path.is_dir() {
            self.composer.text.push_str(&format!(" @{} ", self.rel(path)));
            return;
        }
        let Ok(bytes) = std::fs::read(path) else {
            self.toast(format!("{name} okunamadı"), ToastKind::Error);
            return;
        };
        if crate::ui::filetypes::is_image(&name) && !name.to_lowercase().ends_with(".svg") {
            if bytes.len() > 12 * 1024 * 1024 {
                self.toast("Görsel çok büyük (en çok 12 MB)", ToastKind::Error);
                return;
            }
            use base64::Engine;
            let ext = crate::ui::filetypes::ext_of(&name);
            let mime = match ext.as_str() {
                "jpg" | "jpeg" => "image/jpeg",
                "gif" => "image/gif",
                "webp" => "image/webp",
                "bmp" => "image/bmp",
                _ => "image/png",
            };
            let data = format!("data:{mime};base64,{}", base64::engine::general_purpose::STANDARD.encode(&bytes));
            self.composer.attachments.push(Attachment { name, kind: "image".into(), data, path: Some(path.to_string_lossy().to_string()) });
        } else {
            if bytes.iter().take(8000).any(|b| *b == 0) {
                self.toast(format!("{name} ikili dosya, eklenemez"), ToastKind::Error);
                return;
            }
            let text = String::from_utf8_lossy(&bytes).to_string();
            let text = workspace::truncate(&text, 60_000);
            self.composer.attachments.push(Attachment { name, kind: "file".into(), data: text, path: Some(self.rel(path)) });
        }
        self.composer.focus = true;
    }

    pub fn rel(&self, p: &Path) -> String {
        match self.workspace() {
            Some(w) => workspace::relative(&w, p),
            None => p.to_string_lossy().to_string(),
        }
    }

    fn export_markdown(&mut self) {
        let s = self.session().clone();
        let mut out = format!("# {}\n\n", s.title);
        for m in &s.messages {
            match m.role {
                Role::User => out.push_str(&format!("## Sen\n\n{}\n\n", m.content)),
                Role::Assistant => {
                    if !m.content.trim().is_empty() {
                        out.push_str(&format!("## Open Crow\n\n{}\n\n", m.content));
                    }
                    for c in &m.tool_calls {
                        out.push_str(&format!("> {} · `{}`\n\n", agent::tools::label(&c.name), agent::tools::summary(&c.name, &c.args())));
                    }
                }
                _ => {}
            }
        }
        let name = format!("{}.md", s.title.chars().map(|c| if c.is_alphanumeric() || c == ' ' || c == '-' { c } else { '_' }).collect::<String>().trim());
        let mut dlg = rfd::FileDialog::new().set_file_name(&name).add_filter("Markdown", &["md"]);
        if let Some(w) = self.workspace() {
            dlg = dlg.set_directory(w);
        }
        if let Some(path) = dlg.save_file() {
            match std::fs::write(&path, out) {
                Ok(()) => self.toast("Sohbet dışa aktarıldı", ToastKind::Ok),
                Err(e) => self.toast(format!("Yazılamadı: {e}"), ToastKind::Error),
            }
        }
    }

    // ── Eylemleri uygula ──────────────────────────────────────────────────

    pub fn apply_actions(&mut self, ctx: &egui::Context) {
        let actions = std::mem::take(&mut self.actions);
        for a in actions {
            match a {
                Action::NewSession => {
                    if self.session().is_empty() {
                        self.composer.focus = true;
                        continue;
                    }
                    let s = Session::new(self.workspace());
                    self.cur = s.id.clone();
                    self.sessions.insert(0, s);
                    self.composer.focus = true;
                    self.scroll_to_bottom = true;
                }
                Action::OpenSession(id) => {
                    if id == self.cur {
                        continue;
                    }
                    let prev_ws = self.workspace();
                    // Boş taslak oturumu listede tutma
                    if self.session().is_empty() && !self.busy_here() {
                        let cur = self.cur.clone();
                        self.sessions.retain(|s| s.id != cur);
                    }
                    self.cur = id;
                    for m in self.session().messages.iter().map(|m| m.id.clone()).collect::<Vec<_>>() {
                        self.appear.entry(m).or_insert(-10.0);
                    }
                    self.scroll_to_bottom = true;
                    if self.workspace() != prev_ws {
                        self.workspace_changed(ctx);
                    }
                    self.composer.focus = true;
                }
                Action::DeleteSession(id) => {
                    if self.live.as_ref().map(|l| l.session == id).unwrap_or(false) {
                        self.stop();
                    }
                    config::delete_session(&id);
                    self.sessions.retain(|s| s.id != id);
                    if self.sessions.is_empty() || self.cur == id {
                        let s = Session::new(self.settings.recent_workspaces.first().cloned().filter(|p| p.is_dir()));
                        self.cur = s.id.clone();
                        self.sessions.insert(0, s);
                        self.workspace_changed(ctx);
                    }
                    self.toast("İz silindi", ToastKind::Info);
                }
                Action::RenameSession(id, title) => {
                    if let Some(s) = self.session_by_id(&id) {
                        let t = title.trim();
                        if !t.is_empty() {
                            s.title = t.to_string();
                            config::save_session(s);
                        }
                    }
                }
                Action::TogglePin(id) => {
                    if let Some(s) = self.session_by_id(&id) {
                        s.pinned = !s.pinned;
                        config::save_session(s);
                    }
                }
                Action::PickFolder => {
                    let mut dlg = rfd::FileDialog::new().set_title("Çalışma klasörü seç");
                    if let Some(w) = self.workspace() {
                        dlg = dlg.set_directory(w);
                    }
                    if let Some(p) = dlg.pick_folder() {
                        self.set_workspace(p, ctx);
                    }
                }
                Action::SetWorkspace(p) => self.set_workspace(p, ctx),
                Action::Send => self.submit(ctx),
                Action::SendText(t) => {
                    self.composer.text = t;
                    self.submit(ctx);
                }
                Action::Stop => self.stop(),
                Action::Approve(a) => self.answer_approval(a),
                Action::SetMode(m) => {
                    self.settings.mode = m;
                    config::save_settings(&self.settings);
                    self.toast(format!("Mod: {} · {}", m.label(), m.hint()), ToastKind::Info);
                }
                Action::SetModel(m) => {
                    self.settings.active_model = Some(m.clone());
                    config::save_settings(&self.settings);
                    self.toast(format!("Model: {m}"), ToastKind::Info);
                }
                Action::SetProvider(id) => {
                    self.settings.active_provider = Some(id.clone());
                    let def = self.settings.providers.iter().find(|p| p.id == id).map(|p| p.default_model.clone()).unwrap_or_default();
                    self.settings.active_model = (!def.is_empty()).then_some(def);
                    config::save_settings(&self.settings);
                }
                Action::UndoTurn(t) => self.undo_turn(t),
                Action::OpenFile(p) => {
                    self.desk.open_file(&p);
                    self.settings.show_desk = true;
                }
                Action::AttachPath(p) => self.attach_path(&p),
                Action::PickAttachment => {
                    let mut dlg = rfd::FileDialog::new().set_title("Dosya ekle");
                    if let Some(w) = self.workspace() {
                        dlg = dlg.set_directory(w);
                    }
                    if let Some(files) = dlg.pick_files() {
                        for f in files {
                            self.attach_path(&f);
                        }
                    }
                }
                Action::RemoveAttachment(i) => {
                    if i < self.composer.attachments.len() {
                        self.composer.attachments.remove(i);
                    }
                }
                Action::Copy(t) => {
                    ctx.copy_text(t);
                    self.toast("Kopyalandı", ToastKind::Ok);
                }
                Action::EditMessage(id) => {
                    if self.busy_here() {
                        continue;
                    }
                    let s = self.session_mut();
                    if let Some(i) = s.messages.iter().position(|m| m.id == id) {
                        let m = s.messages[i].clone();
                        s.messages.truncate(i);
                        if s.summary_upto > s.messages.len() {
                            s.summary = None;
                            s.summary_upto = 0;
                        }
                        self.composer.text = m.content;
                        self.composer.attachments = m.attachments;
                        self.composer.focus = true;
                        self.dirty = true;
                    }
                }
                Action::Retry => {
                    if self.busy() {
                        continue;
                    }
                    let s = self.session_mut();
                    if let Some(i) = s.messages.iter().rposition(|m| m.role == Role::User) {
                        let m = s.messages[i].clone();
                        s.messages.truncate(i);
                        self.start_turn(m.content, m.attachments, ctx);
                    }
                }
                Action::Command(c) => {
                    if !self.run_command(&c, ctx) {
                        self.toast(format!("Bilinmeyen komut: {c}"), ToastKind::Error);
                    }
                }
                Action::OpenSettings(sec) => {
                    if let Some(s) = sec {
                        self.settings_ui.section = s;
                    }
                    self.settings_ui.opened_at = self.now;
                    self.overlay = Overlay::Settings;
                }
                Action::OpenPalette => {
                    self.palette.open_with("");
                    self.overlay = Overlay::Palette;
                }
                Action::CloseOverlay => {
                    if self.overlay == Overlay::Settings {
                        config::save_settings(&self.settings);
                    }
                    self.overlay = Overlay::None;
                    self.composer.focus = true;
                }
                Action::ToggleRail => {
                    self.settings.show_rail = !self.settings.show_rail;
                    config::save_settings(&self.settings);
                }
                Action::ToggleDesk => {
                    self.settings.show_desk = !self.settings.show_desk;
                    config::save_settings(&self.settings);
                }
                Action::DeskTab(t) => {
                    self.desk.tab = t;
                    self.settings.show_desk = true;
                }
                Action::Toast(t, k) => self.toast(t, k),
                Action::RunConsole(cmd) => {
                    let Some(root) = self.workspace() else {
                        self.toast("Önce bir klasör seç", ToastKind::Error);
                        continue;
                    };
                    let id = self.desk.console_begin(&cmd);
                    let tx = self.ui_tx.clone();
                    let c = ctx.clone();
                    self.rt.spawn(async move {
                        use tokio::io::{AsyncBufReadExt, BufReader};
                        let mut command = agent::tools::shell_command(&cmd);
                        command.current_dir(&root).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped()).kill_on_drop(true);
                        let mut child = match command.spawn() {
                            Ok(ch) => ch,
                            Err(e) => {
                                let _ = tx.send(UiMsg::ConsoleChunk { id, chunk: format!("Başlatılamadı: {e}\n") });
                                let _ = tx.send(UiMsg::ConsoleDone { id, code: -1 });
                                c.request_repaint();
                                return;
                            }
                        };
                        let mut tasks = Vec::new();
                        if let Some(out) = child.stdout.take() {
                            let tx = tx.clone();
                            let c = c.clone();
                            tasks.push(tokio::spawn(async move {
                                let mut l = BufReader::new(out).lines();
                                while let Ok(Some(line)) = l.next_line().await {
                                    let _ = tx.send(UiMsg::ConsoleChunk { id, chunk: format!("{line}\n") });
                                    c.request_repaint();
                                }
                            }));
                        }
                        if let Some(err) = child.stderr.take() {
                            let tx = tx.clone();
                            let c = c.clone();
                            tasks.push(tokio::spawn(async move {
                                let mut l = BufReader::new(err).lines();
                                while let Ok(Some(line)) = l.next_line().await {
                                    let _ = tx.send(UiMsg::ConsoleChunk { id, chunk: format!("{line}\n") });
                                    c.request_repaint();
                                }
                            }));
                        }
                        let code = match tokio::time::timeout(std::time::Duration::from_secs(1800), child.wait()).await {
                            Ok(Ok(s)) => s.code().unwrap_or(-1),
                            _ => {
                                let _ = child.kill().await;
                                -1
                            }
                        };
                        for t in tasks {
                            let _ = t.await;
                        }
                        let _ = tx.send(UiMsg::ConsoleDone { id, code });
                        c.request_repaint();
                    });
                }
                Action::RevealInExplorer(p) => {
                    let target = if p.is_dir() { p } else { p.parent().map(|x| x.to_path_buf()).unwrap_or(p) };
                    let _ = open::that_detached(target);
                }
                Action::ReloadMcp => {
                    self.reload_mcp(ctx);
                    self.toast("MCP sunucuları yeniden bağlanıyor", ToastKind::Info);
                }
                Action::RefreshWorkspace => {
                    self.workspace_changed(ctx);
                    self.toast("Klasör yenilendi", ToastKind::Info);
                }
                Action::FetchModels(pid) => self.fetch_models(pid, false, ctx),
                Action::TestProvider(pid) => self.fetch_models(pid, true, ctx),
                Action::SaveSettings => {
                    config::save_settings(&self.settings);
                    ctx.set_zoom_factor(self.settings.ui_scale.clamp(0.75, 1.6));
                }
                Action::Summarize => {
                    self.summarize(ctx);
                }
                Action::ExportMarkdown => self.export_markdown(),
            }
        }
    }

    fn fetch_models(&mut self, pid: String, test: bool, ctx: &egui::Context) {
        let Some(p) = self.settings.providers.iter().find(|p| p.id == pid).cloned() else { return };
        self.models_loading = Some(pid.clone());
        let tx = self.ui_tx.clone();
        let c = ctx.clone();
        let key = p.key();
        self.rt.spawn(async move {
            let result = agent::provider::fetch_models(&p.base_url, &key).await.map_err(|e| e.to_string());
            let _ = tx.send(UiMsg::Models { provider: pid, result, test });
            c.request_repaint();
        });
    }

    fn summarize(&mut self, ctx: &egui::Context) {
        if self.busy_here() || self.summarizing {
            self.toast("Şu an özetlenemez", ToastKind::Info);
            return;
        }
        let s = self.session().clone();
        if s.messages.len() < 4 {
            self.toast("Özetlenecek kadar uzun değil", ToastKind::Info);
            return;
        }
        let Some(p) = self.settings.provider().cloned() else { return };
        let model = self.settings.model();
        self.summarizing = true;
        let tx = self.ui_tx.clone();
        let c = ctx.clone();
        let key = p.key();
        let upto = s.messages.len();
        self.toast("Konuşma özetleniyor…", ToastKind::Info);
        self.rt.spawn(async move {
            let result = agent::summarize(p.base_url.clone(), key, model, s.messages.clone()).await.map_err(|e| e.to_string());
            let _ = tx.send(UiMsg::Summary { session: s.id, upto, result });
            c.request_repaint();
        });
    }

    // ── Kısayollar ────────────────────────────────────────────────────────

    fn shortcuts(&mut self, ctx: &egui::Context) {
        // Boş yazı alanı odaktayken onay tuşları (Y/A/N/Enter) yine çalışır
        let composer_id = Id::unique("composer").with("edit");
        let typing = ctx.memory(|m| m.focused()).map(|f| !(f == composer_id && self.composer.text.is_empty())).unwrap_or(false);
        ctx.input_mut(|i| {
            if i.consume_key(Modifiers::COMMAND, Key::K) {
                self.actions.push(if self.overlay == Overlay::Palette { Action::CloseOverlay } else { Action::OpenPalette });
            }
            if i.consume_key(Modifiers::COMMAND, Key::N) {
                self.actions.push(Action::NewSession);
            }
            if i.consume_key(Modifiers::COMMAND, Key::B) {
                self.actions.push(Action::ToggleRail);
            }
            if i.consume_key(Modifiers::COMMAND, Key::J) {
                self.actions.push(Action::ToggleDesk);
            }
            if i.consume_key(Modifiers::COMMAND, Key::Comma) {
                self.actions.push(Action::OpenSettings(None));
            }
            if i.consume_key(Modifiers::COMMAND, Key::O) {
                self.actions.push(Action::PickFolder);
            }
            if i.consume_key(Modifiers::SHIFT, Key::Tab) {
                self.actions.push(Action::SetMode(self.settings.mode.next()));
            }
            if i.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::C) {
                self.actions.push(Action::Command("/kopyala".into()));
            }
            if i.consume_key(Modifiers::NONE, Key::Escape) {
                if self.overlay != Overlay::None {
                    self.actions.push(Action::CloseOverlay);
                } else if self.approval.is_some() {
                    self.actions.push(Action::Approve(Approval::Deny));
                } else if self.busy() {
                    self.actions.push(Action::Stop);
                }
            }
            // Onay kartı klavyeden: Y / Enter = bir kez, A = hep, N = reddet
            if self.approval.is_some() && self.overlay == Overlay::None && !typing {
                let choice = if i.consume_key(Modifiers::NONE, Key::Y) || i.consume_key(Modifiers::NONE, Key::Enter) {
                    Some(Approval::Once)
                } else if i.consume_key(Modifiers::NONE, Key::A) {
                    Some(Approval::Always)
                } else if i.consume_key(Modifiers::NONE, Key::N) {
                    Some(Approval::Deny)
                } else {
                    None
                };
                if let Some(c) = choice {
                    // Tuşun harfi yazı alanına düşmesin
                    i.events.retain(|e| !matches!(e, egui::Event::Text(_)));
                    self.actions.push(Action::Approve(c));
                }
            }
        });
        // Dosya sürükle-bırak
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).collect());
        for p in dropped {
            if p.is_dir() && self.session().is_empty() {
                self.actions.push(Action::SetWorkspace(p));
            } else {
                self.actions.push(Action::AttachPath(p));
            }
        }
    }

    pub fn save_all(&mut self) {
        for s in &self.sessions {
            config::save_session(s);
        }
        config::save_settings(&self.settings);
        self.dirty = false;
    }
}

pub const HELP: &str = "**Kısayollar**\n\
- `Enter` gönder, `Shift+Enter` yeni satır, meşgulken `Enter` sıraya alır\n\
- `Esc` yanıtı durdurur ya da açık pencereyi kapatır\n\
- `Shift+Tab` onay modunu değiştirir (Plan, Sor, Düzenle, Serbest)\n\
- `Ctrl+K` komut paleti, `Ctrl+N` yeni iz, `Ctrl+O` klasör seç\n\
- `Ctrl+B` sol iz listesi, `Ctrl+J` sağ masa, `Ctrl+,` ayarlar\n\
- Onay kartında `Y` bir kez, `A` hep, `N` reddet\n\
- `/` komutlar, `@` dosya ekler; dosyaları pencereye sürükleyip bırakabilirsin";

impl eframe::App for App {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.now = ctx.input(|i| i.time);
        self.dt = ctx.input(|i| i.stable_dt).min(0.1);
        self.focused_window = ctx.input(|i| i.viewport().focused.unwrap_or(true));
        self.drain_events(ctx);
        self.drain_ui(ctx);
        self.toasts.retain(|t| self.now - t.born < t.ttl + 0.4);
        if self.dirty && self.now - self.last_save > 2.5 {
            let cur = self.cur.clone();
            if let Some(s) = self.sessions.iter().find(|s| s.id == cur) {
                config::save_session(s);
            }
            if let Some(l) = &self.live
                && l.session != cur
                && let Some(s) = self.sessions.iter().find(|s| s.id == l.session)
            {
                config::save_session(s);
            }
            self.last_save = self.now;
            self.dirty = false;
        }
        if self.busy() || !self.toasts.is_empty() || self.summarizing || self.desk.console_running() {
            ctx.request_repaint_after_secs(1.0 / 60.0);
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.shortcuts(&ctx);
        crate::ui::shell::draw(self, ui);
        self.apply_actions(&ctx);
    }

    fn save(&mut self, _storage: &mut dyn eframe::Storage) {
        self.save_all();
    }

    fn on_exit(&mut self) {
        if let Some(l) = self.live.take() {
            l.abort.abort();
        }
        self.save_all();
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        let c = theme::INK0;
        [c.r() as f32 / 255.0, c.g() as f32 / 255.0, c.b() as f32 / 255.0, 1.0]
    }
}
