//! Ayarlar: sağdan kayan büyük bir yaprak. Solda bölümler, sağda içerik.

use egui::{Align2, CornerRadius, CursorIcon, Id, Rect, ScrollArea, Sense, Stroke, StrokeKind, Ui, UiBuilder, pos2, vec2};

use super::widgets::{self, Tone};
use crate::agent::mcp::ServerState;
use crate::agent::permissions::{Behavior, Rule};
use crate::app::{Action, App, ToastKind};
use crate::config::{self, Motion, PRESETS, Provider, Settings, Style};
use crate::model::Mode;
use crate::theme::{self, Icon};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Section {
    #[default]
    Providers,
    Agent,
    Appearance,
    Permissions,
    Mcp,
    Skills,
    Shortcuts,
    About,
}

impl Section {
    const ALL: [Section; 8] = [Section::Providers, Section::Agent, Section::Appearance, Section::Permissions, Section::Mcp, Section::Skills, Section::Shortcuts, Section::About];
    fn label(self) -> &'static str {
        match self {
            Section::Providers => "Sağlayıcılar",
            Section::Agent => "Ajan",
            Section::Appearance => "Görünüm",
            Section::Permissions => "İzinler",
            Section::Mcp => "MCP",
            Section::Skills => "Beceriler",
            Section::Shortcuts => "Kısayollar",
            Section::About => "Hakkında",
        }
    }
    fn desc(self) -> &'static str {
        match self {
            Section::Providers => "OpenAI uyumlu her sağlayıcı. Anahtarlar Windows Kimlik Bilgisi Yöneticisi'nde saklanır.",
            Section::Agent => "Onay modu, yanıt stili ve ajanın sınırları.",
            Section::Appearance => "Ölçek, hareket ve kod görünümü.",
            Section::Permissions => "Araç çağrıları için kalıcı kurallar. Engel her zaman önce gelir, sonra sor, sonra izin.",
            Section::Mcp => "Dış araç sunucuları. Proje klasöründeki .mcp.json da okunur.",
            Section::Skills => "Tekrar kullanılabilir talimat paketleri. Sohbette / ile çağrılır.",
            Section::Shortcuts => "Klavyeyle her şey.",
            Section::About => "",
        }
    }
    fn icon(self) -> Icon {
        match self {
            Section::Providers => Icon::Plug,
            Section::Agent => Icon::Sparkle,
            Section::Appearance => Icon::Eye,
            Section::Permissions => Icon::Key,
            Section::Mcp => Icon::Globe,
            Section::Skills => Icon::Bolt,
            Section::Shortcuts => Icon::Dots,
            Section::About => Icon::Book,
        }
    }
}

#[derive(Default)]
pub struct SettingsUi {
    pub section: Section,
    pub opened_at: f64,
    // Hızlı kurulum (karşılama ekranı) ve sağlayıcı ekleme
    pub setup_name: String,
    pub setup_url: String,
    pub setup_key: String,
    pub setup_ctx: u32,
    pub model_filter: String,
    // Sağlayıcı düzenleme
    editing: Option<String>,
    key_input: String,
    key_loaded_for: Option<String>,
    key_saved: bool,
    manual_model: String,
    ctx_text: String,
    confirm_delete: Option<(String, f64)>,
    // İzinler
    rule_inputs: [String; 3],
    // MCP
    mcp_buf: Option<String>,
    mcp_open: Option<String>,
}

impl SettingsUi {
    /// Hızlı kurulum alanlarından bir sağlayıcı oluşturur ya da aynı adresliyi günceller; etkin yapar.
    pub fn commit_setup(&mut self, settings: &mut Settings) -> String {
        let url = self.setup_url.trim().trim_end_matches('/').to_string();
        let name = if self.setup_name.trim().is_empty() {
            PRESETS.iter().find(|(_, u, _)| *u == url).map(|(n, _, _)| n.to_string()).unwrap_or_else(|| host_of(&url))
        } else {
            self.setup_name.trim().to_string()
        };
        let ctxw = if self.setup_ctx == 0 { PRESETS.iter().find(|(_, u, _)| *u == url).map(|(_, _, c)| *c).unwrap_or(128_000) } else { self.setup_ctx };
        let id = match settings.providers.iter_mut().find(|p| p.base_url.trim_end_matches('/') == url) {
            Some(p) => {
                p.name = name;
                p.id.clone()
            }
            None => {
                let p = Provider { id: crate::model::new_id(), name, base_url: url.clone(), models: Vec::new(), default_model: String::new(), context_window: ctxw, fallback_key: None, ask_usage: true };
                let id = p.id.clone();
                settings.providers.push(p);
                id
            }
        };
        if let Some(p) = settings.providers.iter_mut().find(|p| p.id == id)
            && !self.setup_key.trim().is_empty()
        {
            p.set_key(&self.setup_key);
        }
        self.setup_key.clear();
        settings.active_provider = Some(id.clone());
        self.editing = Some(id.clone());
        self.key_loaded_for = None;
        id
    }
}

fn host_of(url: &str) -> String {
    url.split("://").nth(1).unwrap_or(url).split('/').next().unwrap_or(url).to_string()
}

// ── Kaydırıcı ────────────────────────────────────────────────────────────

/// Elle çizilen kaydırıcı. (değişti, bırakıldı) döndürür.
fn slider(ui: &mut Ui, id: Id, value: &mut f32, min: f32, max: f32, step: f32, fmt: impl Fn(f32) -> String) -> (bool, bool) {
    let ctx = ui.ctx().clone();
    let w = 200.0;
    let (rect, resp) = ui.allocate_exact_size(vec2(w + 64.0, 26.0), Sense::click_and_drag());
    let track = Rect::from_min_max(pos2(rect.min.x, rect.center().y - 2.0), pos2(rect.min.x + w, rect.center().y + 2.0));
    let mut changed = false;
    if (resp.dragged() || resp.clicked())
        && let Some(pos) = resp.interact_pointer_pos()
    {
        let f = ((pos.x - track.min.x) / track.width()).clamp(0.0, 1.0);
        let mut v = min + f * (max - min);
        v = (v / step).round() * step;
        v = v.clamp(min, max);
        if (v - *value).abs() > f32::EPSILON {
            *value = v;
            changed = true;
        }
    }
    let f = ((*value - min) / (max - min)).clamp(0.0, 1.0);
    let af = ctx.animate_value_with_time(id.with("f"), f, 0.08);
    let h = ctx.animate_bool_with_time(id.with("h"), resp.hovered() || resp.dragged(), 0.12);
    let p = ui.painter();
    p.rect_filled(track, CornerRadius::same(2), theme::INK4);
    let filled = Rect::from_min_max(track.min, pos2(track.min.x + track.width() * af, track.max.y));
    p.rect_filled(filled, CornerRadius::same(2), theme::BONE);
    let knob = pos2(track.min.x + track.width() * af, track.center().y);
    p.circle_filled(knob, 7.0 + h * 1.5, theme::BONE);
    p.circle_filled(knob, 2.5, theme::INK1);
    p.text(pos2(rect.max.x, rect.center().y), Align2::RIGHT_CENTER, fmt(*value), theme::mono(11.5), theme::TEXT);
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    (changed, resp.drag_stopped() || resp.clicked())
}

// ── Çizim ─────────────────────────────────────────────────────────────────

pub fn draw(app: &mut App, ui: &mut Ui, body: Rect) {
    let ctx = ui.ctx().clone();
    let t = (((app.now - app.settings_ui.opened_at) / 0.24) as f32).clamp(0.0, 1.0);
    let t = if app.motion() == 0.0 { 1.0 } else { theme::ease_out(t) };
    if t < 1.0 {
        ctx.request_repaint();
    }
    let id = Id::unique("settings");
    egui::Area::new(id.with("layer")).order(egui::Order::Foreground).fixed_pos(body.min).show(&ctx, |ui| {
        let backdrop = ui.allocate_rect(body, Sense::click());
        ui.painter().rect_filled(body, CornerRadius::ZERO, egui::Color32::from_black_alpha((140.0 * t) as u8));
        if backdrop.clicked() {
            app.actions.push(Action::CloseOverlay);
        }
        let w = (body.width() - 48.0).clamp(560.0, 940.0).min(body.width() - 16.0);
        let h = (body.height() - 36.0).max(300.0);
        let x = body.max.x - w - 18.0 + (1.0 - t) * 60.0 * app.motion().max(0.2);
        let sheet = Rect::from_min_size(pos2(x, body.min.y + 14.0), vec2(w, h));
        ui.set_opacity(t);
        let p = &ui.painter().clone();
        for k in 1..=5 {
            p.rect_filled(sheet.expand(k as f32 * 4.0).translate(vec2(-4.0, 6.0)), CornerRadius::same(theme::R_LG + k * 4), egui::Color32::from_black_alpha(16));
        }
        p.rect_filled(sheet, CornerRadius::same(theme::R_LG + 2), theme::INK1);
        p.rect_stroke(sheet, CornerRadius::same(theme::R_LG + 2), Stroke::new(1.0, theme::line_strong()), StrokeKind::Inside);
        ui.allocate_rect(sheet, Sense::click());

        // Sol gezinme
        let nav_w = 196.0;
        let nav = Rect::from_min_size(sheet.min, vec2(nav_w, sheet.height()));
        p.rect_filled(nav, CornerRadius { nw: theme::R_LG + 2, sw: theme::R_LG + 2, ne: 0, se: 0 }, theme::INK0);
        p.vline(nav.max.x, nav.y_range(), Stroke::new(1.0, theme::line()));
        p.text(pos2(nav.min.x + 22.0, nav.min.y + 30.0), Align2::LEFT_CENTER, "Ayarlar", theme::display(19.0), theme::BONE);
        let mut y = nav.min.y + 62.0;
        let mut sel_y = y;
        let mut rows = Vec::new();
        for s in Section::ALL {
            let r = Rect::from_min_size(pos2(nav.min.x + 10.0, y), vec2(nav_w - 20.0, 34.0));
            if s == app.settings_ui.section {
                sel_y = y;
            }
            rows.push((s, r));
            y += 36.0;
        }
        let ay = ctx.animate_value_with_time(id.with("navy"), sel_y, 0.18);
        let sel = Rect::from_min_size(pos2(nav.min.x + 10.0, ay), vec2(nav_w - 20.0, 34.0));
        p.rect_filled(sel, CornerRadius::same(theme::R_SM + 1), theme::INK3);
        p.rect_filled(Rect::from_min_size(pos2(sel.min.x, sel.min.y + 9.0), vec2(2.0, 16.0)), CornerRadius::same(1), theme::BONE);
        for (s, r) in rows {
            let resp = ui.interact(r, id.with(("nav", s as u8)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
            let active = s == app.settings_ui.section;
            let h = ctx.animate_bool_with_time(id.with(("navh", s as u8)), resp.hovered(), 0.12);
            let c = if active { theme::BONE } else { theme::mix(theme::MUTED, theme::TEXT, h) };
            theme::icon(p, Rect::from_center_size(pos2(r.min.x + 18.0, r.center().y), vec2(14.0, 14.0)), s.icon(), c);
            p.text(pos2(r.min.x + 36.0, r.center().y), Align2::LEFT_CENTER, s.label(), if active { theme::strong(13.0) } else { theme::body(13.0) }, c);
            if resp.clicked() && !active {
                app.settings_ui.section = s;
                ctx.data_mut(|d| d.insert_temp(id.with("sec-t"), app.now));
            }
        }
        p.text(pos2(nav.min.x + 22.0, nav.max.y - 22.0), Align2::LEFT_CENTER, format!("Open Crow {}", env!("CARGO_PKG_VERSION")), theme::mono(10.5), theme::FAINT);

        // İçerik
        let content = Rect::from_min_max(pos2(nav.max.x + 1.0, sheet.min.y), sheet.max);
        let close = Rect::from_min_size(pos2(content.max.x - 44.0, content.min.y + 12.0), vec2(30.0, 30.0));
        if widgets::icon_button_at(ui, close, id.with("close"), Icon::Close, "Kapat  (Esc)", false).clicked() {
            app.actions.push(Action::CloseOverlay);
        }
        let sec = app.settings_ui.section;
        p.text(pos2(content.min.x + 30.0, content.min.y + 32.0), Align2::LEFT_CENTER, sec.label(), theme::display(22.0), theme::BONE);
        let desc_y = content.min.y + 56.0;
        let has_desc = !sec.desc().is_empty();
        if has_desc {
            p.text(pos2(content.min.x + 30.0, desc_y), Align2::LEFT_CENTER, sec.desc(), theme::body(12.0), theme::MUTED);
        }
        let inner = Rect::from_min_max(pos2(content.min.x + 30.0, content.min.y + if has_desc { 78.0 } else { 62.0 }), pos2(content.max.x - 24.0, content.max.y - 8.0));
        p.hline(content.min.x + 1.0..=content.max.x - 1.0, inner.min.y - 6.0, Stroke::new(1.0, theme::line()));

        // Bölüm geçişi: hafif yukarı kayma
        let st: f64 = ctx.data(|d| d.get_temp(id.with("sec-t"))).unwrap_or(-10.0);
        let k = (((app.now - st) / 0.2) as f32).clamp(0.0, 1.0);
        let k = if app.motion() == 0.0 { 1.0 } else { theme::ease_out(k) };
        if k < 1.0 {
            ctx.request_repaint();
        }
        let mut child = ui.new_child(UiBuilder::new().id_salt(("settings-sec", sec as u8)).max_rect(inner.translate(vec2(0.0, (1.0 - k) * 10.0))));
        child.set_clip_rect(Rect::from_min_max(inner.min - vec2(6.0, 4.0), inner.max + vec2(20.0, 0.0)));
        child.multiply_opacity(k);
        ScrollArea::vertical().id_salt(("settings-scroll", sec as u8)).auto_shrink([false, false]).show(&mut child, |ui| {
            ui.set_width(inner.width() - 14.0);
            ui.add_space(8.0);
            match sec {
                Section::Providers => providers(app, ui),
                Section::Agent => agent(app, ui),
                Section::Appearance => appearance(app, ui),
                Section::Permissions => permissions(app, ui),
                Section::Mcp => mcp(app, ui),
                Section::Skills => skills(app, ui),
                Section::Shortcuts => shortcuts(ui),
                Section::About => about(app, ui),
            }
            ui.add_space(24.0);
        });
    });
}

fn label(ui: &mut Ui, text: &str) {
    ui.label(egui::RichText::new(text).font(theme::strong(12.0)).color(theme::MUTED));
    ui.add_space(2.0);
}

// ── Sağlayıcılar ─────────────────────────────────────────────────────────

fn providers(app: &mut App, ui: &mut Ui) {
    let ctx = ui.ctx().clone();
    let w = ui.available_width();
    let active_id = app.settings.provider().map(|p| p.id.clone());
    if app.settings_ui.editing.as_ref().map(|id| !app.settings.providers.iter().any(|p| &p.id == id)).unwrap_or(true) {
        app.settings_ui.editing = active_id.clone().or_else(|| app.settings.providers.first().map(|p| p.id.clone()));
    }

    // Liste
    if app.settings.providers.is_empty() {
        widgets::hint(ui, "Henüz sağlayıcı yok. Aşağıdan bir şablon seç ya da kendi adresini gir.");
        ui.add_space(10.0);
    }
    let list: Vec<Provider> = app.settings.providers.clone();
    for p in &list {
        let editing = app.settings_ui.editing.as_deref() == Some(p.id.as_str());
        let active = active_id.as_deref() == Some(p.id.as_str());
        let (r, resp) = ui.allocate_exact_size(vec2(w, 50.0), Sense::click());
        let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
        let h = ctx.animate_bool_with_time(Id::unique(("prow", &p.id)), resp.hovered(), 0.12);
        let pa = ui.painter();
        pa.rect_filled(r, CornerRadius::same(theme::R_MD), if editing { theme::INK3 } else { theme::with_alpha(theme::INK2, 0.6 + h * 0.4) });
        pa.rect_stroke(r, CornerRadius::same(theme::R_MD), Stroke::new(1.0, if editing { theme::bone_a(60) } else { theme::line() }), StrokeKind::Inside);
        // etkin işareti: dolu halka
        let c = pos2(r.min.x + 20.0, r.center().y);
        pa.circle_stroke(c, 6.5, Stroke::new(1.3, if active { theme::BONE } else { theme::FAINT }));
        if active {
            pa.circle_filled(c, 3.2, theme::BONE);
        }
        pa.text(pos2(r.min.x + 38.0, r.min.y + 17.0), Align2::LEFT_CENTER, &p.name, theme::strong(13.5), theme::BONE);
        let mf = theme::mono(11.0);
        pa.text(pos2(r.min.x + 38.0, r.min.y + 35.0), Align2::LEFT_CENTER, theme::elide(&ctx, &p.base_url, &mf, w - 260.0), mf, theme::FAINT);
        let right = if p.models.is_empty() { "model listesi yok".to_string() } else { format!("{} model", p.models.len()) };
        pa.text(pos2(r.max.x - 16.0, r.min.y + 17.0), Align2::RIGHT_CENTER, right, theme::body(11.5), theme::MUTED);
        if !p.default_model.is_empty() {
            let mf2 = theme::mono(11.0);
            pa.text(pos2(r.max.x - 16.0, r.min.y + 35.0), Align2::RIGHT_CENTER, theme::elide(&ctx, &p.default_model, &mf2, 220.0), mf2, theme::TEXT);
        }
        if app.models_loading.as_deref() == Some(p.id.as_str()) {
            theme::spinner(pa, pos2(r.max.x - 140.0, r.min.y + 17.0), 5.0, app.now, 0.0);
        }
        if resp.clicked() {
            app.settings_ui.editing = Some(p.id.clone());
            app.settings_ui.key_loaded_for = None;
        }
        if resp.double_clicked() {
            app.actions.push(Action::SetProvider(p.id.clone()));
        }
        ui.add_space(6.0);
    }

    // Ekle
    ui.add_space(6.0);
    label(ui, "Sağlayıcı ekle");
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
        for (name, url, ctxw) in PRESETS {
            let exists = app.settings.providers.iter().any(|p| p.base_url.trim_end_matches('/') == *url);
            if widgets::chip(ui, name, exists).on_hover_text(*url).clicked() {
                if let Some(p) = app.settings.providers.iter().find(|p| p.base_url.trim_end_matches('/') == *url) {
                    app.settings_ui.editing = Some(p.id.clone());
                } else {
                    let p = Provider { id: crate::model::new_id(), name: name.to_string(), base_url: url.to_string(), models: Vec::new(), default_model: String::new(), context_window: *ctxw, fallback_key: None, ask_usage: true };
                    app.settings_ui.editing = Some(p.id.clone());
                    app.settings.providers.push(p);
                    app.actions.push(Action::SaveSettings);
                }
                app.settings_ui.key_loaded_for = None;
            }
        }
        if widgets::chip(ui, "Özel adres", false).clicked() {
            let p = Provider { id: crate::model::new_id(), name: "Yeni sağlayıcı".into(), base_url: String::new(), models: Vec::new(), default_model: String::new(), context_window: 128_000, fallback_key: None, ask_usage: true };
            app.settings_ui.editing = Some(p.id.clone());
            app.settings.providers.push(p);
            app.settings_ui.key_loaded_for = None;
        }
    });

    // Düzenleme
    let Some(eid) = app.settings_ui.editing.clone() else { return };
    let Some(idx) = app.settings.providers.iter().position(|p| p.id == eid) else { return };
    if app.settings_ui.key_loaded_for.as_deref() != Some(eid.as_str()) {
        let k = app.settings.providers[idx].key();
        app.settings_ui.key_saved = !k.is_empty();
        app.settings_ui.key_input = k;
        app.settings_ui.ctx_text = app.settings.providers[idx].context_window.to_string();
        app.settings_ui.key_loaded_for = Some(eid.clone());
        app.settings_ui.model_filter.clear();
    }
    ui.add_space(18.0);
    egui::Frame::new().fill(theme::INK2).stroke(Stroke::new(1.0, theme::line_strong())).corner_radius(CornerRadius::same(theme::R_LG)).inner_margin(egui::Margin::same(18)).show(ui, |ui| {
        let fw = ui.available_width();
        let half = (fw - 12.0) / 2.0;
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(&app.settings.providers[idx].name).font(theme::display(16.0)).color(theme::BONE));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let is_active = active_id.as_deref() == Some(eid.as_str());
                if !is_active && widgets::button_ex(ui, "Etkin yap", Tone::Secondary, None, 28.0).clicked() {
                    app.actions.push(Action::SetProvider(eid.clone()));
                }
                if is_active {
                    ui.label(egui::RichText::new("etkin").font(theme::body(12.0)).color(theme::OK));
                }
            });
        });
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            ui.vertical(|ui| {
                ui.set_width(half);
                label(ui, "Ad");
                if widgets::field(ui, &mut app.settings.providers[idx].name, "Sağlayıcı adı", half, false).changed() {
                    app.dirty = true;
                }
            });
            ui.vertical(|ui| {
                ui.set_width(half);
                label(ui, "Bağlam penceresi (token)");
                if widgets::field_font(ui, &mut app.settings_ui.ctx_text, "128000", half, false, theme::mono(12.5)).changed()
                    && let Ok(n) = app.settings_ui.ctx_text.trim().replace(['.', '_', ' '], "").parse::<u32>()
                {
                    app.settings.providers[idx].context_window = n.clamp(1000, 10_000_000);
                }
            });
        });
        ui.add_space(10.0);
        label(ui, "Adres");
        widgets::field_font(ui, &mut app.settings.providers[idx].base_url, "https://api.example.com/v1", fw, false, theme::mono(12.5));
        ui.add_space(10.0);
        label(ui, "API anahtarı");
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let resp = widgets::field_font(ui, &mut app.settings_ui.key_input, "yerel sunucularda boş bırakılabilir", fw - 110.0, true, theme::mono(12.5));
            if resp.changed() {
                app.settings_ui.key_saved = false;
            }
            let label = if app.settings_ui.key_saved { "Kayıtlı" } else { "Kaydet" };
            if ui.add_enabled_ui(!app.settings_ui.key_saved, |ui| widgets::button_ex(ui, label, if app.settings_ui.key_saved { Tone::Ghost } else { Tone::Primary }, Some(if app.settings_ui.key_saved { Icon::Check } else { Icon::Key }), 32.0)).inner.clicked() {
                let k = app.settings_ui.key_input.clone();
                app.settings.providers[idx].set_key(&k);
                app.settings_ui.key_saved = true;
                app.actions.push(Action::SaveSettings);
                app.actions.push(Action::Toast(if k.trim().is_empty() { "Anahtar silindi".into() } else { "Anahtar kimlik deposuna kaydedildi".into() }, ToastKind::Ok));
            }
        });
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            let mut ask = app.settings.providers[idx].ask_usage;
            if widgets::toggle(ui, &mut ask).changed() {
                app.settings.providers[idx].ask_usage = ask;
            }
            ui.label(egui::RichText::new("Akışta token kullanımını iste").font(theme::body(12.5)).color(theme::TEXT));
        });
        ui.add_space(14.0);
        let loading = app.models_loading.as_deref() == Some(eid.as_str());
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            ui.add_enabled_ui(!loading, |ui| {
                if widgets::button_ex(ui, if loading { "Alınıyor…" } else { "Modelleri getir" }, Tone::Secondary, Some(Icon::Refresh), 30.0).clicked() {
                    app.actions.push(Action::SaveSettings);
                    app.actions.push(Action::FetchModels(eid.clone()));
                }
                if widgets::button_ex(ui, "Bağlantıyı sına", Tone::Ghost, Some(Icon::Plug), 30.0).clicked() {
                    app.actions.push(Action::SaveSettings);
                    app.actions.push(Action::TestProvider(eid.clone()));
                }
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let confirming = app.settings_ui.confirm_delete.as_ref().map(|(id, t)| id == &eid && app.now - t < 3.0).unwrap_or(false);
                if widgets::button_ex(ui, if confirming { "Emin misin? Tekrar tıkla" } else { "Sil" }, Tone::Danger, Some(Icon::Trash), 30.0).clicked() {
                    if confirming {
                        let p = app.settings.providers.remove(idx);
                        p.delete_key();
                        if app.settings.active_provider.as_deref() == Some(p.id.as_str()) {
                            app.settings.active_provider = app.settings.providers.first().map(|p| p.id.clone());
                            app.settings.active_model = None;
                        }
                        app.settings_ui.editing = None;
                        app.settings_ui.confirm_delete = None;
                        app.actions.push(Action::SaveSettings);
                        app.actions.push(Action::Toast(format!("{} silindi", p.name), ToastKind::Info));
                    } else {
                        app.settings_ui.confirm_delete = Some((eid.clone(), app.now));
                    }
                }
            });
        });
        let Some(idx) = app.settings.providers.iter().position(|p| p.id == eid) else { return };

        // Modeller
        ui.add_space(16.0);
        widgets::divider(ui);
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            label(ui, "Varsayılan model");
            ui.label(egui::RichText::new(if app.settings.providers[idx].default_model.is_empty() { "seçilmedi" } else { app.settings.providers[idx].default_model.as_str() }).font(theme::mono(12.0)).color(theme::BONE));
        });
        ui.add_space(6.0);
        let models = app.settings.providers[idx].models.clone();
        if !models.is_empty() {
            widgets::field(ui, &mut app.settings_ui.model_filter, &format!("{} model içinde ara", models.len()), fw, false);
            ui.add_space(8.0);
            let q = app.settings_ui.model_filter.to_lowercase();
            ScrollArea::vertical().id_salt(("models", &eid)).max_height(220.0).show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                    for m in models.iter().filter(|m| q.is_empty() || m.to_lowercase().contains(&q)).take(300) {
                        let sel = app.settings.providers[idx].default_model == *m;
                        if widgets::chip(ui, m, sel).clicked() {
                            app.settings.providers[idx].default_model = m.clone();
                            if active_id.as_deref() == Some(eid.as_str()) {
                                app.actions.push(Action::SetModel(m.clone()));
                            } else {
                                app.actions.push(Action::SaveSettings);
                            }
                        }
                    }
                });
            });
        } else {
            widgets::hint(ui, "Model listesi alınmadı. \"Modelleri getir\"e bas ya da model adını elle yaz.");
        }
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            widgets::field_font(ui, &mut app.settings_ui.manual_model, "model adını elle ekle", fw - 90.0, false, theme::mono(12.5));
            if widgets::button_ex(ui, "Ekle", Tone::Secondary, Some(Icon::Plus), 32.0).clicked() {
                let m = app.settings_ui.manual_model.trim().to_string();
                if !m.is_empty() {
                    let p = &mut app.settings.providers[idx];
                    if !p.models.contains(&m) {
                        p.models.insert(0, m.clone());
                    }
                    p.default_model = m.clone();
                    app.settings_ui.manual_model.clear();
                    if active_id.as_deref() == Some(eid.as_str()) {
                        app.actions.push(Action::SetModel(m));
                    } else {
                        app.actions.push(Action::SaveSettings);
                    }
                }
            }
        });
    });
}

// ── Ajan ─────────────────────────────────────────────────────────────────

fn agent(app: &mut App, ui: &mut Ui) {
    let id = Id::unique("set-agent");
    widgets::setting_row(ui, "Onay modu", app.settings.mode.hint(), |ui| {
        let mut m = app.settings.mode;
        let opts: Vec<(Mode, &str)> = Mode::ALL.iter().map(|m| (*m, m.label())).collect();
        if widgets::segmented(ui, id.with("mode"), &opts, &mut m) {
            app.actions.push(Action::SetMode(m));
        }
    });
    widgets::setting_row(ui, "Yanıt stili", "Ajanın ne kadar ayrıntılı anlatacağı.", |ui| {
        let mut s = app.settings.style;
        if widgets::segmented(ui, id.with("style"), &[(Style::Concise, Style::Concise.label()), (Style::Normal, Style::Normal.label()), (Style::Explanatory, Style::Explanatory.label())], &mut s) {
            app.settings.style = s;
            app.actions.push(Action::SaveSettings);
        }
    });
    widgets::setting_row(ui, "Tur başına en çok adım", "Bir isteğe karşılık ajanın yapabileceği model çağrısı sayısı.", |ui| {
        let mut v = app.settings.max_steps as f32;
        let (c, done) = slider(ui, id.with("steps"), &mut v, 5.0, 200.0, 1.0, |v| format!("{v:.0}"));
        if c {
            app.settings.max_steps = v as u32;
        }
        if done {
            app.actions.push(Action::SaveSettings);
        }
    });
    widgets::setting_row(ui, "Komut zaman aşımı", "Ajanın çalıştırdığı tek bir komutun en uzun süresi.", |ui| {
        let mut v = app.settings.command_timeout as f32;
        let (c, done) = slider(ui, id.with("timeout"), &mut v, 10.0, 1800.0, 10.0, |v| if v >= 60.0 { format!("{:.0} dk {:.0} sn", (v / 60.0).floor(), v % 60.0) } else { format!("{v:.0} sn") });
        if c {
            app.settings.command_timeout = v as u32;
        }
        if done {
            app.actions.push(Action::SaveSettings);
        }
    });
    ui.add_space(10.0);
    label(ui, "Kişisel talimatlar");
    widgets::hint(ui, "Her konuşmanın sistem istemine eklenir. Proje talimatları (OPENCROW.md, CLAUDE.md, AGENTS.md) ayrıca okunur.");
    ui.add_space(6.0);
    let w = ui.available_width();
    if widgets::multiline_field(ui, &mut app.settings.custom_instructions, "Örnek: Türkçe yanıt ver. Testleri her değişiklikten sonra çalıştır.", w, 6, false).changed() {
        app.dirty = true;
    }
}

// ── Görünüm ──────────────────────────────────────────────────────────────

fn appearance(app: &mut App, ui: &mut Ui) {
    let id = Id::unique("set-look");
    widgets::setting_row(ui, "Arayüz ölçeği", "Tüm pencereyi büyütür ya da küçültür. Bırakınca uygulanır.", |ui| {
        let mut v = app.settings.ui_scale;
        let (c, done) = slider(ui, id.with("scale"), &mut v, 0.8, 1.4, 0.05, |v| format!("%{:.0}", v * 100.0));
        if c {
            app.settings.ui_scale = v;
        }
        if done {
            app.actions.push(Action::SaveSettings);
        }
    });
    widgets::setting_row(ui, "Kod yazı boyutu", "Kod blokları, farklar ve dosya görüntüleyici.", |ui| {
        let mut v = app.settings.code_size;
        let (c, done) = slider(ui, id.with("code"), &mut v, 10.0, 18.0, 0.5, |v| format!("{v:.1} pt").replace('.', ","));
        if c {
            app.settings.code_size = v;
        }
        if done {
            app.actions.push(Action::SaveSettings);
        }
    });
    widgets::setting_row(ui, "Hareket", "Geçiş ve canlandırmaların yoğunluğu.", |ui| {
        let mut m = app.settings.motion;
        if widgets::segmented(ui, id.with("motion"), &[(Motion::Full, Motion::Full.label()), (Motion::Reduced, Motion::Reduced.label()), (Motion::Off, Motion::Off.label())], &mut m) {
            app.settings.motion = m;
            app.actions.push(Action::SaveSettings);
        }
    });
    widgets::setting_row(ui, "Karşılamada sürü", "Boş izde arka planda süzülen karga sürüsü.", |ui| {
        let mut on = app.settings.murmuration;
        if widgets::toggle(ui, &mut on).changed() {
            app.settings.murmuration = on;
            app.actions.push(Action::SaveSettings);
        }
    });
    widgets::setting_row(ui, "Sol iz listesi", "Ctrl+B", |ui| {
        let mut on = app.settings.show_rail;
        if widgets::toggle(ui, &mut on).changed() {
            app.actions.push(Action::ToggleRail);
        }
    });
    widgets::setting_row(ui, "Sağ masa", "Ctrl+J", |ui| {
        let mut on = app.settings.show_desk;
        if widgets::toggle(ui, &mut on).changed() {
            app.actions.push(Action::ToggleDesk);
        }
    });
}

// ── İzinler ──────────────────────────────────────────────────────────────

fn permissions(app: &mut App, ui: &mut Ui) {
    widgets::hint(ui, "Biçim: Araç(belirteç). Örnekler: Bash(npm test), Bash(git status:*), Edit(src/**), Read(**/*.env), WebFetch(domain:docs.rs), mcp__github. Belirteçsiz araç adı tüm çağrıları kapsar.");
    ui.add_space(12.0);
    let groups: [(Behavior, &str, &str); 3] = [(Behavior::Deny, "Engelle", "Asla çalışmaz."), (Behavior::Ask, "Her zaman sor", "Mod ne olursa olsun onay ister."), (Behavior::Allow, "İzin ver", "Sormadan çalışır.")];
    let w = ui.available_width();
    for (gi, (b, title, desc)) in groups.iter().enumerate() {
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(*title).font(theme::display(14.5)).color(theme::BONE));
            ui.label(egui::RichText::new(*desc).font(theme::body(12.0)).color(theme::MUTED));
        });
        ui.add_space(4.0);
        let list = match b {
            Behavior::Allow => &mut app.settings.allow,
            Behavior::Ask => &mut app.settings.ask,
            Behavior::Deny => &mut app.settings.deny,
        };
        let mut remove = None;
        for (i, r) in list.iter().enumerate() {
            let (row, _) = ui.allocate_exact_size(vec2(w, 30.0), Sense::hover());
            let p = ui.painter();
            p.rect_filled(row, CornerRadius::same(8), theme::INK2);
            let col = match b {
                Behavior::Deny => theme::ERR,
                Behavior::Ask => theme::WARN,
                Behavior::Allow => theme::OK,
            };
            p.rect_filled(Rect::from_min_size(pos2(row.min.x, row.min.y + 8.0), vec2(2.0, 14.0)), CornerRadius::same(1), col);
            p.text(pos2(row.min.x + 14.0, row.center().y), Align2::LEFT_CENTER, r, theme::mono(12.0), theme::TEXT);
            if widgets::icon_button_at(ui, Rect::from_center_size(pos2(row.max.x - 16.0, row.center().y), vec2(22.0, 22.0)), Id::unique(("rrm", gi, i)), Icon::Close, "Kaldır", false).clicked() {
                remove = Some(i);
            }
            ui.add_space(4.0);
        }
        if let Some(i) = remove {
            list.remove(i);
            app.actions.push(Action::SaveSettings);
        }
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let resp = widgets::field_font(ui, &mut app.settings_ui.rule_inputs[gi], "Bash(cargo test)", w - 90.0, false, theme::mono(12.5));
            let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if widgets::button_ex(ui, "Ekle", Tone::Secondary, Some(Icon::Plus), 32.0).clicked() || enter {
                let text = app.settings_ui.rule_inputs[gi].trim().to_string();
                match Rule::parse(&text, *b) {
                    Some(rule) => {
                        let f = rule.format();
                        let list = match b {
                            Behavior::Allow => &mut app.settings.allow,
                            Behavior::Ask => &mut app.settings.ask,
                            Behavior::Deny => &mut app.settings.deny,
                        };
                        if !list.contains(&f) {
                            list.push(f);
                        }
                        app.settings_ui.rule_inputs[gi].clear();
                        app.actions.push(Action::SaveSettings);
                    }
                    None => app.actions.push(Action::Toast("Kural anlaşılamadı. Örnek: Bash(npm test)".into(), ToastKind::Error)),
                }
            }
        });
        ui.add_space(16.0);
    }
    // Proje ve oturum kuralları (salt okunur)
    if !app.project_rules.is_empty() || !app.session_allow.is_empty() {
        widgets::divider(ui);
        label(ui, "Bu projeden ve bu oturumdan gelen kurallar");
        for r in app.project_rules.iter().chain(app.session_allow.iter()) {
            let b = match r.behavior {
                Behavior::Allow => "izin",
                Behavior::Ask => "sor",
                Behavior::Deny => "engel",
            };
            ui.label(egui::RichText::new(format!("{b}  {}", r.format())).font(theme::mono(12.0)).color(theme::TEXT));
        }
        widgets::hint(ui, "Proje kuralları .opencrow/settings.json ya da .claude/settings.json dosyalarından okunur; \"Hep izin ver\" dediğin kurallar oraya yazılır.");
    }
}

// ── MCP ──────────────────────────────────────────────────────────────────

fn mcp(app: &mut App, ui: &mut Ui) {
    let ctx = ui.ctx().clone();
    let w = ui.available_width();
    let servers = app.mcp.snapshot();
    if servers.is_empty() {
        widgets::hint(ui, "Bağlı sunucu yok.");
    }
    for s in &servers {
        let open = app.settings_ui.mcp_open.as_deref() == Some(s.name.as_str());
        let (r, resp) = ui.allocate_exact_size(vec2(w, 46.0), Sense::click());
        let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
        let h = ctx.animate_bool_with_time(Id::unique(("mcps", &s.name)), resp.hovered(), 0.12);
        let p = ui.painter();
        p.rect_filled(r, CornerRadius::same(theme::R_MD), theme::mix(theme::INK2, theme::INK3, h.max(if open { 1.0 } else { 0.0 })));
        let c = pos2(r.min.x + 18.0, r.center().y);
        match &s.state {
            ServerState::Connecting => { theme::spinner(p, c, 5.0, app.now, 0.0); }
            ServerState::Ready => { p.circle_filled(c, 4.0, theme::OK); }
            ServerState::Failed(_) => { p.circle_filled(c, 4.0, theme::ERR); }
        }
        p.text(pos2(r.min.x + 34.0, r.min.y + 16.0), Align2::LEFT_CENTER, &s.name, theme::strong(13.0), theme::BONE);
        let sub = match &s.state {
            ServerState::Connecting => format!("{} · bağlanıyor", s.transport),
            ServerState::Ready => format!("{} · {} araç", s.transport, s.tools.len()),
            ServerState::Failed(e) => format!("{} · {}", s.transport, e),
        };
        let sf = theme::body(11.5);
        p.text(pos2(r.min.x + 34.0, r.min.y + 32.0), Align2::LEFT_CENTER, theme::elide(&ctx, &sub, &sf, w - 60.0), sf, if matches!(s.state, ServerState::Failed(_)) { theme::ERR } else { theme::MUTED });
        if resp.clicked() {
            app.settings_ui.mcp_open = if open { None } else { Some(s.name.clone()) };
        }
        if open {
            ui.add_space(4.0);
            for t in &s.tools {
                ui.horizontal(|ui| {
                    ui.add_space(34.0);
                    ui.label(egui::RichText::new(&t.name).font(theme::mono(12.0)).color(theme::TEXT));
                    let d = t.description.lines().next().unwrap_or("");
                    ui.label(egui::RichText::new(theme::elide(&ctx, d, &theme::body(11.5), w - 260.0)).font(theme::body(11.5)).color(theme::FAINT));
                });
            }
        }
        ui.add_space(6.0);
    }
    ui.add_space(12.0);
    label(ui, "Genel yapılandırma");
    widgets::hint(ui, "Claude Desktop ve Cursor ile aynı biçim: mcpServers altında command/args/env (stdio) ya da url/headers (HTTP).");
    ui.add_space(6.0);
    let buf = app.settings_ui.mcp_buf.get_or_insert_with(|| app.settings.mcp_json.clone());
    widgets::multiline_field(ui, buf, "{ \"mcpServers\": { } }", w, 12, true);
    let parse = serde_json::from_str::<serde_json::Value>(buf);
    let changed = *buf != app.settings.mcp_json;
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        match &parse {
            Ok(v) if v.get("mcpServers").map(|m| m.is_object()).unwrap_or(false) => {
                ui.add_enabled_ui(changed, |ui| {
                    if widgets::button_ex(ui, "Kaydet ve bağlan", Tone::Primary, Some(Icon::Plug), 32.0).clicked() {
                        app.settings.mcp_json = app.settings_ui.mcp_buf.clone().unwrap_or_default();
                        app.actions.push(Action::SaveSettings);
                        app.actions.push(Action::ReloadMcp);
                    }
                });
            }
            Ok(_) => {
                ui.label(egui::RichText::new("Kökte \"mcpServers\" nesnesi olmalı").font(theme::body(12.0)).color(theme::WARN));
            }
            Err(e) => {
                ui.label(egui::RichText::new(format!("JSON hatası: {e}")).font(theme::body(12.0)).color(theme::ERR));
            }
        }
        if widgets::button_ex(ui, "Yeniden bağlan", Tone::Ghost, Some(Icon::Refresh), 32.0).clicked() {
            app.actions.push(Action::ReloadMcp);
        }
    });
    ui.add_space(10.0);
    widgets::hint(ui, "Örnek: { \"mcpServers\": { \"fs\": { \"command\": \"npx\", \"args\": [\"-y\", \"@modelcontextprotocol/server-filesystem\", \".\"] } } }");
}

// ── Beceriler ────────────────────────────────────────────────────────────

fn skills(app: &mut App, ui: &mut Ui) {
    let ctx = ui.ctx().clone();
    let w = ui.available_width();
    if app.skills.is_empty() {
        widgets::hint(ui, "Yüklü beceri yok.");
    }
    let list = app.skills.clone();
    for s in &list {
        let (r, resp) = ui.allocate_exact_size(vec2(w, 52.0), Sense::click());
        let resp = resp.on_hover_cursor(CursorIcon::PointingHand).on_hover_text("Tıkla: SKILL.md dosyasını aç");
        let h = ctx.animate_bool_with_time(Id::unique(("skill", &s.name)), resp.hovered(), 0.12);
        let p = ui.painter();
        p.rect_filled(r, CornerRadius::same(theme::R_MD), theme::mix(theme::INK2, theme::INK3, h));
        theme::icon(p, Rect::from_center_size(pos2(r.min.x + 20.0, r.center().y), vec2(14.0, 14.0)), Icon::Bolt, theme::MUTED);
        p.text(pos2(r.min.x + 38.0, r.min.y + 17.0), Align2::LEFT_CENTER, format!("/{}", s.name), theme::mono(12.5), theme::BONE);
        let df = theme::body(11.5);
        p.text(pos2(r.min.x + 38.0, r.min.y + 35.0), Align2::LEFT_CENTER, theme::elide(&ctx, &s.description, &df, w - 60.0), df, theme::MUTED);
        if resp.clicked() {
            app.actions.push(Action::OpenFile(s.source.clone()));
            app.actions.push(Action::CloseOverlay);
        }
        ui.add_space(6.0);
    }
    ui.add_space(10.0);
    widgets::hint(ui, "Beceri eklemek için bir klasöre SKILL.md koy: projede .opencrow/skills/<ad>/, .claude/skills/<ad>/ ya da .agents/skills/<ad>/; her projede geçerli olsun istiyorsan genel beceri klasörüne.");
    ui.add_space(8.0);
    if widgets::button_ex(ui, "Genel beceri klasörünü aç", Tone::Secondary, Some(Icon::FolderOpen), 30.0).clicked() {
        let dir = config::data_dir().join("skills");
        let _ = std::fs::create_dir_all(&dir);
        let _ = open::that_detached(dir);
    }
}

// ── Kısayollar ───────────────────────────────────────────────────────────

fn shortcuts(ui: &mut Ui) {
    let rows: [(&[&str], &str); 16] = [
        (&["Enter"], "Gönder"),
        (&["Shift", "Enter"], "Yeni satır"),
        (&["Esc"], "Yanıtı durdur, pencereyi kapat"),
        (&["Shift", "Tab"], "Onay modunu değiştir"),
        (&["Ctrl", "K"], "Komut paleti"),
        (&["Ctrl", "N"], "Yeni iz"),
        (&["Ctrl", "O"], "Klasör seç"),
        (&["Ctrl", "B"], "İz listesini aç/kapat"),
        (&["Ctrl", "J"], "Masayı aç/kapat"),
        (&["Ctrl", ","], "Ayarlar"),
        (&["Ctrl", "Shift", "C"], "Son yanıtı kopyala"),
        (&["Y"], "Onay kartında: bir kez izin ver"),
        (&["A"], "Onay kartında: hep izin ver"),
        (&["N"], "Onay kartında: reddet"),
        (&["/"], "Komutlar ve beceriler"),
        (&["@"], "Dosya ekle"),
    ];
    let w = ui.available_width();
    for (keys, what) in rows {
        let (r, _) = ui.allocate_exact_size(vec2(w, 34.0), Sense::hover());
        let p = ui.painter();
        p.hline(r.x_range(), r.max.y, Stroke::new(1.0, theme::line()));
        p.text(pos2(r.min.x, r.center().y), Align2::LEFT_CENTER, what, theme::body(13.0), theme::TEXT);
        let mut x = r.max.x;
        for k in keys.iter().rev() {
            let f = theme::mono(11.5);
            let kw = theme::text_width(ui.ctx(), k, f.clone()) + 16.0;
            let kr = Rect::from_min_size(pos2(x - kw, r.center().y - 11.0), vec2(kw, 22.0));
            p.rect_filled(kr.translate(vec2(0.0, 1.5)), CornerRadius::same(5), theme::INK0);
            p.rect_filled(kr, CornerRadius::same(5), theme::INK3);
            p.rect_stroke(kr, CornerRadius::same(5), Stroke::new(1.0, theme::line_strong()), StrokeKind::Inside);
            p.text(kr.center(), Align2::CENTER_CENTER, *k, f, theme::BONE);
            x -= kw + 6.0;
        }
    }
}

// ── Hakkında ─────────────────────────────────────────────────────────────

fn about(app: &mut App, ui: &mut Ui) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 120.0), Sense::hover());
    let p = ui.painter();
    let flap = (((app.now * 1.4).sin() as f32) * 0.5 + 0.5) * 0.3 * app.motion();
    theme::crow_mark(p, pos2(r.min.x + 50.0, r.center().y), 70.0, theme::BONE, flap, theme::sheen(app.now as f32 * 0.1));
    p.text(pos2(r.min.x + 110.0, r.center().y - 16.0), Align2::LEFT_CENTER, "Open Crow", theme::display(26.0), theme::BONE);
    p.text(pos2(r.min.x + 110.0, r.center().y + 14.0), Align2::LEFT_CENTER, format!("Sürüm {} · Rust ile yazıldı · MIT lisansı", env!("CARGO_PKG_VERSION")), theme::body(12.5), theme::MUTED);
    if app.motion() > 0.0 {
        ui.ctx().request_repaint();
    }
    ui.add_space(8.0);
    widgets::hint(ui, "Open Crow, kendi API anahtarınla çalışan yerel bir kodlama ajanıdır. Konuşmaların ve ayarların yalnızca bu bilgisayarda durur; istekler yalnızca seçtiğin sağlayıcıya gider.");
    ui.add_space(14.0);
    let dir = config::data_dir();
    label(ui, "Veri klasörü");
    ui.label(egui::RichText::new(dir.to_string_lossy()).font(theme::mono(12.0)).color(theme::TEXT));
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        if widgets::button_ex(ui, "Klasörü aç", Tone::Secondary, Some(Icon::FolderOpen), 30.0).clicked() {
            let _ = open::that_detached(&dir);
        }
    });
    ui.add_space(14.0);
    label(ui, "Anahtarlar");
    widgets::hint(ui, "API anahtarları Windows Kimlik Bilgisi Yöneticisi'nde \"open-crow\" hizmet adıyla saklanır; ayar dosyasına yazılmaz.");
}
