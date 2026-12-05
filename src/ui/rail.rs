//! Sol iz listesi: oturumlar zamana göre gruplanır, aranır, sabitlenir, yeniden adlandırılır.

use egui::{Align2, CornerRadius, CursorIcon, Id, Rect, ScrollArea, Sense, Stroke, Ui, UiBuilder, pos2, vec2};

use super::widgets;
use crate::app::{Action, App};
use crate::theme::{self, Icon};

pub fn draw(app: &mut App, ui: &mut Ui, rect: Rect) {
    let p = ui.painter().clone();
    p.rect_filled(rect, CornerRadius::ZERO, theme::INK1);
    let ctx = ui.ctx().clone();

    // Üst: yeni iz düğmesi
    let pad = 12.0;
    let top = Rect::from_min_size(rect.min + vec2(pad, 12.0), vec2(rect.width() - pad * 2.0, 36.0));
    let nr = ui.interact(top, Id::unique("rail-new"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand).on_hover_text("Yeni iz  (Ctrl+N)");
    let h = ctx.animate_bool_with_time(Id::unique("rail-new-h"), nr.hovered(), 0.12);
    p.rect_filled(top, CornerRadius::same(theme::R_MD), theme::mix(theme::INK2, theme::INK3, h));
    p.rect_stroke(top, CornerRadius::same(theme::R_MD), Stroke::new(1.0, theme::mix(theme::line(), theme::bone_a(60), h)), egui::StrokeKind::Inside);
    theme::icon(&p, Rect::from_center_size(pos2(top.min.x + 18.0, top.center().y), vec2(14.0, 14.0)), Icon::Plus, theme::BONE);
    p.text(pos2(top.min.x + 34.0, top.center().y), Align2::LEFT_CENTER, "Yeni iz", theme::strong(13.0), theme::BONE);
    p.text(pos2(top.max.x - 12.0, top.center().y), Align2::RIGHT_CENTER, "Ctrl N", theme::mono(10.5), theme::FAINT);
    if nr.clicked() {
        app.actions.push(Action::NewSession);
    }

    // Arama
    let search = Rect::from_min_size(pos2(rect.min.x + pad, top.max.y + 10.0), vec2(rect.width() - pad * 2.0, 30.0));
    {
        let mut child = ui.new_child(UiBuilder::new().max_rect(search));
        child.painter().rect_filled(search, CornerRadius::same(8), theme::INK0);
        theme::icon(child.painter(), Rect::from_center_size(pos2(search.min.x + 15.0, search.center().y), vec2(13.0, 13.0)), Icon::Search, theme::FAINT);
        let inner = Rect::from_min_max(pos2(search.min.x + 28.0, search.min.y + 6.0), pos2(search.max.x - 8.0, search.max.y - 4.0));
        let mut c2 = child.new_child(UiBuilder::new().max_rect(inner));
        c2.add(
            egui::TextEdit::singleline(&mut app.rail_filter)
                .frame(egui::Frame::NONE)
                .hint_text(egui::RichText::new("İzlerde ara").color(theme::FAINT))
                .font(theme::body(12.5))
                .text_color(theme::BONE)
                .desired_width(inner.width()),
        );
    }

    // Liste
    let list_rect = Rect::from_min_max(pos2(rect.min.x, search.max.y + 8.0), pos2(rect.max.x, rect.max.y - 52.0));
    let mut child = ui.new_child(UiBuilder::new().max_rect(list_rect));
    child.set_clip_rect(list_rect.intersect(ui.clip_rect()));
    let filter = app.rail_filter.trim().to_lowercase();
    let mut items: Vec<(String, String, i64, bool, usize, bool)> = app
        .sessions
        .iter()
        .filter(|s| !s.is_empty() || s.id == app.cur)
        .filter(|s| filter.is_empty() || s.title.to_lowercase().contains(&filter) || s.messages.iter().any(|m| m.content.to_lowercase().contains(&filter)))
        .map(|s| {
            let live = app.live.as_ref().map(|l| l.session == s.id).unwrap_or(false);
            (s.id.clone(), s.title.clone(), s.updated, s.pinned, s.turn_count(), live)
        })
        .collect();
    items.sort_by(|a, b| b.3.cmp(&a.3).then(b.2.cmp(&a.2)));

    ScrollArea::vertical().id_salt("rail-scroll").auto_shrink([false, false]).show(&mut child, |ui| {
        ui.add_space(2.0);
        let mut last_group = String::new();
        let width = list_rect.width();
        for (id, title, updated, pinned, turns, live) in items {
            let group = if pinned { "Sabit".to_string() } else { group_of(updated) };
            if group != last_group {
                ui.add_space(if last_group.is_empty() { 4.0 } else { 12.0 });
                let (r, _) = ui.allocate_exact_size(vec2(width, 18.0), Sense::hover());
                ui.painter().text(pos2(r.min.x + 20.0, r.center().y), Align2::LEFT_CENTER, &group, theme::strong(11.0), theme::FAINT);
                last_group = group;
            }
            row(app, ui, width, &id, &title, updated, pinned, turns, live);
        }
        ui.add_space(12.0);
    });

    // Alt: küçük durum şeridi (sağlayıcı, model)
    let foot = Rect::from_min_max(pos2(rect.min.x, rect.max.y - 52.0), rect.max);
    p.hline(foot.x_range(), foot.min.y, Stroke::new(1.0, theme::line()));
    let prov = app.settings.provider().map(|p| p.name.clone()).unwrap_or_else(|| "Sağlayıcı yok".into());
    let model = app.settings.model();
    let fr = Rect::from_min_size(pos2(foot.min.x + 10.0, foot.min.y + 8.0), vec2(foot.width() - 20.0, 36.0));
    let resp = ui.interact(fr, Id::unique("rail-foot"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand).on_hover_text("Sağlayıcı ve model ayarları");
    let hh = ctx.animate_bool_with_time(Id::unique("rail-foot-h"), resp.hovered(), 0.12);
    p.rect_filled(fr, CornerRadius::same(8), theme::with_alpha(theme::INK3, hh));
    let ready = app.settings.is_ready();
    p.circle_filled(pos2(fr.min.x + 12.0, fr.center().y), 3.5, if ready { theme::OK } else { theme::WARN });
    let f1 = theme::strong(12.0);
    let f2 = theme::mono(11.0);
    let maxw = fr.width() - 34.0;
    p.text(pos2(fr.min.x + 24.0, fr.center().y - 7.0), Align2::LEFT_CENTER, theme::elide(&ctx, &prov, &f1, maxw), f1, theme::TEXT);
    let m = if model.is_empty() { "model seçilmedi".to_string() } else { model };
    p.text(pos2(fr.min.x + 24.0, fr.center().y + 8.0), Align2::LEFT_CENTER, theme::elide(&ctx, &m, &f2, maxw), f2, theme::FAINT);
    if resp.clicked() {
        app.actions.push(Action::OpenSettings(Some(crate::ui::settings::Section::Providers)));
    }
}

fn group_of(ts: i64) -> String {
    let now = chrono::Local::now();
    let then = chrono::DateTime::from_timestamp_millis(ts).map(|d| d.with_timezone(&chrono::Local)).unwrap_or(now);
    let days = (now.date_naive() - then.date_naive()).num_days();
    match days {
        0 => "Bugün".into(),
        1 => "Dün".into(),
        2..=6 => "Bu hafta".into(),
        7..=30 => "Bu ay".into(),
        _ => "Daha eski".into(),
    }
}

#[allow(clippy::too_many_arguments)]
fn row(app: &mut App, ui: &mut Ui, width: f32, id: &str, title: &str, updated: i64, pinned: bool, turns: usize, live: bool) {
    let ctx = ui.ctx().clone();
    let (outer, _) = ui.allocate_exact_size(vec2(width, 34.0), Sense::hover());
    let r = Rect::from_min_max(pos2(outer.min.x + 8.0, outer.min.y + 1.0), pos2(outer.max.x - 8.0, outer.max.y - 1.0));
    let rid = Id::unique(("rail-row", id));
    let resp = ui.interact(r, rid, Sense::click());
    let selected = app.cur == id;
    let h = ctx.animate_bool_with_time(rid.with("h"), resp.hovered(), 0.12);
    let s = ctx.animate_bool_with_time(rid.with("s"), selected, 0.18);
    let p = ui.painter();
    if h > 0.0 || s > 0.0 {
        p.rect_filled(r, CornerRadius::same(8), theme::mix(theme::with_alpha(theme::INK3, h), theme::INK3, s));
    }
    if s > 0.0 {
        // Seçili satırın solunda kemik bir kıymık
        let bar = Rect::from_min_size(pos2(r.min.x, r.center().y - 7.0 * s), vec2(2.5, 14.0 * s));
        p.rect_filled(bar, CornerRadius::same(2), theme::BONE);
    }

    let renaming = app.rename.as_ref().map(|(rid, _)| rid == id).unwrap_or(false);
    let text_x = r.min.x + 14.0;
    if live {
        theme::spinner(p, pos2(r.max.x - 14.0, r.center().y), 5.0, app.now, 0.0);
    }
    if renaming {
        let mut buf = app.rename.as_ref().map(|(_, t)| t.clone()).unwrap_or_default();
        let er = Rect::from_min_max(pos2(text_x - 4.0, r.min.y + 5.0), pos2(r.max.x - 8.0, r.max.y - 5.0));
        let mut child = ui.new_child(UiBuilder::new().max_rect(er));
        let te = child.add(egui::TextEdit::singleline(&mut buf).font(theme::body(13.0)).text_color(theme::BONE).desired_width(er.width()).frame(egui::Frame::NONE));
        te.request_focus();
        let enter = ctx.input(|i| i.key_pressed(egui::Key::Enter));
        if enter || te.lost_focus() {
            app.actions.push(Action::RenameSession(id.to_string(), buf.clone()));
            app.rename = None;
        } else {
            app.rename = Some((id.to_string(), buf));
        }
        return;
    }

    let font = theme::body(13.0);
    let meta = if turns > 0 { widgets::fmt_ago(updated) } else { String::new() };
    let meta_w = if live { 18.0 } else if h > 0.3 { 50.0 } else { theme::text_width(&ctx, &meta, theme::body(11.0)) + 6.0 };
    let shown = theme::elide(&ctx, title, &font, r.width() - 28.0 - meta_w);
    let color = theme::mix(theme::mix(theme::MUTED, theme::TEXT, h), theme::BONE, s);
    p.text(pos2(text_x, r.center().y), Align2::LEFT_CENTER, shown, font, color);

    if !live && h < 0.3 && !meta.is_empty() {
        p.text(pos2(r.max.x - 10.0, r.center().y), Align2::RIGHT_CENTER, meta, theme::body(11.0), theme::FAINT);
    }
    if pinned && h < 0.3 && !live {
        // küçük iğne işareti başlığın önünde değil, sağ kenarda
    }

    // Üzerine gelince: sabitle ve sil
    let mut consumed = false;
    if h > 0.3 && !live {
        let del = Rect::from_center_size(pos2(r.max.x - 14.0, r.center().y), vec2(22.0, 22.0));
        let pin = Rect::from_center_size(pos2(r.max.x - 38.0, r.center().y), vec2(22.0, 22.0));
        let confirming = app.confirm_delete.as_ref().map(|(cid, t)| cid == id && app.now - t < 3.0).unwrap_or(false);
        let dr = ui.interact(del, rid.with("del"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand).on_hover_text(if confirming { "Silmek için tekrar tıkla" } else { "Sil" });
        let pr = ui.interact(pin, rid.with("pin"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand).on_hover_text(if pinned { "Sabitlemeyi kaldır" } else { "Sabitle" });
        let p = ui.painter();
        if dr.hovered() || confirming {
            p.rect_filled(del, CornerRadius::same(6), if confirming { theme::with_alpha(theme::ERR, 0.25) } else { theme::INK4 });
        }
        if pr.hovered() {
            p.rect_filled(pin, CornerRadius::same(6), theme::INK4);
        }
        theme::icon(p, del.shrink(5.0), Icon::Trash, if confirming { theme::ERR } else if dr.hovered() { theme::BONE } else { theme::MUTED });
        theme::icon(p, pin.shrink(5.0), Icon::Pin, if pinned { theme::BONE } else if pr.hovered() { theme::BONE } else { theme::MUTED });
        if dr.clicked() {
            consumed = true;
            if confirming {
                app.actions.push(Action::DeleteSession(id.to_string()));
                app.confirm_delete = None;
            } else {
                app.confirm_delete = Some((id.to_string(), app.now));
            }
        }
        if pr.clicked() {
            consumed = true;
            app.actions.push(Action::TogglePin(id.to_string()));
        }
    }

    if !consumed {
        if resp.double_clicked() {
            app.rename = Some((id.to_string(), title.to_string()));
        } else if resp.clicked() {
            app.actions.push(Action::OpenSession(id.to_string()));
        }
    }
    resp.context_menu(|ui| {
        if ui.button("Yeniden adlandır").clicked() {
            app.rename = Some((id.to_string(), title.to_string()));
            ui.close();
        }
        if ui.button(if pinned { "Sabitlemeyi kaldır" } else { "Sabitle" }).clicked() {
            app.actions.push(Action::TogglePin(id.to_string()));
            ui.close();
        }
        if ui.button("Sil").clicked() {
            app.actions.push(Action::DeleteSession(id.to_string()));
            ui.close();
        }
    });
}
