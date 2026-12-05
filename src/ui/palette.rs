//! Komut paleti (Ctrl+K): komutlar, izler, dosyalar ve modeller tek arama kutusunda.

use egui::{Align2, CornerRadius, CursorIcon, Id, Key, Modifiers, Rect, Sense, Stroke, StrokeKind, Ui, UiBuilder, pos2, vec2};

use super::desk::Tab;
use super::settings::Section;
use crate::app::{Action, App};
use crate::model::Mode;
use crate::theme::{self, Icon};

#[derive(Default)]
pub struct Palette {
    pub query: String,
    sel: usize,
    opened_at: f64,
    fresh: bool,
    scroll_to_sel: bool,
}

impl Palette {
    pub fn open_with(&mut self, q: &str) {
        self.query = q.to_string();
        self.sel = 0;
        self.opened_at = -1.0;
        self.fresh = true;
    }
}

#[derive(Clone)]
enum Key2 {
    Slash(&'static str),
    Settings(Section),
    Desk(Tab),
    Mode(Mode),
    Session(String),
    File(String),
    Model(String, String),
    Rail,
    DeskToggle,
    Folder,
    Workspace(std::path::PathBuf),
}

struct Entry {
    group: &'static str,
    label: String,
    detail: String,
    icon: Icon,
    hint: &'static str,
    key: Key2,
    score: i32,
}

fn score(hay: &str, q: &str) -> Option<i32> {
    if q.is_empty() {
        return Some(0);
    }
    let h = hay.to_lowercase();
    let q = q.to_lowercase();
    if let Some(pos) = h.find(&q) {
        let word_start = pos == 0 || !h[..pos].chars().last().map(|c| c.is_alphanumeric()).unwrap_or(false);
        return Some(1000 - pos as i32 * 3 + if word_start { 300 } else { 0 } - h.len() as i32 / 2);
    }
    // Sırayla geçen harfler
    let mut it = h.chars().peekable();
    let mut s = 400;
    for c in q.chars() {
        let mut gap = 0;
        loop {
            match it.next() {
                Some(x) if x == c => break,
                Some(_) => gap += 1,
                None => return None,
            }
        }
        s -= gap.min(12) * 4;
    }
    Some(s - h.len() as i32 / 2)
}

fn entries(app: &App, query: &str) -> Vec<Entry> {
    let mut out = Vec::new();
    let mut push = |group, label: String, detail: String, icon, hint, key, extra: i32, q: &str| {
        let hay = format!("{label} {detail}");
        if let Some(s) = score(&hay, q) {
            out.push(Entry { group, label, detail, icon, hint, key, score: s + extra });
        }
    };

    // "model " öneki: yalnız modeller
    if let Some(mq) = query.strip_prefix("model ").or_else(|| query.strip_prefix("model:")) {
        let mq = mq.trim();
        let cur = app.settings.model();
        for p in &app.settings.providers {
            for m in &p.models {
                let extra = if *m == cur { 50 } else { 0 };
                push("Modeller", m.clone(), p.name.clone(), Icon::Sparkle, if *m == cur { "etkin" } else { "" }, Key2::Model(p.id.clone(), m.clone()), extra, mq);
            }
            if p.models.is_empty() && !p.default_model.is_empty() {
                push("Modeller", p.default_model.clone(), p.name.clone(), Icon::Sparkle, "", Key2::Model(p.id.clone(), p.default_model.clone()), 0, mq);
            }
        }
        out.sort_by(|a, b| b.score.cmp(&a.score));
        out.truncate(200);
        return out;
    }

    let q = query.trim();
    let cmds: [(&str, &str, Icon, &str, Key2); 22] = [
        ("Yeni iz", "Boş bir sohbet başlat", Icon::Plus, "Ctrl N", Key2::Slash("/yeni")),
        ("Klasör aç", "Çalışma klasörünü değiştir", Icon::FolderOpen, "Ctrl O", Key2::Folder),
        ("Model değiştir", "Tüm sağlayıcılardaki modeller", Icon::Sparkle, "", Key2::Slash("/model")),
        ("Sağlayıcılar", "Adres, anahtar ve model listesi", Icon::Key, "", Key2::Settings(Section::Providers)),
        ("Ayarlar", "Tüm ayarlar", Icon::Gear, "Ctrl ,", Key2::Settings(Section::Agent)),
        ("Görünüm ayarları", "Ölçek, hareket, kod boyutu", Icon::Eye, "", Key2::Settings(Section::Appearance)),
        ("İzin kuralları", "İzin ver, sor, engelle listeleri", Icon::Key, "", Key2::Settings(Section::Permissions)),
        ("MCP sunucuları", "Dış araç sunucuları", Icon::Plug, "", Key2::Settings(Section::Mcp)),
        ("Dosyalar", "Masada dosya ağacı", Icon::Folder, "", Key2::Desk(Tab::Files)),
        ("Değişiklikler", "Bu izde değişen dosyalar", Icon::Diff, "", Key2::Desk(Tab::Changes)),
        ("Görevler", "Ajanın planı", Icon::ListTodo, "", Key2::Desk(Tab::Tasks)),
        ("Konsol", "Kendi komutunu çalıştır", Icon::Terminal, "", Key2::Desk(Tab::Console)),
        ("İz listesini aç/kapat", "Sol panel", Icon::Rail, "Ctrl B", Key2::Rail),
        ("Masayı aç/kapat", "Sağ panel", Icon::Desk, "Ctrl J", Key2::DeskToggle),
        ("Konuşmayı özetle", "Bağlamı küçült (/ozet)", Icon::Book, "", Key2::Slash("/ozet")),
        ("Son turu geri al", "Son turdaki dosya değişikliklerini geri döndür", Icon::Undo, "", Key2::Slash("/geri-al")),
        ("Son yanıtı kopyala", "Panoya", Icon::Copy, "Ctrl Shift C", Key2::Slash("/kopyala")),
        ("Markdown olarak aktar", "Sohbeti dosyaya kaydet", Icon::File, "", Key2::Slash("/aktar")),
        ("OPENCROW.md oluştur", "Proje talimat dosyası (/init)", Icon::Pencil, "", Key2::Slash("/init")),
        ("Bellek", "Yüklü talimatlar ve kurallar", Icon::Book, "", Key2::Slash("/bellek")),
        ("Beceriler", "Kullanılabilir beceriler", Icon::Bolt, "", Key2::Slash("/beceriler")),
        ("Yardım", "Kısayollar", Icon::Book, "", Key2::Slash("/yardim")),
    ];
    for (label, detail, icon, hint, key) in cmds {
        push("Komutlar", label.into(), detail.into(), icon, hint, key, 40, q);
    }
    for m in Mode::ALL {
        let cur = app.settings.mode == m;
        push("Komutlar", format!("Mod: {}", m.label()), m.hint().into(), Icon::Bolt, if cur { "etkin" } else { "Shift Tab" }, Key2::Mode(m), 10, q);
    }
    for s in app.sessions.iter().filter(|s| !s.is_empty()).take(if q.is_empty() { 6 } else { 300 }) {
        let detail = format!("{} · {}", super::widgets::fmt_ago(s.updated), s.workspace.as_ref().and_then(|w| w.file_name()).map(|n| n.to_string_lossy().to_string()).unwrap_or_default());
        push("İzler", s.title.clone(), detail, Icon::Branch, "", Key2::Session(s.id.clone()), 0, q);
    }
    if !q.is_empty() {
        for f in app.file_index.iter() {
            let name = f.rsplit('/').next().unwrap_or(f);
            if let Some(s) = score(name, q).map(|s| s + 100).or_else(|| score(f, q)) {
                out.push(Entry { group: "Dosyalar", label: name.to_string(), detail: f.clone(), icon: Icon::File, hint: "", key: Key2::File(f.clone()), score: s - 20 });
            }
        }
        for p in app.settings.recent_workspaces.iter().filter(|p| p.is_dir()) {
            let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            if let Some(s) = score(&name, q) {
                out.push(Entry { group: "Klasörler", label: name, detail: p.to_string_lossy().to_string(), icon: Icon::Folder, hint: "", key: Key2::Workspace(p.clone()), score: s });
            }
        }
    }
    if !q.is_empty() {
        out.sort_by(|a, b| b.score.cmp(&a.score));
    }
    // Grup başına sınır, sıra korunur
    let mut counts = std::collections::HashMap::new();
    out.retain(|e| {
        let c = counts.entry(e.group).or_insert(0);
        *c += 1;
        *c <= if e.group == "Dosyalar" { 30 } else { 40 }
    });
    if !q.is_empty() {
        // Gruplar en iyi sonucun sırasıyla bir arada
        let mut order: Vec<&'static str> = Vec::new();
        for e in &out {
            if !order.contains(&e.group) {
                order.push(e.group);
            }
        }
        out.sort_by_key(|e| order.iter().position(|g| *g == e.group).unwrap_or(9));
    }
    out
}

fn choose(app: &mut App, key: Key2) {
    app.actions.push(Action::CloseOverlay);
    match key {
        Key2::Slash(c) => app.actions.push(Action::Command(c.into())),
        Key2::Settings(s) => app.actions.push(Action::OpenSettings(Some(s))),
        Key2::Desk(t) => app.actions.push(Action::DeskTab(t)),
        Key2::Mode(m) => app.actions.push(Action::SetMode(m)),
        Key2::Session(id) => app.actions.push(Action::OpenSession(id)),
        Key2::File(f) => {
            if let Some(root) = app.workspace() {
                app.actions.push(Action::OpenFile(root.join(f)));
            }
        }
        Key2::Model(pid, m) => {
            if app.settings.active_provider.as_deref() != Some(pid.as_str()) {
                app.actions.push(Action::SetProvider(pid));
            }
            app.actions.push(Action::SetModel(m));
        }
        Key2::Rail => app.actions.push(Action::ToggleRail),
        Key2::DeskToggle => app.actions.push(Action::ToggleDesk),
        Key2::Folder => app.actions.push(Action::PickFolder),
        Key2::Workspace(p) => app.actions.push(Action::SetWorkspace(p)),
    }
}

pub fn draw(app: &mut App, ui: &mut Ui, full: Rect) {
    let ctx = ui.ctx().clone();
    if app.palette.opened_at < 0.0 {
        app.palette.opened_at = app.now;
    }
    let t = (((app.now - app.palette.opened_at) / 0.16) as f32).clamp(0.0, 1.0);
    let t = if app.motion() == 0.0 { 1.0 } else { theme::ease_out(t) };
    if t < 1.0 {
        ctx.request_repaint();
    }
    let id = Id::unique("palette");
    let list = entries(app, &app.palette.query.clone());
    if app.palette.sel >= list.len() {
        app.palette.sel = list.len().saturating_sub(1);
    }

    // Klavye (metin alanından önce)
    let (up, down, enter) = ctx.input_mut(|i| {
        (
            i.consume_key(Modifiers::NONE, Key::ArrowUp),
            i.consume_key(Modifiers::NONE, Key::ArrowDown),
            i.consume_key(Modifiers::NONE, Key::Enter),
        )
    });
    if !list.is_empty() {
        if up {
            app.palette.sel = (app.palette.sel + list.len() - 1) % list.len();
            app.palette.scroll_to_sel = true;
        }
        if down {
            app.palette.sel = (app.palette.sel + 1) % list.len();
            app.palette.scroll_to_sel = true;
        }
    }
    if enter && let Some(e) = list.get(app.palette.sel) {
        choose(app, e.key.clone());
        return;
    }

    egui::Area::new(id.with("layer")).order(egui::Order::Foreground).fixed_pos(full.min).show(&ctx, |ui| {
        // Karartma
        let backdrop = ui.allocate_rect(full, Sense::click());
        let p = ui.painter();
        p.rect_filled(full, CornerRadius::ZERO, egui::Color32::from_black_alpha((150.0 * t) as u8));
        if backdrop.clicked() {
            app.actions.push(Action::CloseOverlay);
        }

        let w = (full.width() - 60.0).clamp(320.0, 660.0);
        let max_h = (full.height() * 0.62).clamp(220.0, 520.0);
        let row_h = 40.0;
        let header_rows = {
            let mut g = 0;
            let mut last = "";
            for e in &list {
                if e.group != last {
                    g += 1;
                    last = e.group;
                }
            }
            g
        };
        let content_h = list.len() as f32 * row_h + header_rows as f32 * 28.0 + 10.0;
        let body_h = content_h.min(max_h - 58.0).max(if list.is_empty() { 80.0 } else { 0.0 });
        let h = 58.0 + body_h;
        let top = full.min.y + full.height() * 0.14;
        let card = Rect::from_min_size(pos2(full.center().x - w / 2.0, top - (1.0 - t) * 10.0), vec2(w, h));
        let card = Rect::from_center_size(card.center(), card.size() * (0.97 + 0.03 * t));
        ui.set_opacity(t);
        let p = &ui.painter().clone();
        for k in 1..=5 {
            p.rect_filled(card.expand(k as f32 * 4.0).translate(vec2(0.0, 6.0)), CornerRadius::same(theme::R_LG + k * 4), egui::Color32::from_black_alpha(16));
        }
        p.rect_filled(card, CornerRadius::same(theme::R_LG + 2), theme::INK2);
        p.rect_stroke(card, CornerRadius::same(theme::R_LG + 2), Stroke::new(1.0, theme::line_strong()), StrokeKind::Inside);
        // Kartın kendisi tıklamayı yutsun (arkadaki karartma kapatmasın)
        ui.allocate_rect(card, Sense::click());

        // Arama satırı
        let sr = Rect::from_min_size(card.min, vec2(w, 54.0));
        theme::icon(p, Rect::from_center_size(pos2(sr.min.x + 24.0, sr.center().y), vec2(16.0, 16.0)), Icon::Search, theme::MUTED);
        p.hline(sr.min.x + 1.0..=sr.max.x - 1.0, sr.max.y, Stroke::new(1.0, theme::line()));
        let er = Rect::from_min_max(pos2(sr.min.x + 44.0, sr.min.y + 15.0), pos2(sr.max.x - 70.0, sr.max.y - 13.0));
        let edit_id = id.with("q");
        ui.scope_builder(UiBuilder::new().max_rect(er), |ui| {
            let resp = ui.add(
                egui::TextEdit::singleline(&mut app.palette.query)
                    .id(edit_id)
                    .frame(egui::Frame::NONE)
                    .hint_text(egui::RichText::new("Komut, iz, dosya ara  ·  model yazıp boşluk: modeller").color(theme::FAINT))
                    .font(theme::body(15.0))
                    .text_color(theme::BONE)
                    .desired_width(er.width()),
            );
            if app.palette.fresh {
                resp.request_focus();
                // İmleci sona al
                if let Some(mut state) = egui::TextEdit::load_state(ui.ctx(), edit_id) {
                    let end = egui::text::CCursor::new(app.palette.query.chars().count());
                    state.cursor.set_char_range(Some(egui::text::CCursorRange::one(end)));
                    state.store(ui.ctx(), edit_id);
                }
                app.palette.fresh = false;
            }
            if resp.changed() {
                app.palette.sel = 0;
            }
        });
        p.text(pos2(sr.max.x - 18.0, sr.center().y), Align2::RIGHT_CENTER, "Esc", theme::mono(10.5), theme::FAINT);

        // Liste
        let lr = Rect::from_min_max(pos2(card.min.x + 6.0, sr.max.y + 4.0), pos2(card.max.x - 6.0, card.max.y - 4.0));
        if list.is_empty() {
            ui.painter().text(lr.center(), Align2::CENTER_CENTER, "Sonuç yok", theme::body(13.0), theme::FAINT);
            return;
        }
        let mut child = ui.new_child(UiBuilder::new().max_rect(lr));
        child.set_clip_rect(lr);
        let mut picked: Option<Key2> = None;
        egui::ScrollArea::vertical().id_salt(id.with("scroll")).auto_shrink([false, false]).show(&mut child, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let mut last_group = "";
            for (i, e) in list.iter().enumerate() {
                if e.group != last_group {
                    let (gr, _) = ui.allocate_exact_size(vec2(lr.width(), 28.0), Sense::hover());
                    ui.painter().text(pos2(gr.min.x + 12.0, gr.center().y + 3.0), Align2::LEFT_CENTER, e.group, theme::strong(11.0), theme::FAINT);
                    last_group = e.group;
                }
                let (r, resp) = ui.allocate_exact_size(vec2(lr.width() - 4.0, row_h), Sense::click());
                let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
                if resp.hovered() && ui.input(|inp| inp.pointer.delta().length_sq() > 0.0) {
                    app.palette.sel = i;
                }
                let sel = i == app.palette.sel;
                if sel && app.palette.scroll_to_sel {
                    ui.scroll_to_rect(r, None);
                    app.palette.scroll_to_sel = false;
                }
                let p = ui.painter();
                if sel {
                    p.rect_filled(r, CornerRadius::same(9), theme::INK4);
                    p.rect_filled(Rect::from_min_size(pos2(r.min.x, r.min.y + 11.0), vec2(2.0, 18.0)), CornerRadius::same(1), theme::BONE);
                }
                let ic = Rect::from_center_size(pos2(r.min.x + 22.0, r.center().y), vec2(15.0, 15.0));
                if matches!(e.key, Key2::File(_)) {
                    super::filetypes::badge(p, ic, &e.label, super::filetypes::category(&e.label), if sel { 1.0 } else { 0.6 });
                } else {
                    theme::icon(p, ic, e.icon, if sel { theme::BONE } else { theme::MUTED });
                }
                let lf = if matches!(e.key, Key2::Model(..)) { theme::mono(12.5) } else { theme::body(13.5) };
                let hint_w = if e.hint.is_empty() { 0.0 } else { theme::text_width(&ctx, e.hint, theme::mono(10.5)) + 20.0 };
                let avail = r.width() - 50.0 - hint_w;
                let label = theme::elide(&ctx, &e.label, &lf, avail * 0.6);
                p.text(pos2(r.min.x + 42.0, r.center().y), Align2::LEFT_CENTER, &label, lf.clone(), if sel { theme::BONE } else { theme::TEXT });
                let lw = theme::text_width(&ctx, &label, lf);
                let df = theme::body(11.5);
                let rest = avail - lw - 12.0;
                if rest > 30.0 && !e.detail.is_empty() {
                    let d = if matches!(e.key, Key2::File(_)) { theme::elide_path(&ctx, &e.detail, &df, rest) } else { theme::elide(&ctx, &e.detail, &df, rest) };
                    p.text(pos2(r.min.x + 54.0 + lw, r.center().y), Align2::LEFT_CENTER, d, df, theme::FAINT);
                }
                if !e.hint.is_empty() {
                    let hf = theme::mono(10.5);
                    let hw = theme::text_width(&ctx, e.hint, hf.clone()) + 10.0;
                    let hr = Rect::from_min_size(pos2(r.max.x - hw - 10.0, r.center().y - 10.0), vec2(hw, 20.0));
                    p.rect_stroke(hr, CornerRadius::same(5), Stroke::new(1.0, theme::line_strong()), StrokeKind::Inside);
                    p.text(hr.center(), Align2::CENTER_CENTER, e.hint, hf, theme::MUTED);
                }
                if resp.clicked() {
                    picked = Some(e.key.clone());
                }
            }
            ui.add_space(4.0);
        });
        if let Some(k) = picked {
            choose(app, k);
        }
    });
}
