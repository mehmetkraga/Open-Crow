//! Pencere iskeleti: kendi başlık çubuğumuz, kenarlardan boyutlandırma, kayan paneller,
//! paneller arası sürüklenebilir ayraçlar ve bildirimler.

use egui::{Align2, CornerRadius, CursorIcon, Id, Rect, ResizeDirection, Sense, Stroke, Ui, UiBuilder, ViewportCommand, pos2, vec2};

use super::widgets;
use crate::app::{Action, App, Overlay, ToastKind};
use crate::theme::{self, Icon};

pub fn draw(app: &mut App, ui: &mut Ui) {
    let full = ui.max_rect();
    let ctx = ui.ctx().clone();
    ui.painter().rect_filled(full, CornerRadius::ZERO, theme::INK0);

    let title = Rect::from_min_size(full.min, vec2(full.width(), theme::TITLE_H));
    let body = Rect::from_min_max(pos2(full.min.x, title.max.y), full.max);

    // Panel genişlikleri yumuşak açılıp kapanır; içerik kendi genişliğinde kalır, yalnızca kayar
    let m = app.motion();
    let dur = 0.24 * m.max(0.01);
    let rail_t = theme::ease_out(ctx.animate_bool_with_time(Id::unique("rail-open"), app.settings.show_rail, dur));
    let desk_t = theme::ease_out(ctx.animate_bool_with_time(Id::unique("desk-open"), app.settings.show_desk, dur));
    let max_side = (body.width() - 440.0).max(0.0);
    let rail_full = app.settings.rail_width.clamp(200.0, 380.0);
    let desk_full = app.settings.desk_width.clamp(320.0, 820.0).min((max_side - rail_full * rail_t).max(300.0));
    let rail_w = rail_full * rail_t;
    let desk_w = desk_full * desk_t;

    let rail_vis = Rect::from_min_max(body.min, pos2(body.min.x + rail_w, body.max.y));
    let desk_vis = Rect::from_min_max(pos2(body.max.x - desk_w, body.min.y), body.max);
    let center = Rect::from_min_max(pos2(rail_vis.max.x, body.min.y), pos2(desk_vis.min.x, body.max.y));

    if rail_w > 0.5 {
        let inner = Rect::from_min_size(pos2(rail_vis.max.x - rail_full, body.min.y), vec2(rail_full, body.height()));
        let mut child = ui.new_child(UiBuilder::new().id_salt("rail").max_rect(inner));
        child.set_clip_rect(rail_vis);
        super::rail::draw(app, &mut child, inner);
        ui.painter().vline(rail_vis.max.x, body.y_range(), Stroke::new(1.0, theme::line()));
        if let Some(w) = splitter(ui, Id::unique("split-rail"), rail_vis.max.x, body, true) {
            app.settings.rail_width = (app.settings.rail_width + w).clamp(200.0, 380.0);
        }
    }
    if desk_w > 0.5 {
        let inner = Rect::from_min_size(pos2(desk_vis.min.x, body.min.y), vec2(desk_full, body.height()));
        let mut child = ui.new_child(UiBuilder::new().id_salt("desk").max_rect(inner));
        child.set_clip_rect(desk_vis);
        super::desk::draw(app, &mut child, inner);
        ui.painter().vline(desk_vis.min.x, body.y_range(), Stroke::new(1.0, theme::line()));
        if let Some(w) = splitter(ui, Id::unique("split-desk"), desk_vis.min.x, body, false) {
            app.settings.desk_width = (app.settings.desk_width - w).clamp(320.0, 820.0);
        }
    }

    {
        let mut child = ui.new_child(UiBuilder::new().id_salt("center").max_rect(center));
        child.set_clip_rect(center);
        super::trace::draw(app, &mut child, center);
    }

    title_bar(app, ui, title);
    toasts(app, ui, center);

    match app.overlay {
        Overlay::Palette => super::palette::draw(app, ui, full),
        Overlay::Settings => super::settings::draw(app, ui, body),
        Overlay::None => {}
    }

    resize_edges(ui, full);
}

/// Panel ayracı: üzerine gelince ince bir kemik çizgi belirir, sürüklenince genişlik değişir.
fn splitter(ui: &mut Ui, id: Id, x: f32, body: Rect, rail_side: bool) -> Option<f32> {
    let rect = Rect::from_min_max(pos2(x - 3.0, body.min.y), pos2(x + 3.0, body.max.y));
    let r = ui.interact(rect, id, Sense::drag()).on_hover_cursor(CursorIcon::ResizeHorizontal);
    let h = ui.ctx().animate_bool_with_time(id.with("h"), r.hovered() || r.dragged(), 0.15);
    if h > 0.01 {
        ui.painter().vline(x, body.y_range(), Stroke::new(1.5, theme::bone_a((h * 80.0) as u8)));
    }
    let _ = rail_side;
    if r.dragged() {
        let d = r.drag_delta().x;
        if d != 0.0 {
            return Some(d);
        }
    }
    None
}

fn title_bar(app: &mut App, ui: &mut Ui, rect: Rect) {
    let ctx = ui.ctx().clone();
    let p = ui.painter().clone();
    p.rect_filled(rect, CornerRadius::ZERO, theme::INK1);
    p.hline(rect.x_range(), rect.max.y - 0.5, Stroke::new(1.0, theme::line()));

    // Sürükleme ve çift tıklama zemini (düğmelerden önce kaydedilir, düğmeler üstte kalır)
    let drag = ui.interact(rect, Id::unique("title-drag"), Sense::click_and_drag());
    if drag.drag_started() {
        ctx.send_viewport_cmd(ViewportCommand::StartDrag);
    }
    let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
    if drag.double_clicked() {
        ctx.send_viewport_cmd(ViewportCommand::Maximized(!maximized));
    }

    // Sol: karga işareti + ad
    let busy = app.busy();
    let flap = if busy { ((app.now * 9.0).sin() as f32 * 0.5 + 0.5) * app.motion() } else { 0.0 };
    let glint = if busy { theme::sheen(app.now as f32 * 0.25) } else { theme::INK1 };
    theme::crow_mark(&p, pos2(rect.min.x + 24.0, rect.center().y), 21.0, theme::BONE, flap, glint);
    p.text(pos2(rect.min.x + 42.0, rect.center().y + 0.5), Align2::LEFT_CENTER, "Open Crow", theme::display(15.5), theme::BONE);

    // Çalışma klasörü kırıntısı
    let x0 = rect.min.x + 42.0 + theme::text_width(&ctx, "Open Crow", theme::display(15.5)) + 16.0;
    let ws = app.workspace();
    let label = ws.as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "Klasör seç".into());
    let font = theme::body(12.5);
    let w = theme::text_width(&ctx, &label, font.clone()).min(220.0) + 38.0;
    let crumb = Rect::from_min_size(pos2(x0, rect.center().y - 12.0), vec2(w, 24.0));
    let cr = ui.interact(crumb, Id::unique("crumb"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    let cr = match &ws {
        Some(p) => cr.on_hover_text(format!("{}\nTıkla: başka klasör seç", p.display())),
        None => cr.on_hover_text("Çalışma klasörü seç (Ctrl+O)"),
    };
    let h = ctx.animate_bool_with_time(Id::unique("crumb-h"), cr.hovered(), 0.12);
    p.rect_filled(crumb, CornerRadius::same(7), theme::mix(theme::INK2, theme::INK3, h));
    p.rect_stroke(crumb, CornerRadius::same(7), Stroke::new(1.0, theme::line()), egui::StrokeKind::Inside);
    theme::icon(&p, Rect::from_center_size(pos2(crumb.min.x + 14.0, crumb.center().y), vec2(14.0, 14.0)), Icon::Folder, if ws.is_some() { theme::TEXT } else { theme::FAINT });
    let shown = theme::elide(&ctx, &label, &font, 220.0);
    p.text(pos2(crumb.min.x + 26.0, crumb.center().y), Align2::LEFT_CENTER, shown, font, if ws.is_some() { theme::TEXT } else { theme::MUTED });
    if cr.clicked() {
        app.actions.push(Action::PickFolder);
    }

    // Orta: iz başlığı
    let title = app.session().title.clone();
    let tfont = theme::strong(13.0);
    let right_reserved = 46.0 * 3.0 + 4.0 * 34.0 + 20.0;
    let avail = (rect.max.x - right_reserved) - (crumb.max.x + 20.0);
    if avail > 80.0 {
        let shown = theme::elide(&ctx, &title, &tfont, avail.min(420.0));
        let cx = ((rect.min.x + rect.max.x) / 2.0).clamp(crumb.max.x + 20.0 + avail.min(420.0) / 2.0, rect.max.x - right_reserved - avail.min(420.0) / 2.0);
        p.text(pos2(cx, rect.center().y), Align2::CENTER_CENTER, shown, tfont, theme::MUTED);
    }

    // Sağ: pencere düğmeleri
    let bw = 46.0;
    let mut x = rect.max.x;
    let close = Rect::from_min_max(pos2(x - bw, rect.min.y), pos2(x, rect.max.y - 1.0));
    x -= bw;
    let maxi = Rect::from_min_max(pos2(x - bw, rect.min.y), pos2(x, rect.max.y - 1.0));
    x -= bw;
    let mini = Rect::from_min_max(pos2(x - bw, rect.min.y), pos2(x, rect.max.y - 1.0));
    x -= bw;
    for (r, icon, id, danger) in [
        (mini, Icon::Minimize, "win-min", false),
        (maxi, if maximized { Icon::Restore } else { Icon::Maximize }, "win-max", false),
        (close, Icon::Close, "win-close", true),
    ] {
        let resp = ui.interact(r, Id::unique(id), Sense::click());
        let hh = ctx.animate_bool_with_time(Id::unique(id).with("h"), resp.hovered(), 0.1);
        if hh > 0.0 {
            let bg = if danger { theme::with_alpha(theme::ERR, hh * 0.85) } else { theme::with_alpha(theme::INK4, hh) };
            p.rect_filled(r, CornerRadius::ZERO, bg);
        }
        let c = if danger && hh > 0.5 { theme::BONE } else { theme::mix(theme::MUTED, theme::BONE, hh) };
        theme::icon(&p, Rect::from_center_size(r.center(), vec2(13.0, 13.0)), icon, c);
        if resp.clicked() {
            match id {
                "win-min" => ctx.send_viewport_cmd(ViewportCommand::Minimized(true)),
                "win-max" => ctx.send_viewport_cmd(ViewportCommand::Maximized(!maximized)),
                _ => ctx.send_viewport_cmd(ViewportCommand::Close),
            }
        }
    }

    // Araç düğmeleri
    x -= 10.0;
    let tools: [(Icon, &str, Action, bool); 4] = [
        (Icon::Gear, "Ayarlar  (Ctrl+,)", Action::OpenSettings(None), app.overlay == Overlay::Settings),
        (Icon::Desk, "Masa  (Ctrl+J)", Action::ToggleDesk, app.settings.show_desk),
        (Icon::Search, "Komut paleti  (Ctrl+K)", Action::OpenPalette, app.overlay == Overlay::Palette),
        (Icon::Rail, "İz listesi  (Ctrl+B)", Action::ToggleRail, app.settings.show_rail),
    ];
    for (icon, tip, action, active) in tools {
        let r = Rect::from_center_size(pos2(x - 16.0, rect.center().y), vec2(30.0, 30.0));
        x -= 34.0;
        if widgets::icon_button_at(ui, r, Id::unique(tip), icon, tip, active).clicked() {
            app.actions.push(action);
        }
    }
}

fn toasts(app: &mut App, ui: &mut Ui, area: Rect) {
    let p = ui.painter().clone();
    let ctx = ui.ctx().clone();
    let mut y = area.max.y - 18.0;
    let n = app.toasts.len();
    for (i, t) in app.toasts.iter().enumerate().rev() {
        let age = (app.now - t.born) as f32;
        let left = t.ttl as f32 - age;
        let a_in = theme::ease_out(age / 0.22);
        let a_out = (left / 0.35).clamp(0.0, 1.0);
        let a = (a_in * a_out).clamp(0.0, 1.0);
        if a <= 0.0 {
            continue;
        }
        let font = theme::body(12.5);
        let tw = theme::text_width(&ctx, &t.text, font.clone()).min(area.width() - 120.0);
        let w = tw + 44.0;
        let h = 34.0;
        let x = area.center().x - w / 2.0;
        let slide = (1.0 - a_in) * 10.0;
        let r = Rect::from_min_size(pos2(x, y - h + slide), vec2(w, h));
        let shadow = r.expand(6.0).translate(vec2(0.0, 4.0));
        p.rect_filled(shadow, CornerRadius::same(16), egui::Color32::from_black_alpha((70.0 * a) as u8));
        p.rect_filled(r, CornerRadius::same(12), theme::with_alpha(theme::INK3, a));
        p.rect_stroke(r, CornerRadius::same(12), Stroke::new(1.0, theme::with_alpha(theme::line_strong(), a)), egui::StrokeKind::Inside);
        let dot = match t.kind {
            ToastKind::Info => theme::bone_a(180),
            ToastKind::Ok => theme::OK,
            ToastKind::Error => theme::ERR,
        };
        p.circle_filled(pos2(r.min.x + 16.0, r.center().y), 3.5, theme::with_alpha(dot, a));
        let shown = theme::elide(&ctx, &t.text, &font, tw);
        p.text(pos2(r.min.x + 28.0, r.center().y), Align2::LEFT_CENTER, shown, font, theme::with_alpha(theme::BONE, a));
        y -= h + 8.0;
        let _ = (i, n);
    }
}

/// Kenarlıksız pencereyi kenarlarından boyutlandırma.
fn resize_edges(ui: &mut Ui, full: Rect) {
    let ctx = ui.ctx().clone();
    if ctx.input(|i| i.viewport().maximized.unwrap_or(false)) {
        return;
    }
    let e = 5.0;
    let c = 10.0;
    let zones: [(Rect, ResizeDirection, CursorIcon); 8] = [
        (Rect::from_min_max(full.min, full.min + vec2(c, c)), ResizeDirection::NorthWest, CursorIcon::ResizeNorthWest),
        (Rect::from_min_max(pos2(full.max.x - c, full.min.y), pos2(full.max.x, full.min.y + c)), ResizeDirection::NorthEast, CursorIcon::ResizeNorthEast),
        (Rect::from_min_max(pos2(full.min.x, full.max.y - c), pos2(full.min.x + c, full.max.y)), ResizeDirection::SouthWest, CursorIcon::ResizeSouthWest),
        (Rect::from_min_max(full.max - vec2(c, c), full.max), ResizeDirection::SouthEast, CursorIcon::ResizeSouthEast),
        (Rect::from_min_max(pos2(full.min.x + c, full.min.y), pos2(full.max.x - c, full.min.y + e)), ResizeDirection::North, CursorIcon::ResizeVertical),
        (Rect::from_min_max(pos2(full.min.x + c, full.max.y - e), pos2(full.max.x - c, full.max.y)), ResizeDirection::South, CursorIcon::ResizeVertical),
        (Rect::from_min_max(pos2(full.min.x, full.min.y + c), pos2(full.min.x + e, full.max.y - c)), ResizeDirection::West, CursorIcon::ResizeHorizontal),
        (Rect::from_min_max(pos2(full.max.x - e, full.min.y + c), pos2(full.max.x, full.max.y - c)), ResizeDirection::East, CursorIcon::ResizeHorizontal),
    ];
    for (i, (r, dir, cursor)) in zones.into_iter().enumerate() {
        let resp = ui.interact(r, Id::unique(("resize", i)), Sense::drag()).on_hover_cursor(cursor);
        if resp.drag_started() {
            ctx.send_viewport_cmd(ViewportCommand::BeginResize(dir));
        }
    }
    // Pencere çerçevesi: 1 px kenar
    ui.painter().rect_stroke(full, CornerRadius::ZERO, Stroke::new(1.0, theme::line_strong()), egui::StrokeKind::Inside);
}
