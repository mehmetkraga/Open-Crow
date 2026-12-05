//! Ortak bileşenler. Hepsi elle çizilir; egui'nin hazır görünümü kullanılmaz.

use egui::{Color32, CornerRadius, CursorIcon, FontId, Id, Margin, Rect, Response, Sense, Stroke, StrokeKind, TextEdit, Ui, Vec2, pos2, vec2};

use crate::theme::{self, Icon};

/// Üzerine gelince yumuşakça beliren zeminli simge düğmesi.
pub fn icon_button(ui: &mut Ui, size: f32, icon: Icon, tip: &str, active: bool) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
    paint_icon_button(ui, rect, &resp, icon, active);
    resp.on_hover_text(tip).on_hover_cursor(CursorIcon::PointingHand)
}

pub fn icon_button_at(ui: &mut Ui, rect: Rect, id: Id, icon: Icon, tip: &str, active: bool) -> Response {
    let resp = ui.interact(rect, id, Sense::click());
    paint_icon_button(ui, rect, &resp, icon, active);
    resp.on_hover_text(tip).on_hover_cursor(CursorIcon::PointingHand)
}

fn paint_icon_button(ui: &Ui, rect: Rect, resp: &Response, icon: Icon, active: bool) {
    let h = ui.ctx().animate_bool_with_time(resp.id.with("h"), resp.hovered(), 0.12);
    let press = if resp.is_pointer_button_down_on() { 1.0 } else { 0.0 };
    let p = ui.painter();
    if h > 0.0 || active {
        let bg = if active { theme::INK4 } else { theme::with_alpha(theme::INK4, h) };
        p.rect_filled(rect.shrink(press), CornerRadius::same(8), bg);
    }
    let c = if active { theme::BONE } else { theme::mix(theme::MUTED, theme::BONE, h) };
    let pad = (rect.width() * 0.25).max(4.0);
    theme::icon(p, rect.shrink(pad + press * 0.5), icon, c);
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    /// Kemik dolgu, mürekkep yazı
    Primary,
    /// Yüzey dolgu, ince kenar
    Secondary,
    /// Yalnız metin
    Ghost,
    /// Pas rengi kenar, tehlikeli işlem
    Danger,
}

pub fn button_ex(ui: &mut Ui, text: &str, tone: Tone, icon: Option<Icon>, height: f32) -> Response {
    let font = theme::strong(12.5);
    let tw = theme::text_width(ui.ctx(), text, font.clone());
    let iw = if icon.is_some() { 18.0 } else { 0.0 };
    let w = tw + iw + 26.0;
    let (rect, resp) = ui.allocate_exact_size(vec2(w, height), Sense::click());
    let enabled = ui.is_enabled();
    let h = ui.ctx().animate_bool_with_time(resp.id.with("h"), resp.hovered() && enabled, 0.12);
    let down = resp.is_pointer_button_down_on() && enabled;
    let r = if down { rect.shrink(0.6) } else { rect };
    let p = ui.painter();
    let (fill, edge, fg) = match tone {
        Tone::Primary => (theme::mix(theme::BONE, Color32::WHITE, h * 0.35), theme::BONE, theme::INK0),
        Tone::Secondary => (theme::mix(theme::INK3, theme::INK4, h), theme::mix(theme::line_strong(), theme::bone_a(70), h), theme::BONE),
        Tone::Ghost => (theme::with_alpha(theme::INK3, h), Color32::TRANSPARENT, theme::mix(theme::MUTED, theme::BONE, h)),
        Tone::Danger => (theme::with_alpha(theme::ERR, 0.08 + h * 0.10), theme::with_alpha(theme::ERR, 0.45 + h * 0.3), theme::mix(theme::ERR, theme::BONE, h * 0.3)),
    };
    let alpha = if enabled { 1.0 } else { 0.4 };
    p.rect_filled(r, CornerRadius::same(theme::R_SM + 1), theme::with_alpha(fill, alpha));
    if edge != Color32::TRANSPARENT {
        p.rect_stroke(r, CornerRadius::same(theme::R_SM + 1), Stroke::new(1.0, theme::with_alpha(edge, alpha)), StrokeKind::Inside);
    }
    if tone == Tone::Primary {
        p.hline(r.min.x + 6.0..=r.max.x - 6.0, r.min.y + 1.0, Stroke::new(1.0, Color32::from_white_alpha(90)));
    }
    let mut x = r.min.x + 13.0;
    if let Some(ic) = icon {
        theme::icon(p, Rect::from_center_size(pos2(x + 7.0, r.center().y), vec2(14.0, 14.0)), ic, theme::with_alpha(fg, alpha));
        x += iw;
    }
    p.text(pos2(x, r.center().y), egui::Align2::LEFT_CENTER, text, font, theme::with_alpha(fg, alpha));
    if enabled { resp.on_hover_cursor(CursorIcon::PointingHand) } else { resp }
}

/// Animasyonlu anahtar.
pub fn toggle(ui: &mut Ui, on: &mut bool) -> Response {
    let (rect, mut resp) = ui.allocate_exact_size(vec2(34.0, 19.0), Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let t = ui.ctx().animate_bool_with_time(resp.id, *on, 0.18);
    let t = theme::ease_out(t);
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(10), theme::mix(theme::INK4, theme::BONE, t));
    let x = egui::lerp(rect.min.x + 9.5..=rect.max.x - 9.5, t);
    p.circle_filled(pos2(x, rect.center().y), 6.5, theme::mix(theme::MUTED, theme::INK0, t));
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

/// Segment seçici: kayan bir kemik zemin seçili parçayı izler.
pub fn segmented<T: PartialEq + Copy>(ui: &mut Ui, id: Id, options: &[(T, &str)], value: &mut T) -> bool {
    let font = theme::strong(12.0);
    let widths: Vec<f32> = options.iter().map(|(_, l)| theme::text_width(ui.ctx(), l, font.clone()) + 22.0).collect();
    let total: f32 = widths.iter().sum::<f32>() + 6.0;
    let (rect, _) = ui.allocate_exact_size(vec2(total, 30.0), Sense::hover());
    let p = ui.painter().clone();
    p.rect_filled(rect, CornerRadius::same(theme::R_SM + 2), theme::INK1);
    p.rect_stroke(rect, CornerRadius::same(theme::R_SM + 2), Stroke::new(1.0, theme::line()), StrokeKind::Inside);
    let mut x = rect.min.x + 3.0;
    let mut changed = false;
    let mut sel_x = x;
    let mut sel_w = widths.first().copied().unwrap_or(0.0);
    let mut rects = Vec::new();
    for (i, (v, _)) in options.iter().enumerate() {
        let r = Rect::from_min_size(pos2(x, rect.min.y + 3.0), vec2(widths[i], rect.height() - 6.0));
        if v == value {
            sel_x = x;
            sel_w = widths[i];
        }
        rects.push(r);
        x += widths[i];
    }
    let ax = ui.ctx().animate_value_with_time(id.with("x"), sel_x - rect.min.x, 0.2) + rect.min.x;
    let aw = ui.ctx().animate_value_with_time(id.with("w"), sel_w, 0.2);
    let sel = Rect::from_min_size(pos2(ax, rect.min.y + 3.0), vec2(aw, rect.height() - 6.0));
    p.rect_filled(sel, CornerRadius::same(theme::R_SM), theme::INK4);
    p.rect_stroke(sel, CornerRadius::same(theme::R_SM), Stroke::new(1.0, theme::bone_a(40)), StrokeKind::Inside);
    for (i, (v, label)) in options.iter().enumerate() {
        let resp = ui.interact(rects[i], id.with(i), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        if resp.clicked() && v != value {
            *value = *v;
            changed = true;
        }
        let active = v == value;
        let c = if active { theme::BONE } else if resp.hovered() { theme::TEXT } else { theme::MUTED };
        p.text(rects[i].center(), egui::Align2::CENTER_CENTER, *label, font.clone(), c);
    }
    changed
}

/// Çerçeveli metin alanı. Odaklanınca kenar kemik rengine döner.
pub fn field(ui: &mut Ui, text: &mut String, hint: &str, width: f32, password: bool) -> Response {
    field_font(ui, text, hint, width, password, theme::body(13.0))
}

pub fn field_font(ui: &mut Ui, text: &mut String, hint: &str, width: f32, password: bool, font: FontId) -> Response {
    let id = ui.next_auto_id();
    let focused = ui.memory(|m| m.focused()) == Some(id);
    let f = ui.ctx().animate_bool_with_time(id.with("f"), focused, 0.15);
    let out = egui::Frame::new()
        .fill(theme::INK1)
        .stroke(Stroke::new(1.0, theme::mix(theme::line_strong(), theme::bone_a(110), f)))
        .corner_radius(CornerRadius::same(theme::R_SM + 1))
        .inner_margin(Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.add(
                TextEdit::singleline(text)
                    .id(id)
                    .frame(egui::Frame::NONE)
                    .hint_text(egui::RichText::new(hint).color(theme::FAINT))
                    .font(font)
                    .text_color(theme::BONE)
                    .password(password)
                    // Mono ve gövde yazısı aynı yükseklikte, dikey ortada dursun
                    .min_size(egui::vec2(0.0, 22.0))
                    .align(egui::Align2::LEFT_CENTER)
                    .desired_width(width - 22.0),
            )
        });
    out.inner
}

pub fn multiline_field(ui: &mut Ui, text: &mut String, hint: &str, width: f32, rows: usize, code: bool) -> Response {
    let id = ui.next_auto_id();
    let focused = ui.memory(|m| m.focused()) == Some(id);
    let f = ui.ctx().animate_bool_with_time(id.with("f"), focused, 0.15);
    egui::Frame::new()
        .fill(theme::INK1)
        .stroke(Stroke::new(1.0, theme::mix(theme::line_strong(), theme::bone_a(110), f)))
        .corner_radius(CornerRadius::same(theme::R_SM + 1))
        .inner_margin(Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.add(
                TextEdit::multiline(text)
                    .id(id)
                    .frame(egui::Frame::NONE)
                    .hint_text(egui::RichText::new(hint).color(theme::FAINT))
                    .font(if code { theme::mono(12.5) } else { theme::body(13.0) })
                    .text_color(theme::BONE)
                    .desired_rows(rows)
                    .desired_width(width - 22.0),
            )
        })
        .inner
}

/// Seçilebilir küçük etiket.
pub fn chip(ui: &mut Ui, text: &str, selected: bool) -> Response {
    let font = theme::body(12.0);
    let w = theme::text_width(ui.ctx(), text, font.clone()) + 20.0;
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 26.0), Sense::click());
    let h = ui.ctx().animate_bool_with_time(resp.id.with("h"), resp.hovered(), 0.12);
    let s = ui.ctx().animate_bool_with_time(resp.id.with("s"), selected, 0.18);
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(13), theme::mix(theme::mix(theme::INK2, theme::INK3, h), theme::INK4, s));
    p.rect_stroke(rect, CornerRadius::same(13), Stroke::new(1.0, theme::mix(theme::line(), theme::bone_a(90), s)), StrokeKind::Inside);
    p.text(rect.center(), egui::Align2::CENTER_CENTER, text, font, theme::mix(theme::mix(theme::MUTED, theme::TEXT, h), theme::BONE, s));
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

/// Bölüm başlığı: küçük kemik çizgi + metin.
pub fn section(ui: &mut Ui, title: &str) {
    ui.add_space(4.0);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::hover());
    let p = ui.painter();
    p.hline(rect.min.x..=rect.min.x + 10.0, rect.center().y, Stroke::new(1.5, theme::bone_a(110)));
    p.text(pos2(rect.min.x + 18.0, rect.center().y), egui::Align2::LEFT_CENTER, title, theme::display(14.5), theme::BONE);
}

pub fn hint(ui: &mut Ui, text: &str) {
    let width = ui.available_width();
    let mut job = egui::text::LayoutJob::simple(text.to_owned(), theme::body(12.0), theme::MUTED, width);
    job.wrap.max_width = width;
    ui.add(egui::Label::new(job));
}

/// İnce yatay ayraç.
pub fn divider(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 9.0), Sense::hover());
    ui.painter().hline(rect.x_range(), rect.center().y, Stroke::new(1.0, theme::line()));
}

/// Satır düzeni: solda etiket ve açıklama, sağda denetim.
pub fn setting_row(ui: &mut Ui, label: &str, desc: &str, control: impl FnOnce(&mut Ui)) {
    let width = ui.available_width();
    ui.horizontal(|ui| {
        ui.set_min_height(40.0);
        ui.vertical(|ui| {
            ui.set_width((width - 260.0).max(180.0));
            ui.label(egui::RichText::new(label).font(theme::strong(13.0)).color(theme::BONE));
            if !desc.is_empty() {
                let mut job = egui::text::LayoutJob::simple(desc.to_owned(), theme::body(12.0), theme::MUTED, (width - 270.0).max(170.0));
                job.wrap.max_width = (width - 270.0).max(170.0);
                ui.add(egui::Label::new(job));
            }
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), control);
    });
    ui.add_space(6.0);
}

/// Süre biçimi: "2,4 sn", "1 dk 12 sn".
pub fn fmt_duration(ms: u64) -> String {
    if ms < 1000 {
        format!("{ms} ms")
    } else if ms < 60_000 {
        format!("{:.1} sn", ms as f32 / 1000.0).replace('.', ",")
    } else {
        format!("{} dk {} sn", ms / 60_000, (ms % 60_000) / 1000)
    }
}

/// Türkçe binlik ayraçlı sayı: 12.450
pub fn fmt_int(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push('.');
        }
        out.push(c);
    }
    out
}

pub fn fmt_tokens(n: u64) -> String {
    if n >= 1_000_000 {
        format!("{:.1}M", n as f64 / 1_000_000.0).replace('.', ",")
    } else if n >= 1000 {
        format!("{:.1}K", n as f64 / 1000.0).replace('.', ",")
    } else {
        n.to_string()
    }
}

/// Göreli zaman: "şimdi", "5 dk önce", "dün", "3 gün önce".
pub fn fmt_ago(ts_ms: i64) -> String {
    let now = crate::model::now_ms();
    let d = (now - ts_ms).max(0) / 1000;
    match d {
        0..60 => "şimdi".into(),
        60..3600 => format!("{} dk", d / 60),
        3600..86_400 => format!("{} sa", d / 3600),
        86_400..172_800 => "dün".into(),
        _ => format!("{} gün", d / 86_400),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers() {
        assert_eq!(fmt_int(8450000), "8.450.000");
        assert_eq!(fmt_int(999), "999");
        assert_eq!(fmt_tokens(12_400), "12,4K");
        assert_eq!(fmt_duration(2400), "2,4 sn");
    }
}
