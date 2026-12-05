//! Sohbet izi: her mesaj ve araç çağrısı dikey bir çizgi (omurga) üzerinde bir düğümdür.
//! Ajan çalışırken omurganın ucunda yanardöner bir ışık akar.

use egui::{Align2, Color32, CornerRadius, CursorIcon, Id, Label, Margin, Rect, ScrollArea, Sense, Shape, Stroke, StrokeKind, Ui, UiBuilder, pos2, vec2};
use similar::{ChangeTag, TextDiff};

use super::markdown;
use super::widgets::{self, Tone};
use crate::agent::tools;
use crate::agent::Approval;
use crate::app::{Action, App};
use crate::model::{Message, Role, ToolCall, ToolStatus};
use crate::theme::{self, Icon};

const SPINE_DX: f32 = 11.0;
const CONTENT_DX: f32 = 34.0;

#[derive(Clone, Copy, PartialEq)]
enum Node {
    User,
    Assistant,
    Tool(ToolStatus),
    Note,
    Live,
}

pub fn draw(app: &mut App, ui: &mut Ui, rect: Rect) {
    let ctx = ui.ctx().clone();
    let composer_h: f32 = ctx.data(|d| d.get_temp(Id::unique("composer-h"))).unwrap_or(132.0);
    let col_w = (rect.width() - 56.0).clamp(280.0, 820.0);
    let col_x = rect.center().x - col_w / 2.0;
    let trace_rect = Rect::from_min_max(rect.min, pos2(rect.max.x, rect.max.y - composer_h));

    let empty = app.session().is_empty() && !app.busy_here();
    if empty {
        super::composer::welcome(app, ui, trace_rect, col_x, col_w);
    } else {
        let mut child = ui.new_child(UiBuilder::new().id_salt(("trace", app.cur.clone())).max_rect(trace_rect));
        child.set_clip_rect(trace_rect);
        conversation(app, &mut child, trace_rect, col_x, col_w);
        // Üst ve alt kenarda içerik yumuşakça kaybolur
        fade_edge(ui, Rect::from_min_size(trace_rect.min, vec2(trace_rect.width(), 18.0)), true);
    }

    let comp_rect = Rect::from_min_max(pos2(rect.min.x, rect.max.y - composer_h), rect.max);
    let used = super::composer::draw(app, ui, comp_rect, col_x, col_w);
    if (used - composer_h).abs() > 0.5 {
        ctx.data_mut(|d| d.insert_temp(Id::unique("composer-h"), used));
        ctx.request_repaint();
    }
}

fn fade_edge(ui: &Ui, rect: Rect, top: bool) {
    let p = ui.painter();
    let steps = 6;
    for i in 0..steps {
        let t = i as f32 / steps as f32;
        let h = rect.height() / steps as f32;
        let y = if top { rect.min.y + h * i as f32 } else { rect.max.y - h * (i + 1) as f32 };
        let a = if top { 1.0 - t } else { t };
        p.rect_filled(Rect::from_min_size(pos2(rect.min.x, y), vec2(rect.width(), h + 0.5)), CornerRadius::ZERO, theme::with_alpha(theme::INK0, a * 0.9));
    }
}

fn conversation(app: &mut App, ui: &mut Ui, rect: Rect, col_x: f32, col_w: f32) {
    let ctx = ui.ctx().clone();
    let session = app.session().clone();
    let live_here = app.busy_here();
    let stick = std::mem::replace(&mut app.scroll_to_bottom, false);

    let sa = ScrollArea::vertical().id_salt(("trace-scroll", session.id.clone())).auto_shrink([false, false]).stick_to_bottom(true);
    let out = sa.show(ui, |ui| {
        ui.set_width(rect.width());
        ui.add_space(26.0);
        let mut nodes: Vec<(f32, Node)> = Vec::new();
        let content_x = col_x + CONTENT_DX;
        let content_w = col_w - CONTENT_DX;
        let msgs = &session.messages;
        let start = 0;
        let mut i = start;
        let last_user = msgs.iter().rposition(|m| m.role == Role::User);
        let final_assistant = msgs.iter().rposition(|m| m.role == Role::Assistant && !m.content.trim().is_empty());
        let mut turn = 0usize;
        while i < msgs.len() {
            let m = &msgs[i];
            let alpha = appear(app, &m.id);
            match m.role {
                Role::User => {
                    turn += 1;
                    if turn > 1 {
                        ui.add_space(18.0);
                    }
                    if session.summary.is_some() && i == session.summary_upto {
                        summary_marker(ui, content_x, content_w);
                    }
                    let y = block(ui, content_x, content_w, alpha, |ui| user_message(app, ui, m, content_w));
                    nodes.push((y, Node::User));
                    ui.add_space(14.0);
                }
                Role::Assistant => {
                    if m.reasoning.is_some() || !m.content.trim().is_empty() {
                        let is_final = Some(i) == final_assistant && !live_here;
                        let y = block(ui, content_x, content_w, alpha, |ui| assistant_message(app, ui, m, content_w, is_final, Some(i) > last_user));
                        nodes.push((y, Node::Assistant));
                        ui.add_space(10.0);
                    }
                    for call in &m.tool_calls {
                        let result = msgs[i + 1..].iter().take_while(|r| r.role == Role::Tool).find(|r| r.tool_call_id.as_deref() == Some(&call.id));
                        let status = match result {
                            Some(r) => r.tool_status.unwrap_or(ToolStatus::Done),
                            None if live_here => {
                                if app.approval.as_ref().map(|a| a.call.id == call.id).unwrap_or(false) {
                                    ToolStatus::Waiting
                                } else {
                                    ToolStatus::Running
                                }
                            }
                            None => ToolStatus::Cancelled,
                        };
                        let y = block(ui, content_x, content_w, alpha, |ui| tool_card(app, ui, call, result, status, content_w, &session.workspace));
                        nodes.push((y, Node::Tool(status)));
                        ui.add_space(6.0);
                    }
                    if !m.tool_calls.is_empty() {
                        ui.add_space(6.0);
                    }
                }
                Role::Tool => {}
                Role::System => {
                    let y = block(ui, content_x, content_w, alpha, |ui| note(app, ui, m, content_w));
                    nodes.push((y, Node::Note));
                    ui.add_space(10.0);
                }
            }
            i += 1;
        }

        if live_here {
            let y = block(ui, content_x, content_w, 1.0, |ui| live_block(app, ui, content_w));
            nodes.push((y, Node::Live));
        }
        ui.add_space(40.0);
        if stick {
            ui.scroll_to_cursor(Some(egui::Align::BOTTOM));
        }
        spine(app, ui, col_x + SPINE_DX, &nodes, live_here);
    });

    // En alta dönüş düğmesi
    let state = out.state;
    let max_off = (out.content_size.y - out.inner_rect.height()).max(0.0);
    let away = max_off - state.clamped_offset().y > 160.0;
    let t = ctx.animate_bool_with_time(Id::unique("jump-bottom"), away, 0.18);
    if t > 0.01 {
        let c = pos2(rect.center().x, rect.max.y - 26.0 + (1.0 - t) * 12.0);
        let r = Rect::from_center_size(c, vec2(34.0, 34.0));
        let resp = ui.interact(r, Id::unique("jump-btn"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand).on_hover_text("En alta git");
        let p = ui.painter();
        p.circle_filled(c, 17.0, theme::with_alpha(theme::INK3, t));
        p.circle_stroke(c, 17.0, Stroke::new(1.0, theme::with_alpha(theme::line_strong(), t)));
        let ir = Rect::from_center_size(c, vec2(14.0, 14.0));
        // aşağı ok: Send simgesini ters çiz
        let col = theme::with_alpha(if resp.hovered() { theme::BONE } else { theme::TEXT }, t);
        p.line_segment([ir.center_top(), ir.center_bottom()], Stroke::new(1.5, col));
        p.line_segment([ir.center_bottom(), ir.center_bottom() + vec2(-4.0, -4.0)], Stroke::new(1.5, col));
        p.line_segment([ir.center_bottom(), ir.center_bottom() + vec2(4.0, -4.0)], Stroke::new(1.5, col));
        if resp.clicked() {
            app.scroll_to_bottom = true;
        }
    }
}

/// Mesajın ilk görünüşünde 0→1 opaklık.
fn appear(app: &mut App, id: &str) -> f32 {
    let now = app.now;
    let t0 = *app.appear.entry(id.to_string()).or_insert(-10.0);
    let m = app.motion();
    if m <= 0.0 {
        return 1.0;
    }
    let a = theme::ease_out(((now - t0) as f32) / (0.32 / m.max(0.3)));
    a
}

/// İçeriği sütuna yerleştirir; düğüm için ilk satırın ortasını döndürür.
fn block(ui: &mut Ui, x: f32, w: f32, alpha: f32, f: impl FnOnce(&mut Ui)) -> f32 {
    let top = ui.cursor().min.y;
    let r = Rect::from_min_size(pos2(x, top), vec2(w, 1.0e6));
    ui.scope_builder(UiBuilder::new().max_rect(r), |ui| {
        if alpha < 1.0 {
            ui.multiply_opacity(alpha);
            ui.ctx().request_repaint();
        }
        f(ui);
    });
    top + 12.0
}

fn spine(app: &App, ui: &mut Ui, x: f32, nodes: &[(f32, Node)], live: bool) {
    if nodes.is_empty() {
        return;
    }
    let p = ui.painter();
    let first = nodes[0].0;
    let last = nodes[nodes.len() - 1].0;
    p.vline(x, first..=last, Stroke::new(1.0, theme::line_strong()));
    if live && nodes.len() >= 2 {
        // Omurganın son parçasında akan ışık
        let a = nodes[nodes.len() - 2].0;
        let b = last;
        let seg = 9;
        let t = (app.now as f32 * 0.9).fract();
        for k in 0..seg {
            let f0 = k as f32 / seg as f32;
            let f1 = (k as f32 + 0.6) / seg as f32;
            let glow = 1.0 - ((f0 - t).rem_euclid(1.0) * 1.6).min(1.0);
            p.line_segment([pos2(x, a + (b - a) * f0), pos2(x, a + (b - a) * f1)], Stroke::new(1.6, theme::sheen_a(f0 + app.now as f32 * 0.1, 0.25 + glow * 0.75)));
        }
    }
    for (y, n) in nodes {
        let c = pos2(x, *y);
        match n {
            Node::User => {
                p.circle_filled(c, 5.5, theme::INK0);
                p.circle_stroke(c, 5.0, Stroke::new(1.5, theme::BONE));
            }
            Node::Assistant => {
                p.circle_filled(c, 4.0, theme::INK0);
                p.circle_filled(c, 3.2, theme::BONE);
            }
            Node::Note => {
                p.circle_filled(c, 3.5, theme::INK0);
                p.hline(x - 3.0..=x + 3.0, c.y, Stroke::new(1.5, theme::MUTED));
            }
            Node::Tool(st) => {
                let r = Rect::from_center_size(c, vec2(7.0, 7.0));
                p.rect_filled(r.expand(1.5), CornerRadius::same(2), theme::INK0);
                let (fill, edge) = match st {
                    ToolStatus::Running => (theme::sheen(app.now as f32 * 0.4), theme::sheen(app.now as f32 * 0.4)),
                    ToolStatus::Waiting => (theme::WARN, theme::WARN),
                    ToolStatus::Done => (theme::INK4, theme::MUTED),
                    ToolStatus::Error => (theme::with_alpha(theme::ERR, 0.4), theme::ERR),
                    ToolStatus::Denied => (theme::INK2, theme::WARN),
                    ToolStatus::Cancelled => (theme::INK2, theme::FAINT),
                };
                p.rect_filled(r, CornerRadius::same(2), fill);
                p.rect_stroke(r, CornerRadius::same(2), Stroke::new(1.0, edge), StrokeKind::Inside);
            }
            Node::Live => {
                let pulse = ((app.now * 3.0).sin() as f32 * 0.5 + 0.5) * app.motion();
                p.circle_filled(c, 7.0 + pulse * 3.0, theme::sheen_a(app.now as f32 * 0.2, 0.12 * (1.0 - pulse * 0.5)));
                p.circle_filled(c, 4.0, theme::sheen(app.now as f32 * 0.2));
            }
        }
    }
}

fn summary_marker(ui: &mut Ui, x: f32, w: f32) {
    let (r, _) = ui.allocate_exact_size(vec2(w, 26.0), Sense::hover());
    let _ = x;
    let p = ui.painter();
    p.hline(r.min.x..=r.max.x, r.center().y, Stroke::new(1.0, theme::line()));
    let label = "  bu noktadan öncesi özetlendi  ";
    let tw = theme::text_width(ui.ctx(), label, theme::body(11.0));
    let lr = Rect::from_center_size(r.center(), vec2(tw, 18.0));
    p.rect_filled(lr, CornerRadius::same(9), theme::INK0);
    p.text(r.center(), Align2::CENTER_CENTER, label, theme::body(11.0), theme::FAINT);
}

fn user_message(app: &mut App, ui: &mut Ui, m: &Message, w: f32) {
    let ctx = ui.ctx().clone();
    let font = theme::body(13.5);
    let max_text = w - 28.0;
    let mut job = egui::text::LayoutJob::simple(m.content.clone(), font, theme::BONE, max_text);
    job.wrap.max_width = max_text;
    let galley = ctx.fonts_mut(|f| f.layout_job(job.clone()));
    let text_w = galley.size().x.max(40.0);
    let att_w = if m.attachments.is_empty() { 0.0 } else { (w - 28.0).min(m.attachments.iter().map(|a| a.name.len() as f32 * 7.0 + 40.0).sum::<f32>()) };
    let card_w = (text_w.max(att_w) + 28.0).min(w);
    let id = Id::unique(("user", m.id.clone()));
    let frame = egui::Frame::new()
        .fill(theme::INK2)
        .stroke(Stroke::new(1.0, theme::line_strong()))
        .corner_radius(CornerRadius { nw: 4, ne: theme::R_LG, sw: theme::R_LG, se: theme::R_LG })
        .inner_margin(Margin::symmetric(14, 10));
    let resp = ui
        .scope(|ui| {
            ui.set_max_width(card_w);
            frame.show(ui, |ui| {
                ui.set_width(card_w - 28.0);
                if !m.attachments.is_empty() {
                    ui.horizontal_wrapped(|ui| {
                        for a in &m.attachments {
                            attachment_chip(ui, &a.name, a.kind == "image");
                        }
                    });
                    ui.add_space(6.0);
                }
                if !m.content.is_empty() {
                    ui.add(Label::new(job).selectable(true));
                }
            })
        })
        .response;
    // Üzerine gelince sağında düzenle / kopyala
    let hovered = ui.rect_contains_pointer(resp.rect.expand2(vec2(80.0, 4.0)));
    let t = ctx.animate_bool_with_time(id.with("h"), hovered, 0.15);
    if t > 0.01 && !app.busy_here() {
        let x = (resp.rect.max.x + 8.0).min(resp.rect.min.x + w - 56.0);
        let y = resp.rect.min.y + 4.0;
        let inside = resp.rect.max.x + 64.0 > resp.rect.min.x + w;
        let base = if inside { pos2(resp.rect.max.x - 60.0, y) } else { pos2(x, y) };
        let r1 = Rect::from_min_size(base, vec2(24.0, 24.0));
        let r2 = Rect::from_min_size(base + vec2(28.0, 0.0), vec2(24.0, 24.0));
        ui.scope(|ui| {
            ui.multiply_opacity(t);
            if widgets::icon_button_at(ui, r1, id.with("edit"), Icon::Pencil, "Düzenle ve yeniden gönder", false).clicked() {
                app.actions.push(Action::EditMessage(m.id.clone()));
            }
            if widgets::icon_button_at(ui, r2, id.with("copy"), Icon::Copy, "Kopyala", false).clicked() {
                app.actions.push(Action::Copy(m.content.clone()));
            }
        });
    }
}

fn attachment_chip(ui: &mut Ui, name: &str, image: bool) {
    let font = theme::body(11.5);
    let tw = theme::text_width(ui.ctx(), name, font.clone()).min(200.0);
    let (r, _) = ui.allocate_exact_size(vec2(tw + 32.0, 24.0), Sense::hover());
    let p = ui.painter();
    p.rect_filled(r, CornerRadius::same(7), theme::INK1);
    p.rect_stroke(r, CornerRadius::same(7), Stroke::new(1.0, theme::line()), StrokeKind::Inside);
    super::filetypes::badge(p, Rect::from_center_size(pos2(r.min.x + 13.0, r.center().y), vec2(14.0, 14.0)), name, if image { super::filetypes::Cat::Image } else { super::filetypes::category(name) }, 0.6);
    p.text(pos2(r.min.x + 25.0, r.center().y), Align2::LEFT_CENTER, theme::elide(ui.ctx(), name, &font, 200.0), font, theme::TEXT);
}

fn assistant_message(app: &mut App, ui: &mut Ui, m: &Message, w: f32, is_final: bool, after_last_user: bool) {
    let id = Id::unique(("asst", m.id.clone()));
    if let Some(r) = &m.reasoning {
        reasoning(app, ui, id, r, false, w);
        if !m.content.trim().is_empty() {
            ui.add_space(8.0);
        }
    }
    if !m.content.trim().is_empty() {
        let blocks = app.md.get(&m.content, app.now);
        let mut cx = markdown::Ctx { hl: &mut app.hl, now: app.now, size: 13.5, code_size: app.settings.code_size, color: theme::TEXT, copied: &mut app.copied };
        ui.scope(|ui| {
            ui.set_max_width(w);
            ui.spacing_mut().item_spacing.y = 2.0;
            markdown::render(ui, &blocks, &mut cx);
        });
    }
    if is_final {
        ui.add_space(6.0);
        meta_line(app, ui, m, id, after_last_user);
    }
}

fn meta_line(app: &mut App, ui: &mut Ui, m: &Message, id: Id, last: bool) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::hover());
    let mut parts: Vec<String> = Vec::new();
    if let Some(model) = &m.model {
        parts.push(model.clone());
    }
    if let Some(ms) = m.elapsed_ms {
        parts.push(widgets::fmt_duration(ms));
    }
    if let Some(u) = &m.usage {
        parts.push(format!("{} → {} token", widgets::fmt_tokens(u.prompt), widgets::fmt_tokens(u.completion)));
    }
    let p = ui.painter();
    let font = theme::body(11.0);
    let text = parts.join("  ·  ");
    p.text(pos2(r.min.x, r.center().y), Align2::LEFT_CENTER, &text, font.clone(), theme::FAINT);
    let x = r.min.x + theme::text_width(ui.ctx(), &text, font) + 10.0;
    let c1 = Rect::from_min_size(pos2(x, r.min.y), vec2(22.0, 22.0));
    if widgets::icon_button_at(ui, c1, id.with("copy"), Icon::Copy, "Yanıtı kopyala", false).clicked() {
        app.actions.push(Action::Copy(m.content.clone()));
    }
    if last {
        let c2 = Rect::from_min_size(pos2(x + 26.0, r.min.y), vec2(22.0, 22.0));
        if widgets::icon_button_at(ui, c2, id.with("retry"), Icon::Refresh, "Yeniden yanıtlat", false).clicked() {
            app.actions.push(Action::Retry);
        }
    }
}

fn reasoning(app: &mut App, ui: &mut Ui, id: Id, text: &str, streaming: bool, w: f32) {
    let ctx = ui.ctx().clone();
    let key = id.with("think");
    let mut open: bool = ctx.data(|d| d.get_temp(key)).unwrap_or(streaming);
    let (r, resp) = ui.allocate_exact_size(vec2(w.min(260.0), 24.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    if resp.clicked() {
        open = !open;
        ctx.data_mut(|d| d.insert_temp(key, open));
    }
    let rot = ctx.animate_bool_with_time(key.with("rot"), open, 0.18);
    let p = ui.painter();
    let cr = Rect::from_center_size(pos2(r.min.x + 7.0, r.center().y), vec2(12.0, 12.0));
    // dönen ok
    let c = cr.center();
    let a = rot * std::f32::consts::FRAC_PI_2;
    let rotp = |dx: f32, dy: f32| c + vec2(dx * a.cos() - dy * a.sin(), dx * a.sin() + dy * a.cos());
    let col = if resp.hovered() { theme::BONE } else { theme::MUTED };
    p.add(Shape::line(vec![rotp(-2.0, -4.0), rotp(2.0, 0.0), rotp(-2.0, 4.0)], Stroke::new(1.4, col)));
    let label = if streaming { "Düşünüyor" } else { "Düşünce" };
    let lc = if streaming { theme::sheen(app.now as f32 * 0.3) } else { col };
    p.text(pos2(r.min.x + 18.0, r.center().y), Align2::LEFT_CENTER, label, theme::strong(12.0), lc);
    let words = text.split_whitespace().count();
    p.text(
        pos2(r.min.x + 18.0 + theme::text_width(&ctx, label, theme::strong(12.0)) + 8.0, r.center().y),
        Align2::LEFT_CENTER,
        format!("{words} kelime"),
        theme::body(11.0),
        theme::FAINT,
    );
    collapsible(ui, key.with("body"), open, |ui| {
        let top = ui.cursor().min;
        egui::Frame::new().inner_margin(Margin { left: 16, right: 4, top: 4, bottom: 4 }).show(ui, |ui| {
            let shown = if text.len() > 12_000 { &text[text.floor_char_boundary(text.len() - 12_000)..] } else { text };
            let mut job = egui::text::LayoutJob::simple(shown.trim().to_owned(), theme::body(12.5), theme::MUTED, w - 24.0);
            job.wrap.max_width = w - 24.0;
            ui.add(Label::new(job).selectable(true));
        });
        let bottom = ui.min_rect().max.y;
        ui.painter().vline(top.x + 6.0, top.y + 4.0..=bottom - 4.0, Stroke::new(1.5, theme::line_strong()));
    });
}

/// Yüksekliği animasyonla açılıp kapanan gövde. Ölçülen yükseklik bir sonraki kare için saklanır.
pub fn collapsible(ui: &mut Ui, id: Id, open: bool, f: impl FnOnce(&mut Ui)) {
    let ctx = ui.ctx().clone();
    let t = ctx.animate_bool_with_time(id.with("t"), open, 0.2);
    if t <= 0.001 {
        return;
    }
    if t >= 0.999 {
        let r = ui.scope(f).response.rect;
        ctx.data_mut(|d| d.insert_temp(id.with("h"), r.height()));
        return;
    }
    let full_h: f32 = ctx.data(|d| d.get_temp(id.with("h"))).unwrap_or(120.0);
    let eased = theme::ease_out(t);
    let show = (full_h * eased).max(0.0);
    let top = ui.cursor().min;
    let w = ui.available_width();
    let clip = Rect::from_min_size(top, vec2(w, show));
    let mut child = ui.new_child(UiBuilder::new().max_rect(Rect::from_min_size(top, vec2(w, 1.0e6))));
    child.set_clip_rect(clip.intersect(ui.clip_rect()));
    child.multiply_opacity(eased);
    f(&mut child);
    let measured = child.min_rect().height();
    ctx.data_mut(|d| d.insert_temp(id.with("h"), measured));
    ui.allocate_rect(clip, Sense::hover());
}

fn note(app: &mut App, ui: &mut Ui, m: &Message, w: f32) {
    let is_err = m.content.starts_with("Hata:");
    let color = if is_err { theme::ERR } else { theme::MUTED };
    let blocks = app.md.get(&m.content, app.now);
    let mut cx = markdown::Ctx { hl: &mut app.hl, now: app.now, size: 12.5, code_size: app.settings.code_size, color, copied: &mut app.copied };
    if is_err {
        egui::Frame::new()
            .fill(theme::with_alpha(theme::ERR, 0.07))
            .stroke(Stroke::new(1.0, theme::with_alpha(theme::ERR, 0.35)))
            .corner_radius(CornerRadius::same(theme::R_MD))
            .inner_margin(Margin::symmetric(12, 9))
            .show(ui, |ui| {
                ui.set_width(w - 24.0);
                markdown::render(ui, &blocks, &mut cx);
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if widgets::button_ex(ui, "Yeniden dene", Tone::Secondary, Some(Icon::Refresh), 26.0).clicked() {
                        app.actions.push(Action::Retry);
                    }
                    if m.content.contains("anahtar") || m.content.contains("adres") || m.content.contains("Yetki") {
                        if widgets::button_ex(ui, "Sağlayıcı ayarları", Tone::Ghost, Some(Icon::Key), 26.0).clicked() {
                            app.actions.push(Action::OpenSettings(Some(crate::ui::settings::Section::Providers)));
                        }
                    }
                });
            });
    } else {
        ui.scope(|ui| {
            ui.set_max_width(w);
            markdown::render(ui, &blocks, &mut cx);
        });
    }
}

// ── Araç kartları ──────────────────────────────────────────────────────────

fn tool_icon(name: &str) -> Icon {
    match name {
        "list_dir" => Icon::Folder,
        "read_file" => Icon::Eye,
        "write_file" => Icon::File,
        "edit_file" => Icon::Pencil,
        "delete_file" => Icon::Trash,
        "run_command" => Icon::Terminal,
        "grep" | "glob" => Icon::Search,
        "web_fetch" | "web_search" => Icon::Globe,
        "todo_write" => Icon::ListTodo,
        "task" => Icon::Sparkle,
        n if n.starts_with("mcp__") => Icon::Plug,
        _ => Icon::Bolt,
    }
}

fn diff_counts(call: &ToolCall, result: Option<&Message>) -> Option<(usize, usize)> {
    let args = call.args();
    let s = |k: &str| args.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string();
    let (a, b) = match call.name.as_str() {
        "edit_file" => (s("old_string"), s("new_string")),
        "write_file" => (result.and_then(|r| r.checkpoint.as_ref()).and_then(|c| c.before.clone()).unwrap_or_default(), s("content")),
        "delete_file" => (result.and_then(|r| r.checkpoint.as_ref()).and_then(|c| c.before.clone()).unwrap_or_default(), String::new()),
        _ => return None,
    };
    let diff = TextDiff::from_lines(&a, &b);
    let (mut add, mut del) = (0, 0);
    for c in diff.iter_all_changes() {
        match c.tag() {
            ChangeTag::Insert => add += 1,
            ChangeTag::Delete => del += 1,
            ChangeTag::Equal => {}
        }
    }
    Some((add, del))
}

fn tool_card(app: &mut App, ui: &mut Ui, call: &ToolCall, result: Option<&Message>, status: ToolStatus, w: f32, ws: &Option<std::path::PathBuf>) {
    let ctx = ui.ctx().clone();
    let id = Id::unique(("tool", call.id.clone()));
    let waiting = status == ToolStatus::Waiting;
    let args = call.args();
    let mut open = app.expanded.get(&call.id).copied().unwrap_or(false) || waiting;

    let top = ui.cursor().min;
    let card_rect_guess = Rect::from_min_size(top, vec2(w, 32.0));
    let frame_fill = if waiting { theme::with_alpha(theme::WARN, 0.05) } else { theme::INK1 };
    let edge = match status {
        ToolStatus::Waiting => theme::with_alpha(theme::WARN, 0.55),
        ToolStatus::Error => theme::with_alpha(theme::ERR, 0.35),
        _ => theme::line(),
    };
    let _ = card_rect_guess;
    let resp = egui::Frame::new()
        .fill(frame_fill)
        .stroke(Stroke::new(1.0, edge))
        .corner_radius(CornerRadius::same(theme::R_MD))
        .show(ui, |ui| {
            ui.set_width(w);
            // Başlık satırı
            let (head, hresp) = ui.allocate_exact_size(vec2(w, 32.0), Sense::click());
            let hresp = hresp.on_hover_cursor(CursorIcon::PointingHand);
            if hresp.clicked() && !waiting {
                open = !open;
                app.expanded.insert(call.id.clone(), open);
            }
            let h = ctx.animate_bool_with_time(id.with("h"), hresp.hovered(), 0.12);
            let p = ui.painter();
            if h > 0.0 {
                p.rect_filled(head.shrink(1.0), CornerRadius::same(theme::R_MD - 1), theme::with_alpha(theme::INK3, h * 0.7));
            }
            let icon_r = Rect::from_center_size(pos2(head.min.x + 18.0, head.center().y), vec2(15.0, 15.0));
            theme::icon(p, icon_r, tool_icon(&call.name), if status == ToolStatus::Running { theme::sheen(app.now as f32 * 0.3) } else { theme::TEXT });
            let label = tools::label(&call.name);
            let lf = theme::strong(12.5);
            p.text(pos2(head.min.x + 34.0, head.center().y), Align2::LEFT_CENTER, &label, lf.clone(), theme::BONE);
            let lx = head.min.x + 34.0 + theme::text_width(&ctx, &label, lf) + 10.0;

            // Sağdaki durum
            let mut right = head.max.x - 12.0;
            let sf = theme::body(11.5);
            match status {
                ToolStatus::Running => {
                    theme::spinner(p, pos2(right - 6.0, head.center().y), 5.5, app.now, 0.2);
                    right -= 18.0;
                    let started = app.live.as_ref().and_then(|l| l.running.iter().find(|(c, _)| c.id == call.id).map(|(_, t)| *t)).unwrap_or(app.now);
                    let secs = (app.now - started).max(0.0);
                    if secs > 1.0 {
                        let t = format!("{:.0} sn", secs);
                        p.text(pos2(right, head.center().y), Align2::RIGHT_CENTER, &t, sf.clone(), theme::FAINT);
                        right -= theme::text_width(&ctx, &t, sf.clone()) + 8.0;
                    }
                }
                ToolStatus::Waiting => {
                    let t = "Onay bekliyor";
                    p.text(pos2(right, head.center().y), Align2::RIGHT_CENTER, t, theme::strong(11.5), theme::WARN);
                    right -= theme::text_width(&ctx, t, theme::strong(11.5)) + 10.0;
                }
                ToolStatus::Done => {
                    theme::icon(p, Rect::from_center_size(pos2(right - 6.0, head.center().y), vec2(12.0, 12.0)), Icon::Check, theme::OK);
                    right -= 20.0;
                }
                ToolStatus::Error | ToolStatus::Denied | ToolStatus::Cancelled => {
                    let (t, c) = match status {
                        ToolStatus::Error => ("Hata", theme::ERR),
                        ToolStatus::Denied => ("Reddedildi", theme::WARN),
                        _ => ("Durduruldu", theme::FAINT),
                    };
                    p.text(pos2(right, head.center().y), Align2::RIGHT_CENTER, t, theme::strong(11.5), c);
                    right -= theme::text_width(&ctx, t, theme::strong(11.5)) + 10.0;
                }
            }
            if let Some((add, del)) = diff_counts(call, result) {
                let ds = format!("−{del}");
                p.text(pos2(right, head.center().y), Align2::RIGHT_CENTER, &ds, theme::mono(11.0), theme::with_alpha(theme::ERR, 0.85));
                right -= theme::text_width(&ctx, &ds, theme::mono(11.0)) + 6.0;
                let as_ = format!("+{add}");
                p.text(pos2(right, head.center().y), Align2::RIGHT_CENTER, &as_, theme::mono(11.0), theme::OK);
                right -= theme::text_width(&ctx, &as_, theme::mono(11.0)) + 10.0;
            }
            // Özet (kalan genişliğe sığdırılır)
            let summary = tools::summary(&call.name, &args).replace('\n', " ");
            let mf = theme::mono(11.5);
            let avail = (right - lx - 6.0).max(0.0);
            if avail > 30.0 && !summary.is_empty() {
                let shown = if matches!(call.name.as_str(), "read_file" | "write_file" | "edit_file" | "delete_file" | "list_dir") {
                    theme::elide_path(&ctx, &summary, &mf, avail)
                } else {
                    theme::elide(&ctx, &summary, &mf, avail)
                };
                p.text(pos2(lx, head.center().y), Align2::LEFT_CENTER, shown, mf, theme::MUTED);
            }

            // Gövde
            collapsible(ui, id.with("body"), open, |ui| {
                ui.painter().hline(head.min.x + 1.0..=head.max.x - 1.0, ui.cursor().min.y, Stroke::new(1.0, theme::line()));
                egui::Frame::new().inner_margin(Margin { left: 12, right: 12, top: 10, bottom: 12 }).show(ui, |ui| {
                    ui.set_width(w - 24.0);
                    tool_body(app, ui, call, &args, result, status, w - 24.0, ws);
                    if waiting {
                        ui.add_space(10.0);
                        approval_bar(app, ui, call);
                    }
                });
            });
        })
        .response;
    if waiting {
        theme::sheen_border(ui.painter(), resp.rect, theme::R_MD as f32, app.now, 0.9 * app.motion().max(0.3));
        ctx.request_repaint();
    }
}

fn approval_bar(app: &mut App, ui: &mut Ui, call: &ToolCall) {
    let what = match tools::kind_of(&call.name) {
        tools::Kind::Exec => "Bu komut çalıştırılsın mı?",
        tools::Kind::Write => "Bu değişiklik yapılsın mı?",
        tools::Kind::Mcp => "Bu MCP aracı çalıştırılsın mı?",
        _ => "Bu işleme izin verilsin mi?",
    };
    ui.label(egui::RichText::new(what).font(theme::strong(13.0)).color(theme::BONE));
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        if widgets::button_ex(ui, "İzin ver  Y", Tone::Primary, Some(Icon::Check), 30.0).clicked() {
            app.actions.push(Action::Approve(Approval::Once));
        }
        let always_ok = crate::agent::permissions::allow_rule_for(&call.name, &call.args()).is_some();
        if always_ok && widgets::button_ex(ui, "Hep izin ver  A", Tone::Secondary, None, 30.0).on_hover_text("Bu kalıbı .opencrow/settings.json içine izin kuralı olarak ekler").clicked() {
            app.actions.push(Action::Approve(Approval::Always));
        }
        if widgets::button_ex(ui, "Reddet  N", Tone::Danger, Some(Icon::Close), 30.0).clicked() {
            app.actions.push(Action::Approve(Approval::Deny));
        }
    });
    ui.add_space(2.0);
    ui.label(egui::RichText::new(format!("Mod: {}  ·  Shift+Tab ile değiştir", app.settings.mode.label())).font(theme::body(11.0)).color(theme::FAINT));
}

#[allow(clippy::too_many_arguments)]
fn tool_body(app: &mut App, ui: &mut Ui, call: &ToolCall, args: &serde_json::Value, result: Option<&Message>, status: ToolStatus, w: f32, ws: &Option<std::path::PathBuf>) {
    let s = |k: &str| args.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string();
    let content = result.map(|r| r.content.as_str()).unwrap_or("");
    let failed = matches!(status, ToolStatus::Error | ToolStatus::Denied);
    match call.name.as_str() {
        "edit_file" => {
            path_row(app, ui, &s("path"), ws);
            diff_view(ui, &s("old_string"), &s("new_string"), &s("path"), w, 360.0, Id::unique(("d", call.id.clone())));
            if failed {
                ui.add_space(6.0);
                result_text(ui, content, true, w);
            }
        }
        "write_file" => {
            path_row(app, ui, &s("path"), ws);
            let before = result.and_then(|r| r.checkpoint.as_ref()).and_then(|c| c.before.clone());
            match before {
                Some(b) => diff_view(ui, &b, &s("content"), &s("path"), w, 360.0, Id::unique(("d", call.id.clone()))),
                None => code_preview(app, ui, &s("content"), &s("path"), w, 340.0, Id::unique(("c", call.id.clone()))),
            }
            if failed {
                ui.add_space(6.0);
                result_text(ui, content, true, w);
            }
        }
        "run_command" => {
            let live_out = app.outputs.get(&call.id).cloned();
            let body = if status == ToolStatus::Running || status == ToolStatus::Waiting { live_out.unwrap_or_default() } else { content.to_string() };
            terminal(ui, &s("command"), &body, status == ToolStatus::Running, w, Id::unique(("t", call.id.clone())), app.now);
        }
        "read_file" => {
            path_row(app, ui, &s("path"), ws);
            if failed {
                result_text(ui, content, true, w);
            } else {
                let code: String = content.lines().skip(1).map(|l| l.split_once('\t').map(|(_, r)| r).unwrap_or(l)).collect::<Vec<_>>().join("\n");
                code_preview(app, ui, &code, &s("path"), w, 280.0, Id::unique(("c", call.id.clone())));
            }
        }
        "todo_write" => {
            if let Ok(todos) = tools::parse_todos(args) {
                todo_list(ui, &todos, app.now);
            }
        }
        "task" => {
            ui.label(egui::RichText::new(s("prompt")).font(theme::body(12.5)).color(theme::MUTED));
            if let Some(progress) = app.outputs.get(&call.id) {
                ui.add_space(6.0);
                let lines: Vec<&str> = progress.lines().collect();
                let tail = lines.iter().rev().take(8).rev().cloned().collect::<Vec<_>>().join("\n");
                ui.label(egui::RichText::new(tail).font(theme::mono(11.5)).color(theme::FAINT));
            }
            if !content.is_empty() {
                ui.add_space(8.0);
                let blocks = app.md.get(content, app.now);
                let mut cx = markdown::Ctx { hl: &mut app.hl, now: app.now, size: 13.0, code_size: app.settings.code_size, color: theme::TEXT, copied: &mut app.copied };
                markdown::render(ui, &blocks, &mut cx);
            }
        }
        "web_search" if !failed => {
            let mut any = false;
            for chunk in content.split("\n").collect::<Vec<_>>().chunks(3) {
                if chunk.len() < 2 {
                    continue;
                }
                any = true;
                let title = chunk[0].split_once(". ").map(|(_, t)| t).unwrap_or(chunk[0]).trim();
                let url = chunk[1].trim();
                let snippet = chunk.get(2).map(|x| x.trim()).unwrap_or("");
                ui.horizontal(|ui| {
                    let r = ui.add(Label::new(egui::RichText::new(title).font(theme::strong(12.5)).color(theme::BONE)).sense(Sense::click()));
                    if r.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(url).clicked() {
                        let _ = open::that_detached(url);
                    }
                });
                ui.label(egui::RichText::new(url).font(theme::mono(11.0)).color(theme::FAINT));
                if !snippet.is_empty() {
                    let mut job = egui::text::LayoutJob::simple(snippet.to_owned(), theme::body(12.0), theme::MUTED, w);
                    job.wrap.max_width = w;
                    ui.add(Label::new(job));
                }
                ui.add_space(6.0);
            }
            if !any {
                result_text(ui, content, false, w);
            }
        }
        "grep" | "glob" if !failed => {
            let root = ws.clone();
            ScrollArea::vertical().id_salt(("g", call.id.clone())).max_height(240.0).auto_shrink([false, true]).show(ui, |ui| {
                for line in content.lines().take(400) {
                    let path_part = if call.name == "grep" { line.split(':').next().unwrap_or("") } else { line };
                    let r = ui.add(Label::new(egui::RichText::new(line).font(theme::mono(11.5)).color(theme::TEXT)).truncate().sense(Sense::click()));
                    if let Some(root) = &root
                        && !path_part.starts_with('…')
                        && r.on_hover_cursor(CursorIcon::PointingHand).clicked()
                    {
                        app.actions.push(Action::OpenFile(root.join(path_part)));
                    }
                }
            });
        }
        n if n.starts_with("mcp__") => {
            let pretty = serde_json::to_string_pretty(args).unwrap_or_default();
            code_preview(app, ui, &pretty, "json", w, 160.0, Id::unique(("a", call.id.clone())));
            if !content.is_empty() {
                ui.add_space(8.0);
                result_text(ui, content, failed, w);
            }
        }
        _ => {
            if content.is_empty() && status == ToolStatus::Running {
                ui.label(egui::RichText::new("Çalışıyor…").font(theme::body(12.0)).color(theme::FAINT));
            } else {
                result_text(ui, content, failed, w);
            }
        }
    }
}

fn path_row(app: &mut App, ui: &mut Ui, path: &str, ws: &Option<std::path::PathBuf>) {
    if path.is_empty() {
        return;
    }
    ui.horizontal(|ui| {
        super::filetypes::badge(ui.painter(), Rect::from_min_size(ui.cursor().min + vec2(0.0, 2.0), vec2(16.0, 16.0)), path, super::filetypes::category(path), 0.7);
        ui.add_space(22.0);
        let r = ui.add(Label::new(egui::RichText::new(path).font(theme::mono(12.0)).color(theme::BONE)).sense(Sense::click()));
        if let Some(root) = ws
            && r.on_hover_cursor(CursorIcon::PointingHand).on_hover_text("Masada aç").clicked()
        {
            app.actions.push(Action::OpenFile(root.join(path)));
        }
    });
    ui.add_space(6.0);
}

fn result_text(ui: &mut Ui, text: &str, error: bool, w: f32) {
    let shown = if text.len() > 6000 { format!("{}\n…", &text[..text.floor_char_boundary(6000)]) } else { text.to_string() };
    ScrollArea::vertical().id_salt(ui.next_auto_id()).max_height(260.0).auto_shrink([false, true]).show(ui, |ui| {
        let mut job = egui::text::LayoutJob::simple(shown, theme::mono(11.5), if error { theme::ERR } else { theme::TEXT }, w);
        job.wrap.max_width = w;
        ui.add(Label::new(job).selectable(true));
    });
}

fn code_preview(app: &mut App, ui: &mut Ui, code: &str, path: &str, w: f32, max_h: f32, id: Id) {
    let ext = super::filetypes::ext_of(path);
    let lang = if ext.is_empty() { path.to_string() } else { ext };
    let lines = code.lines().count();
    let clipped: String = code.lines().take(400).collect::<Vec<_>>().join("\n");
    let job = app.hl.get(&clipped, &lang, &theme::mono(app.settings.code_size - 0.5), app.now);
    egui::Frame::new().fill(theme::INK0).corner_radius(CornerRadius::same(8)).inner_margin(Margin::symmetric(10, 8)).show(ui, |ui| {
        ui.set_width(w - 20.0);
        ScrollArea::both().id_salt(id).max_height(max_h).auto_shrink([false, true]).show(ui, |ui| {
            ui.add(Label::new(job).extend().selectable(true));
        });
    });
    if lines > 400 {
        ui.label(egui::RichText::new(format!("… {} satır daha", lines - 400)).font(theme::body(11.0)).color(theme::FAINT));
    }
}

/// Satır farkı: silinen satırlar pas zeminli, eklenenler yosun zeminli; sol oluk +/−.
pub fn diff_view(ui: &mut Ui, before: &str, after: &str, _path: &str, w: f32, max_h: f32, id: Id) {
    let diff = TextDiff::from_lines(before, after);
    let mut rows: Vec<(ChangeTag, String)> = Vec::new();
    for group in diff.grouped_ops(3) {
        if !rows.is_empty() {
            rows.push((ChangeTag::Equal, "⋯".into()));
        }
        for op in group {
            for c in diff.iter_changes(&op) {
                rows.push((c.tag(), c.value().trim_end_matches(['\n', '\r']).to_string()));
            }
        }
    }
    if rows.is_empty() {
        ui.label(egui::RichText::new("Değişiklik yok").font(theme::body(12.0)).color(theme::FAINT));
        return;
    }
    let font = theme::mono(11.5);
    let row_h = 17.0;
    egui::Frame::new().fill(theme::INK0).corner_radius(CornerRadius::same(8)).inner_margin(Margin::symmetric(0, 6)).show(ui, |ui| {
        ui.set_width(w);
        ScrollArea::both().id_salt(id).max_height(max_h).auto_shrink([false, true]).show_rows(ui, row_h, rows.len(), |ui, range| {
            for (tag, text) in &rows[range] {
                let (bg, mark, color) = match tag {
                    ChangeTag::Insert => (theme::DIFF_ADD_BG, "+", Color32::from_rgb(0xC9, 0xDE, 0xB8)),
                    ChangeTag::Delete => (theme::DIFF_DEL_BG, "−", Color32::from_rgb(0xE8, 0xB9, 0xAE)),
                    ChangeTag::Equal => (Color32::TRANSPARENT, " ", theme::MUTED),
                };
                let tw = theme::text_width(ui.ctx(), text, font.clone());
                let (r, _) = ui.allocate_exact_size(vec2((tw + 40.0).max(ui.available_width()), row_h), Sense::hover());
                let p = ui.painter();
                if bg != Color32::TRANSPARENT {
                    p.rect_filled(r, CornerRadius::ZERO, bg);
                    p.vline(r.min.x + 1.0, r.y_range(), Stroke::new(2.0, if *tag == ChangeTag::Insert { theme::OK } else { theme::ERR }));
                }
                p.text(pos2(r.min.x + 10.0, r.center().y), Align2::LEFT_CENTER, mark, font.clone(), color);
                let c = if text == "⋯" { theme::FAINT } else { color };
                p.text(pos2(r.min.x + 26.0, r.center().y), Align2::LEFT_CENTER, text.replace('\t', "    "), font.clone(), c);
            }
        });
    });
}

fn terminal(ui: &mut Ui, command: &str, output: &str, running: bool, w: f32, id: Id, now: f64) {
    egui::Frame::new().fill(Color32::from_rgb(0x08, 0x07, 0x06)).corner_radius(CornerRadius::same(8)).inner_margin(Margin::symmetric(12, 10)).show(ui, |ui| {
        ui.set_width(w - 24.0);
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new("›").font(theme::mono(12.5)).color(theme::sheen(now as f32 * 0.1)));
            let mut job = egui::text::LayoutJob::simple(command.to_owned(), theme::mono(12.0), theme::BONE, w - 50.0);
            job.wrap.max_width = w - 50.0;
            ui.add(Label::new(job).selectable(true));
        });
        if !output.trim().is_empty() {
            ui.add_space(6.0);
            let shown = if output.len() > 40_000 { &output[output.floor_char_boundary(output.len() - 40_000)..] } else { output };
            ScrollArea::both().id_salt(id).max_height(300.0).stick_to_bottom(true).auto_shrink([false, true]).show(ui, |ui| {
                let mut job = egui::text::LayoutJob::default();
                for line in shown.lines() {
                    let c = if line.starts_with("stderr:") || line.to_lowercase().contains("error") {
                        theme::with_alpha(theme::ERR, 0.9)
                    } else if line.starts_with("çıkış kodu: 0") {
                        theme::OK
                    } else if line.starts_with("çıkış kodu:") || line.starts_with("stdout:") {
                        theme::FAINT
                    } else {
                        Color32::from_rgb(0xC4, 0xBC, 0xAD)
                    };
                    job.append(line, 0.0, egui::TextFormat { font_id: theme::mono(11.5), color: c, ..Default::default() });
                    job.append("\n", 0.0, egui::TextFormat { font_id: theme::mono(11.5), color: c, ..Default::default() });
                }
                ui.add(Label::new(job).extend().selectable(true));
            });
        } else if running {
            ui.add_space(4.0);
            ui.label(egui::RichText::new("çalışıyor…").font(theme::mono(11.5)).color(theme::FAINT));
        }
    });
}

pub fn todo_list(ui: &mut Ui, todos: &[crate::model::Todo], now: f64) {
    let done = todos.iter().filter(|t| t.status == "completed").count();
    let total = todos.len().max(1);
    let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), 4.0), Sense::hover());
    let p = ui.painter();
    p.rect_filled(bar, CornerRadius::same(2), theme::INK3);
    let f = Rect::from_min_size(bar.min, vec2(bar.width() * done as f32 / total as f32, bar.height()));
    p.rect_filled(f, CornerRadius::same(2), theme::BONE);
    ui.add_space(8.0);
    for t in todos {
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(16.0, 18.0), Sense::hover());
            let b = Rect::from_center_size(r.center(), vec2(11.0, 11.0));
            let p = ui.painter();
            match t.status.as_str() {
                "completed" => {
                    p.rect_filled(b, CornerRadius::same(3), theme::with_alpha(theme::OK, 0.2));
                    p.rect_stroke(b, CornerRadius::same(3), Stroke::new(1.2, theme::OK), StrokeKind::Inside);
                    theme::icon(p, b.shrink(1.0), Icon::Check, theme::OK);
                }
                "in_progress" => {
                    p.rect_stroke(b, CornerRadius::same(3), Stroke::new(1.4, theme::sheen(now as f32 * 0.3)), StrokeKind::Inside);
                    p.rect_filled(b.shrink(3.0), CornerRadius::same(1), theme::sheen(now as f32 * 0.3));
                }
                _ => {
                    p.rect_stroke(b, CornerRadius::same(3), Stroke::new(1.2, theme::FAINT), StrokeKind::Inside);
                }
            }
            let color = match t.status.as_str() {
                "completed" => theme::MUTED,
                "in_progress" => theme::BONE,
                _ => theme::TEXT,
            };
            let mut rt = egui::RichText::new(&t.content).font(if t.status == "in_progress" { theme::strong(12.5) } else { theme::body(12.5) }).color(color);
            if t.status == "completed" {
                rt = rt.strikethrough();
            }
            ui.add(Label::new(rt).wrap());
        });
    }
}

fn live_block(app: &mut App, ui: &mut Ui, w: f32) {
    let ctx = ui.ctx().clone();
    let Some(live) = app.live.as_ref() else { return };
    let text = live.text.clone();
    let reasoning_text = live.reasoning.clone();
    let started = live.step_started;
    let turn_started = live.started;
    let notice = live.notice.clone();
    let running_any = !live.running.is_empty();
    let id = Id::unique("live-block");

    if !reasoning_text.trim().is_empty() {
        reasoning(app, ui, id, &reasoning_text, text.is_empty(), w);
        ui.add_space(8.0);
    }
    if !text.is_empty() {
        let blocks = app.md.get(&text, app.now);
        let mut cx = markdown::Ctx { hl: &mut app.hl, now: app.now, size: 13.5, code_size: app.settings.code_size, color: theme::TEXT, copied: &mut app.copied };
        ui.scope(|ui| {
            ui.set_max_width(w);
            ui.spacing_mut().item_spacing.y = 2.0;
            markdown::render(ui, &blocks, &mut cx);
        });
        // Yazım imleci
        let r = ui.min_rect();
        let blink = ((app.now * 2.4).sin() * 0.5 + 0.5) as f32;
        let c = pos2(r.min.x + 4.0, ui.cursor().min.y + 8.0);
        ui.painter().rect_filled(Rect::from_center_size(c, vec2(7.0, 2.5)), CornerRadius::same(1), theme::sheen_a(app.now as f32 * 0.2, 0.4 + blink * 0.6));
        ui.add_space(14.0);
    } else if reasoning_text.trim().is_empty() && !running_any && app.approval.is_none() {
        // Bekleme: üç nokta dalgası + süre
        let (r, _) = ui.allocate_exact_size(vec2(w.min(300.0), 24.0), Sense::hover());
        let p = ui.painter();
        for k in 0..3 {
            let ph = app.now as f32 * 5.0 - k as f32 * 0.7;
            let lift = (ph.sin() * 0.5 + 0.5) * 3.0 * app.motion();
            p.circle_filled(pos2(r.min.x + 5.0 + k as f32 * 10.0, r.center().y - lift), 2.6, theme::sheen(app.now as f32 * 0.15 + k as f32 * 0.12));
        }
        let secs = (app.now - started).max(0.0);
        let label = if secs < 2.0 { "Düşünüyor".to_string() } else { format!("Düşünüyor · {:.0} sn", secs) };
        p.text(pos2(r.min.x + 38.0, r.center().y), Align2::LEFT_CENTER, label, theme::body(12.5), theme::MUTED);
    }
    if let Some((n, t)) = notice
        && app.now - t < 12.0
    {
        ui.add_space(4.0);
        ui.label(egui::RichText::new(n).font(theme::body(11.5)).color(theme::WARN));
    }
    let total = (app.now - turn_started).max(0.0);
    if total > 4.0 {
        ui.add_space(2.0);
        ui.label(egui::RichText::new(format!("{} · Esc ile durdur", widgets::fmt_duration((total * 1000.0) as u64))).font(theme::body(11.0)).color(theme::FAINT));
    }
    ctx.request_repaint();
}
