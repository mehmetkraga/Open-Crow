//! Masa: sağdaki çalışma yüzeyi. Dosya ağacı, görüntüleyici, değişiklikler, görevler, konsol.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use egui::{Align2, Color32, CornerRadius, CursorIcon, Id, Key, Margin, Rect, ScrollArea, Sense, Stroke, StrokeKind, Ui, UiBuilder, pos2, vec2};

use super::filetypes::{self, Cat};
use super::highlight::{self, Tok};
use super::widgets::{self, Tone};
use crate::app::{Action, App};
use crate::model::Role;
use crate::theme::{self, Icon};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Tab {
    #[default]
    Files,
    View,
    Changes,
    Tasks,
    Console,
}

impl Tab {
    const ALL: [Tab; 5] = [Tab::Files, Tab::View, Tab::Changes, Tab::Tasks, Tab::Console];
    fn label(self) -> &'static str {
        match self {
            Tab::Files => "Dosyalar",
            Tab::View => "Görüntü",
            Tab::Changes => "Değişiklikler",
            Tab::Tasks => "Görevler",
            Tab::Console => "Konsol",
        }
    }
    fn icon(self) -> Icon {
        match self {
            Tab::Files => Icon::Folder,
            Tab::View => Icon::Eye,
            Tab::Changes => Icon::Diff,
            Tab::Tasks => Icon::ListTodo,
            Tab::Console => Icon::Terminal,
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
enum ViewKind {
    Text,
    Image,
    Binary,
    Missing,
}

struct Viewer {
    path: PathBuf,
    name: String,
    kind: ViewKind,
    text: Arc<String>,
    starts: Arc<Vec<usize>>,
    spans: Arc<Vec<Vec<(usize, usize, Tok)>>>,
    lang: String,
    size: u64,
    max_cols: usize,
    preview: bool,
    show_diff: bool,
    truncated: bool,
}

struct ConsoleRun {
    id: usize,
    cmd: String,
    output: String,
    code: Option<i32>,
    started: std::time::Instant,
    elapsed: Option<f32>,
}

#[derive(Default)]
pub struct Desk {
    pub tab: Tab,
    root: Option<PathBuf>,
    open_dirs: HashSet<PathBuf>,
    children: HashMap<PathBuf, Arc<Vec<(String, bool)>>>,
    filter: String,
    viewer: Option<Viewer>,
    recent_views: Vec<PathBuf>,
    console: Vec<ConsoleRun>,
    console_input: String,
    console_history: Vec<String>,
    console_hist_pos: Option<usize>,
    next_id: usize,
    changed: HashMap<PathBuf, std::time::Instant>,
    disk: HashMap<PathBuf, Option<Arc<String>>>,
    open_change: Option<(usize, String)>,
}

const MAX_VIEW_BYTES: usize = 4 * 1024 * 1024;

impl Desk {
    pub fn reset(&mut self, root: Option<PathBuf>) {
        if self.root == root {
            self.refresh_tree();
            return;
        }
        self.root = root;
        self.open_dirs.clear();
        self.children.clear();
        self.filter.clear();
        self.viewer = None;
        self.recent_views.clear();
        self.changed.clear();
        self.disk.clear();
        self.open_change = None;
        if self.tab == Tab::View {
            self.tab = Tab::Files;
        }
    }

    pub fn refresh_tree(&mut self) {
        self.children.clear();
        self.disk.clear();
    }

    pub fn file_changed(&mut self, path: &Path) {
        self.changed.insert(path.to_path_buf(), std::time::Instant::now());
        self.disk.remove(path);
        // Yeni klasörde oluşan dosya üst dizinlerde de görünsün: tüm ataları tazele
        for a in path.ancestors().skip(1) {
            self.children.remove(a);
        }
        if let Some(v) = &self.viewer
            && same_path(&v.path, path)
        {
            let keep_preview = v.preview;
            let keep_diff = v.show_diff;
            self.viewer = Some(load_viewer(path));
            if let Some(v) = self.viewer.as_mut() {
                v.preview = keep_preview;
                v.show_diff = keep_diff;
            }
        }
    }

    pub fn open_file(&mut self, path: &Path) {
        let path = match (&self.root, path.is_absolute()) {
            (Some(r), false) => r.join(path),
            _ => path.to_path_buf(),
        };
        if path.is_dir() {
            self.open_dirs.insert(path.clone());
            let mut p = path.parent();
            while let Some(x) = p {
                self.open_dirs.insert(x.to_path_buf());
                p = x.parent();
            }
            self.tab = Tab::Files;
            return;
        }
        self.viewer = Some(load_viewer(&path));
        self.recent_views.retain(|p| !same_path(p, &path));
        self.recent_views.insert(0, path.clone());
        self.recent_views.truncate(8);
        // Ağaçta görünür olsun
        let mut p = path.parent();
        while let Some(x) = p {
            self.open_dirs.insert(x.to_path_buf());
            p = x.parent();
        }
        self.tab = Tab::View;
    }

    pub fn console_begin(&mut self, cmd: &str) -> usize {
        self.next_id += 1;
        self.console.push(ConsoleRun { id: self.next_id, cmd: cmd.to_string(), output: String::new(), code: None, started: std::time::Instant::now(), elapsed: None });
        if self.console.len() > 30 {
            self.console.remove(0);
        }
        self.tab = Tab::Console;
        self.next_id
    }

    pub fn console_chunk(&mut self, id: usize, chunk: &str) {
        if let Some(r) = self.console.iter_mut().find(|r| r.id == id)
            && r.output.len() < 600_000
        {
            r.output.push_str(chunk);
        }
    }

    pub fn console_done(&mut self, id: usize, code: i32) {
        if let Some(r) = self.console.iter_mut().find(|r| r.id == id) {
            r.code = Some(code);
            r.elapsed = Some(r.started.elapsed().as_secs_f32());
        }
    }

    pub fn console_running(&self) -> bool {
        self.console.iter().any(|r| r.code.is_none())
    }

    fn list_dir(&mut self, dir: &Path) -> Arc<Vec<(String, bool)>> {
        if let Some(c) = self.children.get(dir) {
            return c.clone();
        }
        let mut out: Vec<(String, bool)> = Vec::new();
        if let Ok(rd) = std::fs::read_dir(dir) {
            for e in rd.flatten() {
                let name = e.file_name().to_string_lossy().to_string();
                if crate::agent::workspace::is_noise(&name) || name == ".git" {
                    continue;
                }
                let is_dir = e.file_type().map(|t| t.is_dir()).unwrap_or(false);
                out.push((name, is_dir));
            }
        }
        out.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.to_lowercase().cmp(&b.0.to_lowercase())));
        let arc = Arc::new(out);
        self.children.insert(dir.to_path_buf(), arc.clone());
        arc
    }

    fn disk_text(&mut self, path: &Path) -> Option<Arc<String>> {
        if let Some(v) = self.disk.get(path) {
            return v.clone();
        }
        let v = std::fs::read(path).ok().filter(|b| b.len() <= MAX_VIEW_BYTES).map(|b| Arc::new(String::from_utf8_lossy(&b).to_string()));
        self.disk.insert(path.to_path_buf(), v.clone());
        v
    }

    fn recently_changed(&self, p: &Path) -> f32 {
        self.changed.get(p).map(|t| (1.0 - t.elapsed().as_secs_f32() / 20.0).max(0.0)).unwrap_or(0.0)
    }
}

fn same_path(a: &Path, b: &Path) -> bool {
    a.to_string_lossy().to_lowercase().replace('\\', "/") == b.to_string_lossy().to_lowercase().replace('\\', "/")
}

fn load_viewer(path: &Path) -> Viewer {
    let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let ext = filetypes::ext_of(&name);
    let mut v = Viewer {
        path: path.to_path_buf(),
        name: name.clone(),
        kind: ViewKind::Missing,
        text: Arc::new(String::new()),
        starts: Arc::new(vec![0]),
        spans: Arc::new(Vec::new()),
        lang: ext.clone(),
        size: 0,
        max_cols: 0,
        preview: ext == "md" || ext == "markdown",
        show_diff: false,
        truncated: false,
    };
    let Ok(meta) = std::fs::metadata(path) else { return v };
    v.size = meta.len();
    if filetypes::is_image(&name) {
        v.kind = ViewKind::Image;
        return v;
    }
    let Ok(mut bytes) = std::fs::read(path) else { return v };
    if bytes.iter().take(8000).any(|b| *b == 0) {
        v.kind = ViewKind::Binary;
        return v;
    }
    if bytes.len() > MAX_VIEW_BYTES {
        bytes.truncate(MAX_VIEW_BYTES);
        v.truncated = true;
    }
    let text = String::from_utf8_lossy(&bytes).replace("\r\n", "\n").replace('\t', "    ");
    let mut starts = vec![0usize];
    let mut max_cols = 0;
    let mut last = 0;
    for (i, b) in text.bytes().enumerate() {
        if b == b'\n' {
            max_cols = max_cols.max(text[last..i].chars().count());
            starts.push(i + 1);
            last = i + 1;
        }
    }
    max_cols = max_cols.max(text[last..].chars().count());
    let lang = if ext.is_empty() { name.to_lowercase() } else { ext };
    v.spans = Arc::new(if text.len() < 1_500_000 { highlight::highlight_lines(&text, &lang) } else { Vec::new() });
    v.lang = lang;
    v.starts = Arc::new(starts);
    v.max_cols = max_cols.min(2000);
    v.text = Arc::new(text);
    v.kind = ViewKind::Text;
    v
}

// ── Çizim ─────────────────────────────────────────────────────────────────

pub fn draw(app: &mut App, ui: &mut Ui, rect: Rect) {
    let p = ui.painter().clone();
    p.rect_filled(rect, CornerRadius::ZERO, theme::INK1);
    p.vline(rect.min.x, rect.y_range(), Stroke::new(1.0, theme::line()));

    let tabs_r = Rect::from_min_size(rect.min + vec2(10.0, 8.0), vec2(rect.width() - 20.0, 34.0));
    tab_bar(app, ui, tabs_r);
    let body = Rect::from_min_max(pos2(rect.min.x + 1.0, tabs_r.max.y + 6.0), rect.max);
    p.hline(body.x_range(), body.min.y - 0.5, Stroke::new(1.0, theme::line()));

    // Sekme geçişi: içerik hafifçe kayarak belirir
    let tab_idx = Tab::ALL.iter().position(|t| *t == app.desk.tab).unwrap_or(0) as f32;
    let id = Id::unique("desk-tab-anim");
    let prev: f32 = ui.ctx().data(|d| d.get_temp(id)).unwrap_or(tab_idx);
    let since: f64 = ui.ctx().data(|d| d.get_temp(id.with("t"))).unwrap_or(-10.0);
    let (dir, since) = if (prev - tab_idx).abs() > 0.1 {
        ui.ctx().data_mut(|d| {
            d.insert_temp(id, tab_idx);
            d.insert_temp(id.with("t"), app.now);
            d.insert_temp(id.with("d"), (tab_idx - prev).signum());
        });
        ((tab_idx - prev).signum(), app.now)
    } else {
        (ui.ctx().data(|d| d.get_temp::<f32>(id.with("d"))).unwrap_or(0.0), since)
    };
    let t = (((app.now - since) / 0.22) as f32).clamp(0.0, 1.0);
    let t = if app.motion() == 0.0 { 1.0 } else { theme::ease_out(t) };
    if t < 1.0 {
        ui.ctx().request_repaint();
    }
    let offset = (1.0 - t) * 18.0 * dir * app.motion();
    let inner = body.translate(vec2(offset, 0.0));

    let mut child = ui.new_child(UiBuilder::new().id_salt(("desk-body", app.desk.tab as u8)).max_rect(inner.shrink2(vec2(12.0, 10.0))));
    child.set_clip_rect(body);
    child.multiply_opacity(t.max(0.0).powf(0.7));
    match app.desk.tab {
        Tab::Files => files(app, &mut child),
        Tab::View => viewer(app, &mut child),
        Tab::Changes => changes(app, &mut child),
        Tab::Tasks => tasks(app, &mut child),
        Tab::Console => console(app, &mut child),
    }
}

fn tab_bar(app: &mut App, ui: &mut Ui, r: Rect) {
    let ctx = ui.ctx().clone();
    let font = theme::strong(12.0);
    let changes = app.session().all_changes().len();
    let todos = &app.session().todos;
    let todo_badge = if todos.is_empty() { String::new() } else { format!("{}/{}", todos.iter().filter(|t| t.status == "completed").count(), todos.len()) };
    let running = app.desk.console_running();
    // Dar masada yalnız etkin sekme yazılı
    let full_w: f32 = Tab::ALL.iter().map(|t| theme::text_width(&ctx, t.label(), font.clone()) + 40.0).sum();
    let compact = full_w > r.width();
    let mut widths = Vec::new();
    for t in Tab::ALL {
        let show_label = !compact || t == app.desk.tab;
        let lw = if show_label { theme::text_width(&ctx, t.label(), font.clone()) + 8.0 } else { 0.0 };
        let badge = match t {
            Tab::Changes if changes > 0 => 22.0,
            Tab::Tasks if !todo_badge.is_empty() => theme::text_width(&ctx, &todo_badge, theme::mono(10.0)) + 12.0,
            _ => 0.0,
        };
        widths.push(30.0 + lw + badge);
    }
    let mut x = r.min.x;
    let p = ui.painter();
    let mut sel_rect = r;
    let mut rects = Vec::new();
    for (i, t) in Tab::ALL.iter().enumerate() {
        let w = widths[i];
        let tr = Rect::from_min_size(pos2(x, r.min.y), vec2(w, r.height()));
        if *t == app.desk.tab {
            sel_rect = tr;
        }
        rects.push(tr);
        x += w + 2.0;
    }
    let id = Id::unique("desk-tabs");
    let ax = ctx.animate_value_with_time(id.with("x"), sel_rect.min.x - r.min.x, 0.2) + r.min.x;
    let aw = ctx.animate_value_with_time(id.with("w"), sel_rect.width(), 0.2);
    let sel = Rect::from_min_size(pos2(ax, r.min.y), vec2(aw, r.height()));
    p.rect_filled(sel, CornerRadius::same(theme::R_SM + 1), theme::INK3);
    p.rect_stroke(sel, CornerRadius::same(theme::R_SM + 1), Stroke::new(1.0, theme::line_strong()), StrokeKind::Inside);
    for (i, t) in Tab::ALL.iter().enumerate() {
        let tr = rects[i];
        let resp = ui.interact(tr, id.with(i), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        let resp = if compact && *t != app.desk.tab { resp.on_hover_text(t.label()) } else { resp };
        let active = *t == app.desk.tab;
        let h = ctx.animate_bool_with_time(id.with(("h", i)), resp.hovered(), 0.12);
        let c = if active { theme::BONE } else { theme::mix(theme::MUTED, theme::TEXT, h) };
        theme::icon(p, Rect::from_center_size(pos2(tr.min.x + 16.0, tr.center().y), vec2(14.0, 14.0)), t.icon(), c);
        let mut tx = tr.min.x + 30.0;
        if !compact || active {
            p.text(pos2(tx, tr.center().y), Align2::LEFT_CENTER, t.label(), font.clone(), c);
            tx += theme::text_width(&ctx, t.label(), font.clone()) + 8.0;
        }
        match t {
            Tab::Changes if changes > 0 => {
                let b = Rect::from_center_size(pos2(tx + 7.0, tr.center().y), vec2(18.0, 16.0));
                p.rect_filled(b, CornerRadius::same(8), theme::INK4);
                p.text(b.center(), Align2::CENTER_CENTER, changes.min(99).to_string(), theme::mono(10.0), theme::BONE);
            }
            Tab::Tasks if !todo_badge.is_empty() => {
                p.text(pos2(tx, tr.center().y), Align2::LEFT_CENTER, &todo_badge, theme::mono(10.0), theme::MUTED);
            }
            Tab::Console if running => {
                p.circle_filled(pos2(tr.max.x - 8.0, tr.min.y + 9.0), 3.0, theme::sheen(app.now as f32 * 0.2));
            }
            _ => {}
        }
        if resp.clicked() {
            app.actions.push(Action::DeskTab(*t));
        }
    }
}

fn empty_state(ui: &mut Ui, icon: Icon, title: &str, text: &str) {
    let avail = ui.available_rect_before_wrap();
    let c = pos2(avail.center().x, avail.min.y + (avail.height() * 0.32).clamp(80.0, 220.0));
    let p = ui.painter();
    p.circle_stroke(c, 26.0, Stroke::new(1.0, theme::line_strong()));
    p.circle_stroke(c, 38.0, Stroke::new(1.0, theme::line()));
    theme::icon(p, Rect::from_center_size(c, vec2(20.0, 20.0)), icon, theme::MUTED);
    p.text(c + vec2(0.0, 60.0), Align2::CENTER_CENTER, title, theme::strong(13.5), theme::TEXT);
    let w = (avail.width() - 40.0).min(300.0);
    let galley = ui.fonts_mut(|f| {
        let mut job = egui::text::LayoutJob::simple(text.to_owned(), theme::body(12.0), theme::MUTED, w);
        job.halign = egui::Align::Center;
        f.layout_job(job)
    });
    p.galley(c + vec2(0.0, 80.0), galley, theme::MUTED);
}

// ── Dosyalar ─────────────────────────────────────────────────────────────

struct Row {
    path: PathBuf,
    name: String,
    dir: bool,
    depth: usize,
    open: bool,
}

fn files(app: &mut App, ui: &mut Ui) {
    let Some(root) = app.desk.root.clone() else {
        empty_state(ui, Icon::FolderOpen, "Klasör seçilmedi", "Bir çalışma klasörü seçince dosyalar burada görünür.");
        let r = ui.available_rect_before_wrap();
        let br = Rect::from_center_size(pos2(r.center().x, r.min.y + (r.height() * 0.32).clamp(80.0, 220.0) + 130.0), vec2(130.0, 32.0));
        ui.scope_builder(UiBuilder::new().max_rect(br), |ui| {
            if widgets::button_ex(ui, "Klasör seç", Tone::Secondary, Some(Icon::FolderOpen), 32.0).clicked() {
                app.actions.push(Action::PickFolder);
            }
        });
        return;
    };
    let w = ui.available_width();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let resp = widgets::field(ui, &mut app.desk.filter, "Dosya ara", w - 40.0, false);
        if resp.has_focus() && ui.input(|i| i.key_pressed(Key::Escape)) {
            app.desk.filter.clear();
        }
        if widgets::icon_button(ui, 30.0, Icon::Refresh, "Yenile", false).clicked() {
            app.actions.push(Action::RefreshWorkspace);
        }
    });
    ui.add_space(8.0);

    let q = app.desk.filter.trim().to_lowercase();
    if !q.is_empty() {
        let mut hits: Vec<(i32, &String)> = app
            .file_index
            .iter()
            .filter_map(|f| {
                let l = f.to_lowercase();
                l.find(&q).map(|pos| {
                    let fname = l.rsplit('/').next().unwrap_or(&l);
                    let bonus = if fname.starts_with(&q) { 500 } else if fname.contains(&q) { 300 } else { 0 };
                    (bonus - pos as i32 - l.len() as i32 / 3, f)
                })
            })
            .collect();
        hits.sort_by(|a, b| b.0.cmp(&a.0));
        let hits: Vec<String> = hits.into_iter().take(400).map(|(_, f)| f.clone()).collect();
        if hits.is_empty() {
            ui.label(egui::RichText::new("Eşleşen dosya yok").font(theme::body(12.0)).color(theme::FAINT));
            return;
        }
        ScrollArea::vertical().id_salt("desk-search").auto_shrink([false, false]).show_rows(ui, 28.0, hits.len(), |ui, range| {
            for f in &hits[range] {
                let path = root.join(f);
                let name = f.rsplit('/').next().unwrap_or(f).to_string();
                let row = Row { path, name, dir: false, depth: 0, open: false };
                file_row(app, ui, &row, Some(f.as_str()), w);
            }
        });
        return;
    }

    // Ağaç: açık klasörler düz listeye açılır
    let mut rows: Vec<Row> = Vec::new();
    let mut stack: Vec<(PathBuf, usize)> = vec![(root.clone(), 0)];
    // Kök listesi önce; derinlemesine sıra için elle yürü
    fn walk(desk: &mut Desk, dir: &Path, depth: usize, rows: &mut Vec<Row>) {
        if rows.len() > 20_000 || depth > 40 {
            return;
        }
        let kids = desk.list_dir(dir);
        for (name, is_dir) in kids.iter() {
            let path = dir.join(name);
            let open = *is_dir && desk.open_dirs.contains(&path);
            rows.push(Row { path: path.clone(), name: name.clone(), dir: *is_dir, depth, open });
            if open {
                walk(desk, &path, depth + 1, rows);
            }
        }
    }
    stack.clear();
    walk(&mut app.desk, &root, 0, &mut rows);
    if rows.is_empty() {
        empty_state(ui, Icon::Folder, "Klasör boş", "Ajan dosya oluşturdukça burada görünecek.");
        return;
    }
    ScrollArea::vertical().id_salt("desk-tree").auto_shrink([false, false]).show_rows(ui, 28.0, rows.len(), |ui, range| {
        for row in &rows[range] {
            file_row(app, ui, row, None, w);
        }
    });
}

fn file_row(app: &mut App, ui: &mut Ui, row: &Row, rel: Option<&str>, w: f32) {
    let ctx = ui.ctx().clone();
    let (r, resp) = ui.allocate_exact_size(vec2(w, 28.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let h = ctx.animate_bool_with_time(Id::unique(("frow", &row.path)), resp.hovered(), 0.1);
    let viewing = app.desk.viewer.as_ref().map(|v| same_path(&v.path, &row.path)).unwrap_or(false);
    let p = ui.painter();
    if viewing {
        p.rect_filled(r, CornerRadius::same(7), theme::INK3);
        p.rect_filled(Rect::from_min_size(pos2(r.min.x, r.min.y + 7.0), vec2(2.0, 14.0)), CornerRadius::same(1), theme::BONE);
    } else if h > 0.0 {
        p.rect_filled(r, CornerRadius::same(7), theme::with_alpha(theme::INK3, h));
    }
    // Girinti çizgileri
    let indent = 14.0;
    for d in 0..row.depth {
        let x = r.min.x + 13.0 + d as f32 * indent;
        p.vline(x, r.y_range(), Stroke::new(1.0, theme::line()));
    }
    let x0 = r.min.x + 6.0 + row.depth as f32 * indent;
    if row.dir {
        let c = pos2(x0 + 7.0, r.center().y);
        let rot = ctx.animate_bool_with_time(Id::unique(("fchev", &row.path)), row.open, 0.15);
        let a = rot * std::f32::consts::FRAC_PI_2;
        let (s, co) = a.sin_cos();
        let pts = [vec2(-2.0, -3.5), vec2(2.0, 0.0), vec2(-2.0, 3.5)].map(|v| c + vec2(v.x * co - v.y * s, v.x * s + v.y * co));
        p.add(egui::Shape::line(pts.to_vec(), Stroke::new(1.3, theme::MUTED)));
    }
    let cat = if row.dir { Cat::Folder } else { filetypes::category(&row.name) };
    filetypes::badge(p, Rect::from_center_size(pos2(x0 + 24.0, r.center().y), vec2(15.0, 14.0)), &row.name, cat, if viewing { 1.0 } else { 0.55 + h * 0.45 });
    let font = if row.dir { theme::strong(12.5) } else { theme::body(12.5) };
    let name_x = x0 + 38.0;
    let changed = app.desk.recently_changed(&row.path);
    let avail = r.max.x - name_x - 12.0 - if changed > 0.0 { 12.0 } else { 0.0 };
    let label = theme::elide(&ctx, &row.name, &font, avail);
    let color = if viewing { theme::BONE } else if row.dir { theme::TEXT } else { theme::mix(theme::TEXT, theme::BONE, h) };
    p.text(pos2(name_x, r.center().y), Align2::LEFT_CENTER, &label, font.clone(), color);
    if let Some(rel) = rel {
        let lw = theme::text_width(&ctx, &label, font);
        let dir = rel.rsplit_once('/').map(|(d, _)| d).unwrap_or("");
        let mf = theme::body(11.0);
        let rest = r.max.x - name_x - lw - 22.0;
        if !dir.is_empty() && rest > 30.0 {
            p.text(pos2(name_x + lw + 8.0, r.center().y), Align2::LEFT_CENTER, theme::elide_path(&ctx, dir, &mf, rest), mf, theme::FAINT);
        }
    }
    if changed > 0.0 {
        p.circle_filled(pos2(r.max.x - 10.0, r.center().y), 3.0, theme::with_alpha(theme::WARN, 0.35 + changed * 0.65));
        ctx.request_repaint_after_secs(0.5);
    }
    if resp.clicked() {
        if row.dir {
            if row.open {
                app.desk.open_dirs.remove(&row.path);
            } else {
                app.desk.open_dirs.insert(row.path.clone());
            }
        } else {
            app.actions.push(Action::OpenFile(row.path.clone()));
        }
    }
    let rel_path = app.rel(&row.path);
    let path = row.path.clone();
    let is_dir = row.dir;
    resp.context_menu(|ui| {
        ui.set_min_width(190.0);
        if !is_dir && ui.button("Aç").clicked() {
            app.actions.push(Action::OpenFile(path.clone()));
            ui.close();
        }
        if ui.button("Sohbete ekle").clicked() {
            app.actions.push(Action::AttachPath(path.clone()));
            ui.close();
        }
        if ui.button("Yolu kopyala").clicked() {
            app.actions.push(Action::Copy(rel_path.clone()));
            ui.close();
        }
        if ui.button("Gezginde göster").clicked() {
            app.actions.push(Action::RevealInExplorer(path.clone()));
            ui.close();
        }
    });
}

// ── Görüntüleyici ────────────────────────────────────────────────────────

fn viewer(app: &mut App, ui: &mut Ui) {
    let Some(v) = app.desk.viewer.as_ref() else {
        empty_state(ui, Icon::Eye, "Açık dosya yok", "Dosya ağacından ya da sohbetteki bir dosya yolundan aç.");
        return;
    };
    let ctx = ui.ctx().clone();
    let w = ui.available_width();
    let path = v.path.clone();
    let name = v.name.clone();
    let kind = v.kind.clone();
    let size = v.size;
    let is_md = v.lang == "md" || v.lang == "markdown";
    let preview = v.preview;
    let show_diff = v.show_diff;
    let rel = app.rel(&path);
    let before = app.session().all_changes().into_iter().find(|(_, c)| same_path(Path::new(&c.path), &path)).map(|(_, c)| c.before.unwrap_or_default());

    // Başlık
    let (hr, _) = ui.allocate_exact_size(vec2(w, 44.0), Sense::hover());
    let p = ui.painter();
    filetypes::badge(p, Rect::from_center_size(pos2(hr.min.x + 12.0, hr.min.y + 14.0), vec2(18.0, 17.0)), &name, filetypes::category(&name), 1.0);
    let bw = 30.0;
    let mut buttons: Vec<(Icon, &str, u8)> = Vec::new();
    if is_md {
        buttons.push((if preview { Icon::Pencil } else { Icon::Book }, if preview { "Kaynağı göster" } else { "Önizleme" }, 1));
    }
    if before.is_some() && kind == ViewKind::Text {
        buttons.push((Icon::Diff, if show_diff { "Dosyayı göster" } else { "Bu oturumdaki farkı göster" }, 2));
    }
    buttons.push((Icon::Clip, "Sohbete ekle", 3));
    buttons.push((Icon::Copy, "İçeriği kopyala", 4));
    buttons.push((Icon::FolderOpen, "Gezginde göster", 5));
    buttons.push((Icon::Close, "Kapat", 6));
    let btn_w = buttons.len() as f32 * (bw + 2.0);
    let nf = theme::strong(13.5);
    p.text(pos2(hr.min.x + 28.0, hr.min.y + 14.0), Align2::LEFT_CENTER, theme::elide(&ctx, &name, &nf, w - btn_w - 40.0), nf, theme::BONE);
    let mf = theme::mono(10.5);
    let meta = format!("{} · {}", rel.rsplit_once('/').map(|(d, _)| d).unwrap_or("."), crate::agent::tools::human_size(size));
    p.text(pos2(hr.min.x + 28.0, hr.min.y + 33.0), Align2::LEFT_CENTER, theme::elide_path(&ctx, &meta, &mf, w - btn_w - 40.0), mf, theme::FAINT);
    let mut bx = hr.max.x - btn_w;
    for (icon, tip, code) in buttons {
        let r = Rect::from_min_size(pos2(bx, hr.min.y + 2.0), vec2(bw, bw));
        let active = (code == 1 && preview) || (code == 2 && show_diff);
        if widgets::icon_button_at(ui, r, Id::unique(("vbtn", code)), icon, tip, active).clicked() {
            match code {
                1 => {
                    if let Some(v) = app.desk.viewer.as_mut() {
                        v.preview = !v.preview;
                    }
                }
                2 => {
                    if let Some(v) = app.desk.viewer.as_mut() {
                        v.show_diff = !v.show_diff;
                    }
                }
                3 => app.actions.push(Action::AttachPath(path.clone())),
                4 => {
                    if let Some(v) = app.desk.viewer.as_ref() {
                        app.actions.push(Action::Copy(v.text.to_string()));
                    }
                }
                5 => app.actions.push(Action::RevealInExplorer(path.clone())),
                _ => {
                    app.desk.viewer = None;
                    app.desk.tab = Tab::Files;
                    return;
                }
            }
        }
        bx += bw + 2.0;
    }
    ui.add_space(6.0);

    // Son açılanlar şeridi
    let recents: Vec<PathBuf> = app.desk.recent_views.iter().filter(|p| !same_path(p, &path)).take(5).cloned().collect();
    if !recents.is_empty() {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            for rp in recents {
                let n = rp.file_name().map(|x| x.to_string_lossy().to_string()).unwrap_or_default();
                if widgets::chip(ui, &n, false).on_hover_text(app.rel(&rp)).clicked() {
                    app.actions.push(Action::OpenFile(rp.clone()));
                }
            }
        });
        ui.add_space(6.0);
    }

    let area = ui.available_rect_before_wrap();
    match kind {
        ViewKind::Missing => {
            empty_state(ui, Icon::File, "Dosya bulunamadı", "Silinmiş ya da taşınmış olabilir.");
        }
        ViewKind::Binary => {
            empty_state(ui, Icon::File, "İkili dosya", "Bu dosya metin değil, burada gösterilemez.");
        }
        ViewKind::Image => {
            let uri = format!("file://{}", path.to_string_lossy().replace('\\', "/"));
            egui::Frame::new().fill(checker_bg()).corner_radius(CornerRadius::same(theme::R_MD)).inner_margin(Margin::same(10)).show(ui, |ui| {
                ui.set_width(area.width() - 20.0);
                ui.set_min_height((area.height() - 20.0).max(120.0));
                ui.centered_and_justified(|ui| {
                    ui.add(egui::Image::from_uri(uri).max_size(vec2(area.width() - 20.0, area.height() - 20.0)).maintain_aspect_ratio(true).corner_radius(6));
                });
            });
        }
        ViewKind::Text => {
            if show_diff && let Some(b) = before {
                let cur = app.desk.viewer.as_ref().map(|v| v.text.clone()).unwrap_or_default();
                super::trace::diff_view(ui, &b.replace("\r\n", "\n"), &cur, &rel, area.width(), area.height() - 4.0, Id::unique(("vdiff", &path)));
            } else if preview && is_md {
                let text = app.desk.viewer.as_ref().map(|v| v.text.clone()).unwrap_or_default();
                let blocks = app.md.get(&text, app.now);
                let mut cx = super::markdown::Ctx { hl: &mut app.hl, now: app.now, size: 13.0, code_size: app.settings.code_size, color: theme::TEXT, copied: &mut app.copied };
                ScrollArea::vertical().id_salt(("mdprev", &path)).auto_shrink([false, false]).show(ui, |ui| {
                    ui.set_max_width(area.width() - 8.0);
                    super::markdown::render(ui, &blocks, &mut cx);
                    ui.add_space(20.0);
                });
            } else {
                code_view(app, ui, area);
            }
        }
    }
}

fn checker_bg() -> Color32 {
    Color32::from_rgb(0x0E, 0x0D, 0x0C)
}

fn code_view(app: &mut App, ui: &mut Ui, area: Rect) {
    let Some(v) = app.desk.viewer.as_ref() else { return };
    let text = v.text.clone();
    let starts = v.starts.clone();
    let spans = v.spans.clone();
    let max_cols = v.max_cols;
    let truncated = v.truncated;
    let path = v.path.clone();
    let ctx = ui.ctx().clone();
    let size = app.settings.code_size;
    let font = theme::mono(size);
    let row_h = (size * 1.6).round();
    let n = starts.len();
    let digits = n.to_string().len().max(2);
    let cw = theme::text_width(&ctx, "0", font.clone());
    let gutter = cw * digits as f32 + 22.0;
    let content_w = gutter + cw * max_cols as f32 + 30.0;

    egui::Frame::new().fill(theme::INK0).corner_radius(CornerRadius::same(theme::R_MD)).stroke(Stroke::new(1.0, theme::line())).inner_margin(Margin::symmetric(0, 6)).show(ui, |ui| {
        ui.set_width(area.width());
        ui.set_height((area.height() - 14.0 - if truncated { 18.0 } else { 0.0 }).max(80.0));
        ScrollArea::both().id_salt(("code", &path)).auto_shrink([false, false]).show_rows(ui, row_h, n, |ui, range| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for i in range {
                let s = starts[i];
                let e = if i + 1 < n { starts[i + 1].saturating_sub(1) } else { text.len() };
                let line = &text[s..e.max(s)];
                let (r, resp) = ui.allocate_exact_size(vec2(content_w.max(area.width()), row_h), Sense::hover());
                let p = ui.painter();
                if resp.hovered() {
                    p.rect_filled(r, CornerRadius::ZERO, theme::with_alpha(theme::INK2, 0.9));
                }
                p.text(pos2(r.min.x + gutter - 12.0, r.center().y), Align2::RIGHT_CENTER, (i + 1).to_string(), font.clone(), if resp.hovered() { theme::MUTED } else { theme::INK5 });
                let mut job = egui::text::LayoutJob::default();
                match spans.get(i) {
                    Some(sp) if !sp.is_empty() => {
                        let mut last = 0;
                        for (a, b, tok) in sp {
                            let (a, b) = ((*a).min(line.len()), (*b).min(line.len()));
                            if a > last && line.is_char_boundary(last) && line.is_char_boundary(a) {
                                job.append(&line[last..a], 0.0, egui::TextFormat { font_id: font.clone(), color: theme::TEXT, ..Default::default() });
                            }
                            if b > a && line.is_char_boundary(a) && line.is_char_boundary(b) {
                                job.append(&line[a..b], 0.0, egui::TextFormat { font_id: font.clone(), color: highlight::color(*tok), ..Default::default() });
                            }
                            last = b;
                        }
                        if last < line.len() && line.is_char_boundary(last) {
                            job.append(&line[last..], 0.0, egui::TextFormat { font_id: font.clone(), color: theme::TEXT, ..Default::default() });
                        }
                    }
                    _ => job.append(line, 0.0, egui::TextFormat { font_id: font.clone(), color: theme::TEXT, ..Default::default() }),
                }
                let galley = ui.fonts_mut(|f| f.layout_job(job));
                p.galley(pos2(r.min.x + gutter, r.center().y - galley.size().y / 2.0), galley, theme::TEXT);
            }
        });
    });
    if truncated {
        ui.label(egui::RichText::new("Dosya büyük; ilk 4 MB gösteriliyor").font(theme::body(11.0)).color(theme::FAINT));
    }
}

// ── Değişiklikler ────────────────────────────────────────────────────────

fn changes(app: &mut App, ui: &mut Ui) {
    // Tur → (yol, önceki içerik) ; aynı turda aynı dosya bir kez, ilk "önce" değeriyle
    let mut turns: Vec<(usize, Vec<(String, Option<String>)>)> = Vec::new();
    {
        let s = app.session();
        let mut t = 0;
        for m in &s.messages {
            if m.role == Role::User {
                t += 1;
            }
            if let Some(cp) = &m.checkpoint {
                if turns.last().map(|(n, _)| *n != t).unwrap_or(true) {
                    turns.push((t, Vec::new()));
                }
                let list = &mut turns.last_mut().unwrap().1;
                if !list.iter().any(|(p, _)| p == &cp.path) {
                    list.push((cp.path.clone(), cp.before.clone()));
                }
            }
        }
    }
    if turns.is_empty() {
        empty_state(ui, Icon::Diff, "Henüz değişiklik yok", "Ajanın yazdığı ve düzenlediği dosyalar tur tur burada listelenir; her turu tek tıkla geri alabilirsin.");
        return;
    }
    let busy = app.busy_here();
    ScrollArea::vertical().id_salt("desk-changes").auto_shrink([false, false]).show(ui, |ui| {
        // Genişliği kaydırma alanının içinden al: dışarıdan alınan değer kırpılan kenarı aşıyordu
        let w = ui.available_width();
        for (turn, files) in turns.iter().rev() {
            // Tur başlığı
            let title = app
                .session()
                .messages
                .iter()
                .filter(|m| m.role == Role::User)
                .nth(turn.saturating_sub(1))
                .map(|m| m.content.lines().next().unwrap_or("").to_string())
                .unwrap_or_default();
            let (hr, _) = ui.allocate_exact_size(vec2(w, 30.0), Sense::hover());
            let p = ui.painter();
            p.text(pos2(hr.min.x + 2.0, hr.center().y), Align2::LEFT_CENTER, format!("{turn}. tur"), theme::strong(12.0), theme::BONE);
            let tf = theme::body(11.5);
            p.text(pos2(hr.min.x + 48.0, hr.center().y), Align2::LEFT_CENTER, theme::elide(&ui.ctx().clone(), &title, &tf, w - 150.0), tf, theme::FAINT);
            ui.scope_builder(UiBuilder::new().max_rect(Rect::from_min_size(pos2(hr.max.x - 86.0, hr.min.y + 2.0), vec2(86.0, 26.0))), |ui| {
                ui.add_enabled_ui(!busy, |ui| {
                    if widgets::button_ex(ui, "Geri al", Tone::Ghost, Some(Icon::Undo), 26.0).on_hover_text("Bu turdaki tüm dosyaları önceki hâline döndür").clicked() {
                        app.actions.push(Action::UndoTurn(*turn));
                    }
                });
            });
            for (path, before) in files {
                change_row(app, ui, *turn, path, before.as_deref(), w);
            }
            ui.add_space(10.0);
        }
    });
}

fn change_row(app: &mut App, ui: &mut Ui, turn: usize, path: &str, before: Option<&str>, w: f32) {
    let ctx = ui.ctx().clone();
    let pb = PathBuf::from(path);
    let cur = app.desk.disk_text(&pb);
    let before_s = before.unwrap_or("").replace("\r\n", "\n");
    let cur_s = cur.as_deref().map(|s| s.replace("\r\n", "\n"));
    let (add, del) = match &cur_s {
        Some(c) => {
            let d = similar::TextDiff::from_lines(&before_s, c);
            let mut a = 0;
            let mut r = 0;
            for ch in d.iter_all_changes() {
                match ch.tag() {
                    similar::ChangeTag::Insert => a += 1,
                    similar::ChangeTag::Delete => r += 1,
                    _ => {}
                }
            }
            (a, r)
        }
        None => (0, before_s.lines().count()),
    };
    let status = if before.is_none() {
        "yeni"
    } else if cur.is_none() {
        "silindi"
    } else {
        ""
    };
    let key = (turn, path.to_string());
    let open = app.desk.open_change.as_ref() == Some(&key);
    let (r, resp) = ui.allocate_exact_size(vec2(w, 32.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let h = ctx.animate_bool_with_time(Id::unique(("chg", turn, path)), resp.hovered() || open, 0.1);
    let p = ui.painter();
    p.rect_filled(r, CornerRadius::same(8), theme::with_alpha(theme::INK3, h));
    let name = pb.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    filetypes::badge(p, Rect::from_center_size(pos2(r.min.x + 14.0, r.center().y), vec2(15.0, 14.0)), &name, filetypes::category(&name), 0.8);
    let nf = theme::body(12.5);
    let rel = app.rel(&pb);
    let counts = format!("+{add} −{del}");
    let cf = theme::mono(11.0);
    let cwid = theme::text_width(&ctx, &counts, cf.clone());
    let sw = if status.is_empty() { 0.0 } else { theme::text_width(&ctx, status, theme::body(11.0)) + 12.0 };
    p.text(pos2(r.min.x + 30.0, r.center().y), Align2::LEFT_CENTER, theme::elide_path(&ctx, &rel, &nf, w - 60.0 - cwid - sw), nf, if cur.is_none() { theme::MUTED } else { theme::TEXT });
    let mut x = r.max.x - 10.0;
    // ekleme yeşil, silme pas
    let dels = format!("−{del}");
    let adds = format!("+{add}");
    let dw = theme::text_width(&ctx, &dels, cf.clone());
    p.text(pos2(x, r.center().y), Align2::RIGHT_CENTER, &dels, cf.clone(), theme::with_alpha(theme::ERR, if del > 0 { 0.95 } else { 0.35 }));
    x -= dw + 6.0;
    p.text(pos2(x, r.center().y), Align2::RIGHT_CENTER, &adds, cf.clone(), theme::with_alpha(theme::OK, if add > 0 { 0.95 } else { 0.35 }));
    x -= theme::text_width(&ctx, &adds, cf) + 8.0;
    if !status.is_empty() {
        p.text(pos2(x, r.center().y), Align2::RIGHT_CENTER, status, theme::body(11.0), if status == "yeni" { theme::OK } else { theme::ERR });
    }
    if resp.clicked() {
        app.desk.open_change = if open { None } else { Some(key) };
    }
    if resp.double_clicked() {
        app.actions.push(Action::OpenFile(pb.clone()));
    }
    resp.on_hover_text("Tıkla: farkı göster · Çift tıkla: dosyayı aç");
    if open {
        ui.add_space(4.0);
        let c = cur_s.unwrap_or_default();
        super::trace::diff_view(ui, &before_s, &c, &rel, w, 340.0, Id::unique(("chgdiff", turn, path)));
        ui.add_space(6.0);
    }
}

// ── Görevler ─────────────────────────────────────────────────────────────

fn tasks(app: &mut App, ui: &mut Ui) {
    let todos = app.session().todos.clone();
    let queue: Vec<String> = app.queue.iter().map(|(t, _)| t.clone()).collect();
    if todos.is_empty() && queue.is_empty() {
        empty_state(ui, Icon::ListTodo, "Görev listesi boş", "Ajan çok adımlı bir işe girişince planını burada adım adım işaretler.");
        return;
    }
    ScrollArea::vertical().id_salt("desk-tasks").auto_shrink([false, false]).show(ui, |ui| {
        if !todos.is_empty() {
            let done = todos.iter().filter(|t| t.status == "completed").count();
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("Plan").font(theme::display(15.0)).color(theme::BONE));
                ui.label(egui::RichText::new(format!("{done}/{} tamam", todos.len())).font(theme::body(12.0)).color(theme::MUTED));
            });
            ui.add_space(8.0);
            super::trace::todo_list(ui, &todos, app.now);
            ui.add_space(18.0);
        }
        if !queue.is_empty() {
            ui.label(egui::RichText::new("Sırada bekleyen mesajlar").font(theme::display(15.0)).color(theme::BONE));
            ui.add_space(6.0);
            let w = ui.available_width();
            let mut remove = None;
            for (i, q) in queue.iter().enumerate() {
                let (r, _) = ui.allocate_exact_size(vec2(w, 30.0), Sense::hover());
                let p = ui.painter();
                p.rect_filled(r, CornerRadius::same(8), theme::INK2);
                p.text(pos2(r.min.x + 10.0, r.center().y), Align2::LEFT_CENTER, format!("{}", i + 1), theme::mono(11.0), theme::FAINT);
                let f = theme::body(12.5);
                p.text(pos2(r.min.x + 28.0, r.center().y), Align2::LEFT_CENTER, theme::elide(&ui.ctx().clone(), q.lines().next().unwrap_or(""), &f, w - 70.0), f, theme::TEXT);
                if widgets::icon_button_at(ui, Rect::from_center_size(pos2(r.max.x - 16.0, r.center().y), vec2(22.0, 22.0)), Id::unique(("qrm", i)), Icon::Close, "Sıradan çıkar", false).clicked() {
                    remove = Some(i);
                }
                ui.add_space(4.0);
            }
            if let Some(i) = remove {
                app.queue.remove(i);
            }
        }
    });
}

// ── Konsol ───────────────────────────────────────────────────────────────

fn console(app: &mut App, ui: &mut Ui) {
    let w = ui.available_width();
    let area = ui.available_rect_before_wrap();
    let input_h = 40.0;
    let list_rect = Rect::from_min_max(area.min, pos2(area.max.x, area.max.y - input_h - 8.0));
    let input_rect = Rect::from_min_max(pos2(area.min.x, area.max.y - input_h), area.max);

    {
        let mut child = ui.new_child(UiBuilder::new().max_rect(list_rect));
        child.set_clip_rect(list_rect);
        if app.desk.console.is_empty() {
            empty_state(&mut child, Icon::Terminal, "Konsol", if app.desk.root.is_some() { "Çalışma klasöründe kendi komutlarını çalıştır. Ajanın komutları sohbette kendi kartlarında görünür." } else { "Komut çalıştırmak için önce bir klasör seç." });
        } else {
            ScrollArea::vertical().id_salt("desk-console").stick_to_bottom(true).auto_shrink([false, false]).show(&mut child, |ui| {
                for run in &app.desk.console {
                    console_run(ui, run, w, app.now);
                    ui.add_space(8.0);
                }
            });
        }
    }

    // Girdi
    let ctx = ui.ctx().clone();
    let id = Id::unique("console-input");
    let focused = ctx.memory(|m| m.focused()) == Some(id);
    let p = ui.painter();
    p.rect_filled(input_rect, CornerRadius::same(theme::R_MD), theme::INK0);
    p.rect_stroke(input_rect, CornerRadius::same(theme::R_MD), Stroke::new(1.0, if focused { theme::bone_a(90) } else { theme::line_strong() }), StrokeKind::Inside);
    p.text(pos2(input_rect.min.x + 14.0, input_rect.center().y), Align2::LEFT_CENTER, "›", theme::mono(14.0), if app.desk.console_running() { theme::sheen(app.now as f32 * 0.2) } else { theme::MUTED });
    let er = Rect::from_min_max(pos2(input_rect.min.x + 30.0, input_rect.min.y + 9.0), pos2(input_rect.max.x - 40.0, input_rect.max.y - 9.0));
    let mut submit = false;
    ui.scope_builder(UiBuilder::new().max_rect(er), |ui| {
        let resp = ui.add(
            egui::TextEdit::singleline(&mut app.desk.console_input)
                .id(id)
                .frame(egui::Frame::NONE)
                .hint_text(egui::RichText::new(if cfg!(windows) { "PowerShell komutu" } else { "Kabuk komutu" }).color(theme::FAINT))
                .font(theme::mono(12.5))
                .text_color(theme::BONE)
                .desired_width(er.width()),
        );
        if resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
            submit = true;
        }
        if resp.has_focus() {
            let (up, down) = ui.input_mut(|i| (i.consume_key(egui::Modifiers::NONE, Key::ArrowUp), i.consume_key(egui::Modifiers::NONE, Key::ArrowDown)));
            let hist = &app.desk.console_history;
            if up && !hist.is_empty() {
                let pos = app.desk.console_hist_pos.map(|p| p.saturating_sub(1)).unwrap_or(hist.len() - 1);
                app.desk.console_hist_pos = Some(pos);
                app.desk.console_input = hist[pos].clone();
            }
            if down && let Some(pos) = app.desk.console_hist_pos {
                if pos + 1 < hist.len() {
                    app.desk.console_hist_pos = Some(pos + 1);
                    app.desk.console_input = hist[pos + 1].clone();
                } else {
                    app.desk.console_hist_pos = None;
                    app.desk.console_input.clear();
                }
            }
        }
    });
    let clear_r = Rect::from_center_size(pos2(input_rect.max.x - 20.0, input_rect.center().y), vec2(26.0, 26.0));
    if widgets::icon_button_at(ui, clear_r, id.with("clear"), Icon::Trash, "Konsolu temizle", false).clicked() {
        app.desk.console.retain(|r| r.code.is_none());
    }
    if submit {
        let cmd = app.desk.console_input.trim().to_string();
        if !cmd.is_empty() {
            app.desk.console_history.retain(|c| c != &cmd);
            app.desk.console_history.push(cmd.clone());
            app.desk.console_hist_pos = None;
            app.desk.console_input.clear();
            app.actions.push(Action::RunConsole(cmd));
        }
        ctx.memory_mut(|m| m.request_focus(id));
    }
}

fn console_run(ui: &mut Ui, run: &ConsoleRun, w: f32, now: f64) {
    egui::Frame::new().fill(Color32::from_rgb(0x08, 0x07, 0x06)).corner_radius(CornerRadius::same(theme::R_MD)).stroke(Stroke::new(1.0, theme::line())).inner_margin(Margin::symmetric(12, 10)).show(ui, |ui| {
        ui.set_width(w - 24.0);
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new("›").font(theme::mono(12.5)).color(theme::MUTED));
            ui.label(egui::RichText::new(&run.cmd).font(theme::mono(12.0)).color(theme::BONE));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| match run.code {
                None => {
                    let (r, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                    theme::spinner(ui.painter(), r.center(), 5.0, now, 0.0);
                    ui.label(egui::RichText::new(format!("{:.0} sn", run.started.elapsed().as_secs_f32())).font(theme::mono(10.5)).color(theme::FAINT));
                }
                Some(c) => {
                    let t = run.elapsed.map(|e| widgets::fmt_duration((e * 1000.0) as u64)).unwrap_or_default();
                    ui.label(egui::RichText::new(format!("{t} · çıkış {c}")).font(theme::mono(10.5)).color(if c == 0 { theme::OK } else { theme::ERR }));
                }
            });
        });
        if !run.output.is_empty() {
            ui.add_space(6.0);
            let shown = if run.output.len() > 60_000 { &run.output[run.output.floor_char_boundary(run.output.len() - 60_000)..] } else { &run.output };
            let mut job = egui::text::LayoutJob::default();
            job.wrap.max_width = w - 30.0;
            for line in shown.lines() {
                let l = line.to_lowercase();
                let c = if l.contains("error") || l.contains("hata") || l.contains("failed") {
                    theme::with_alpha(theme::ERR, 0.92)
                } else if l.contains("warn") || l.contains("uyarı") {
                    theme::with_alpha(theme::WARN, 0.92)
                } else {
                    Color32::from_rgb(0xC4, 0xBC, 0xAD)
                };
                job.append(line, 0.0, egui::TextFormat { font_id: theme::mono(11.5), color: c, ..Default::default() });
                job.append("\n", 0.0, egui::TextFormat { font_id: theme::mono(11.5), color: c, ..Default::default() });
            }
            ui.add(egui::Label::new(job).selectable(true));
        }
    });
}
