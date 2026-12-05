//! Yazı alanı ve karşılama ekranı.

use egui::{Align2, CornerRadius, CursorIcon, Id, Key, KeyboardShortcut, Margin, Modifiers, Rect, Sense, Stroke, StrokeKind, TextEdit, Ui, UiBuilder, pos2, vec2};

use super::widgets::{self, Tone};
use crate::app::{Action, App, Overlay};
use crate::config::PRESETS;
use crate::model::Mode;
use crate::theme::{self, Icon};

struct Suggestion {
    label: String,
    detail: String,
    insert: String,
    run: bool,
}

fn builtin_commands() -> Vec<(&'static str, &'static str)> {
    vec![
        ("yeni", "Yeni iz başlat"),
        ("klasor", "Çalışma klasörünü seç"),
        ("model", "Modeli değiştir"),
        ("mod", "Onay modunu değiştir (plan, sor, düzenle, serbest)"),
        ("stil", "Yanıt stili: dengeli, kısa, açıklayıcı"),
        ("init", "Proje için OPENCROW.md oluştur"),
        ("ozet", "Uzun konuşmayı özetleyip bağlamı küçült"),
        ("geri-al", "Son turdaki dosya değişikliklerini geri al"),
        ("degisiklikler", "Değişen dosyaları masada göster"),
        ("gorevler", "Görev listesini masada göster"),
        ("konsol", "Masadaki konsolu aç"),
        ("kopyala", "Son yanıtı panoya kopyala"),
        ("aktar", "Sohbeti Markdown dosyası olarak kaydet"),
        ("bellek", "Yüklü talimatları ve izin kurallarını göster"),
        ("beceriler", "Kullanılabilir becerileri listele"),
        ("mcp", "MCP sunucularını yönet"),
        ("ayarlar", "Ayarları aç"),
        ("yardim", "Kısayolları göster"),
    ]
}

fn fuzzy(hay: &str, needle: &str) -> Option<i32> {
    if needle.is_empty() {
        return Some(0);
    }
    let h = hay.to_lowercase();
    let n = needle.to_lowercase();
    if let Some(pos) = h.find(&n) {
        let base = if pos == 0 { 1000 } else { 700 };
        let file_bonus = h.rsplit('/').next().map(|f| if f.starts_with(&n) { 200 } else { 0 }).unwrap_or(0);
        return Some(base + file_bonus - h.len() as i32);
    }
    let mut it = h.chars();
    let mut score = 300;
    for c in n.chars() {
        let mut gap = 0;
        loop {
            match it.next() {
                Some(x) if x == c => break,
                Some(_) => gap += 1,
                None => return None,
            }
        }
        score -= gap.min(20);
    }
    Some(score - h.len() as i32 / 4)
}

fn suggestions(app: &App) -> Vec<Suggestion> {
    let text = &app.composer.text;
    if text.starts_with('/') && !text.contains(char::is_whitespace) {
        let q = &text[1..];
        let mut out: Vec<(i32, Suggestion)> = Vec::new();
        for (name, desc) in builtin_commands() {
            if let Some(s) = fuzzy(name, q) {
                let run = !matches!(name, "model" | "mod" | "stil");
                out.push((s + 50, Suggestion { label: format!("/{name}"), detail: desc.into(), insert: format!("/{name}"), run }));
            }
        }
        for sk in &app.skills {
            if let Some(s) = fuzzy(&sk.name, q) {
                out.push((s, Suggestion { label: format!("/{}", sk.name), detail: format!("Beceri · {}", sk.description), insert: format!("/{} ", sk.name), run: false }));
            }
        }
        out.sort_by(|a, b| b.0.cmp(&a.0));
        return out.into_iter().map(|(_, s)| s).take(8).collect();
    }
    // @dosya: son sözcük @ ile başlıyorsa
    let last = text.rsplit(char::is_whitespace).next().unwrap_or("");
    if let Some(q) = last.strip_prefix('@')
        && !app.file_index.is_empty()
    {
        let mut out: Vec<(i32, &String)> = app.file_index.iter().filter_map(|f| fuzzy(f, q).map(|s| (s, f))).collect();
        out.sort_by(|a, b| b.0.cmp(&a.0));
        return out
            .into_iter()
            .take(8)
            .map(|(_, f)| Suggestion { label: f.rsplit('/').next().unwrap_or(f).to_string(), detail: f.clone(), insert: f.clone(), run: false })
            .collect();
    }
    Vec::new()
}

/// Yazı alanını çizer; kullandığı yüksekliği döndürür.
pub fn draw(app: &mut App, ui: &mut Ui, area: Rect, col_x: f32, col_w: f32) -> f32 {
    let ctx = ui.ctx().clone();
    let id = Id::unique("composer");
    let edit_id = id.with("edit");
    let busy = app.busy_here();

    // Öneri listesi ve klavye gezintisi (TextEdit tuşları yemeden önce)
    let sugg = suggestions(app);
    let has_sugg = !sugg.is_empty() && app.overlay == Overlay::None;
    let focused = ctx.memory(|m| m.focused()) == Some(edit_id);
    if has_sugg && focused {
        app.composer.popup_sel = app.composer.popup_sel.min(sugg.len() - 1);
        let (up, down, tab, enter) = ctx.input_mut(|i| {
            (
                i.consume_key(Modifiers::NONE, Key::ArrowUp),
                i.consume_key(Modifiers::NONE, Key::ArrowDown),
                i.consume_key(Modifiers::NONE, Key::Tab),
                i.consume_key(Modifiers::NONE, Key::Enter),
            )
        });
        if up {
            app.composer.popup_sel = (app.composer.popup_sel + sugg.len() - 1) % sugg.len();
        }
        if down {
            app.composer.popup_sel = (app.composer.popup_sel + 1) % sugg.len();
        }
        if tab || enter {
            apply_suggestion(app, &sugg[app.composer.popup_sel], enter);
        }
    } else {
        app.composer.popup_sel = 0;
        if focused {
            // Enter gönderir; Shift+Enter yeni satır (TextEdit'in return_key ayarı)
            let send = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));
            if send {
                app.actions.push(Action::Send);
            }
            // Boş alanda yukarı ok: son mesajı geri getir
            if app.composer.text.is_empty() && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowUp)) {
                let last = app.session().messages.iter().rev().find(|m| m.role == crate::model::Role::User).map(|m| m.content.clone());
                if let Some(t) = last {
                    app.composer.text = t;
                }
            }
        }
    }

    let pad_bottom = 16.0;
    let att_h = if app.composer.attachments.is_empty() { 0.0 } else { 34.0 };
    let max_text_h = (area.height().max(400.0) * 0.4).min(260.0);
    let text_h: f32 = ctx.data(|d| d.get_temp::<f32>(id.with("th"))).unwrap_or(22.0f32).clamp(22.0, max_text_h);
    let card_h = 14.0 + att_h + text_h + 8.0 + 34.0 + 6.0;
    let queue_h = if app.queue.is_empty() { 0.0 } else { 22.0 };
    let total = card_h + pad_bottom + 12.0 + queue_h;
    let card = Rect::from_min_size(pos2(col_x, area.max.y - pad_bottom - card_h), vec2(col_w, card_h));

    let p = ui.painter().clone();
    // Gölge ve kart
    for k in 1..=4 {
        let e = k as f32 * 3.0;
        p.rect_filled(card.expand(e).translate(vec2(0.0, 3.0)), CornerRadius::same(theme::R_LG + k as u8 * 3), egui::Color32::from_black_alpha(14));
    }
    let f = ctx.animate_bool_with_time(id.with("focus"), focused, 0.18);
    p.rect_filled(card, CornerRadius::same(theme::R_LG + 2), theme::INK2);
    p.rect_stroke(card, CornerRadius::same(theme::R_LG + 2), Stroke::new(1.0, theme::mix(theme::line_strong(), theme::bone_a(70), f)), StrokeKind::Inside);
    if busy {
        theme::sheen_border(&p, card, (theme::R_LG + 2) as f32, app.now, 0.55 * app.motion().max(0.3));
    }

    // Sıradaki mesajlar
    if !app.queue.is_empty() {
        let qr = Rect::from_min_size(pos2(card.min.x + 6.0, card.min.y - 22.0), vec2(card.width() - 12.0, 18.0));
        p.text(qr.left_center(), Align2::LEFT_CENTER, format!("Sırada {} mesaj · tur bitince gönderilecek", app.queue.len()), theme::body(11.5), theme::MUTED);
    }

    // Ekler
    let mut y = card.min.y + 12.0;
    if !app.composer.attachments.is_empty() {
        let mut x = card.min.x + 12.0;
        let names: Vec<(String, bool)> = app.composer.attachments.iter().map(|a| (a.name.clone(), a.kind == "image")).collect();
        for (i, (name, img)) in names.iter().enumerate() {
            let font = theme::body(11.5);
            let tw = theme::text_width(&ctx, name, font.clone()).min(160.0);
            let r = Rect::from_min_size(pos2(x, y), vec2(tw + 52.0, 26.0));
            if r.max.x > card.max.x - 12.0 {
                break;
            }
            p.rect_filled(r, CornerRadius::same(7), theme::INK1);
            p.rect_stroke(r, CornerRadius::same(7), Stroke::new(1.0, theme::line()), StrokeKind::Inside);
            super::filetypes::badge(&p, Rect::from_center_size(pos2(r.min.x + 13.0, r.center().y), vec2(14.0, 14.0)), name, if *img { super::filetypes::Cat::Image } else { super::filetypes::category(name) }, 0.6);
            p.text(pos2(r.min.x + 25.0, r.center().y), Align2::LEFT_CENTER, theme::elide(&ctx, name, &font, 160.0), font, theme::TEXT);
            let xr = Rect::from_center_size(pos2(r.max.x - 12.0, r.center().y), vec2(16.0, 16.0));
            if widgets::icon_button_at(ui, xr, id.with(("rm", i)), Icon::Close, "Kaldır", false).clicked() {
                app.actions.push(Action::RemoveAttachment(i));
            }
            x = r.max.x + 6.0;
        }
        y += att_h;
    }

    // Metin alanı
    let text_rect = Rect::from_min_size(pos2(card.min.x + 16.0, y), vec2(card.width() - 32.0, text_h));
    let hint = if busy {
        "Yazmaya devam et; Enter sıraya alır"
    } else if app.workspace().is_none() {
        "Bir şey sor ya da önce klasör seç  ·  / komutlar"
    } else {
        "Ne yapalım?  ·  / komutlar  ·  @ dosya"
    };
    {
        let mut child = ui.new_child(UiBuilder::new().max_rect(Rect::from_min_size(text_rect.min, vec2(text_rect.width(), max_text_h))));
        child.set_clip_rect(text_rect.expand2(vec2(4.0, 2.0)));
        let out = egui::ScrollArea::vertical().id_salt(id.with("sc")).max_height(max_text_h).auto_shrink([false, true]).show(&mut child, |ui| {
            TextEdit::multiline(&mut app.composer.text)
                .id(edit_id)
                .frame(egui::Frame::NONE)
                .hint_text(egui::RichText::new(hint).color(theme::FAINT))
                .font(theme::body(14.0))
                .text_color(theme::BONE)
                .desired_rows(1)
                .desired_width(text_rect.width())
                .return_key(Some(KeyboardShortcut::new(Modifiers::SHIFT, Key::Enter)))
                .show(ui)
        });
        let measured = out.inner.response.rect.height().max(22.0);
        if (measured - text_h).abs() > 0.5 {
            ctx.data_mut(|d| d.insert_temp(id.with("th"), measured));
            ctx.request_repaint();
        }
        if app.composer.focus && app.overlay == Overlay::None {
            out.inner.response.request_focus();
            app.composer.focus = false;
        }
    }

    // Alt şerit
    let bar = Rect::from_min_size(pos2(card.min.x + 8.0, card.max.y - 40.0), vec2(card.width() - 16.0, 34.0));
    let mut bx = bar.min.x;
    let attach = Rect::from_min_size(pos2(bx, bar.min.y + 2.0), vec2(30.0, 30.0));
    if widgets::icon_button_at(ui, attach, id.with("attach"), Icon::Clip, "Dosya ya da görsel ekle (sürükleyip bırakabilirsin)", false).clicked() {
        app.actions.push(Action::PickAttachment);
    }
    bx = attach.max.x + 4.0;
    bx = mode_dial(app, ui, pos2(bx, bar.center().y)) + 6.0;
    bx = model_chip(app, ui, pos2(bx, bar.center().y), bar.max.x - 140.0) + 6.0;
    let _ = bx;

    // Sağ: bağlam göstergesi + gönder/durdur
    let send_r = Rect::from_center_size(pos2(bar.max.x - 16.0, bar.center().y), vec2(32.0, 32.0));
    let can_send = !app.composer.text.trim().is_empty() || !app.composer.attachments.is_empty();
    let sresp = ui.interact(send_r, id.with("send"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    let sh = ctx.animate_bool_with_time(id.with("sh"), sresp.hovered(), 0.12);
    let active = busy || can_send;
    let a = ctx.animate_bool_with_time(id.with("sa"), active, 0.18);
    let fill = if busy && !can_send { theme::mix(theme::INK4, theme::INK5, sh) } else { theme::mix(theme::INK4, theme::mix(theme::BONE, egui::Color32::WHITE, sh * 0.3), a) };
    p.circle_filled(send_r.center(), 15.5, fill);
    if busy && !can_send {
        theme::icon(&p, send_r.shrink(9.0), Icon::Stop, theme::BONE);
        theme::spinner(&p, send_r.center(), 17.5, app.now, 0.0);
    } else {
        theme::icon(&p, send_r.shrink(8.5), Icon::Send, theme::mix(theme::MUTED, theme::INK0, a));
    }
    let sresp = sresp.on_hover_text(if busy && !can_send { "Durdur  (Esc)" } else if busy { "Sıraya al  (Enter)" } else { "Gönder  (Enter)" });
    if sresp.clicked() {
        if busy && !can_send {
            app.actions.push(Action::Stop);
        } else {
            app.actions.push(Action::Send);
        }
    }
    if !app.session().is_empty() {
        context_gauge(app, ui, pos2(send_r.min.x - 22.0, bar.center().y));
    }

    // Öneri açılır listesi (kartın üstünde)
    if has_sugg {
        let row_h = 32.0;
        let h = sugg.len() as f32 * row_h + 10.0;
        let pr = Rect::from_min_size(pos2(card.min.x, card.min.y - h - 8.0), vec2(card.width().min(520.0), h));
        let t = ctx.animate_bool_with_time(id.with("pop"), true, 0.12);
        let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, id.with("popl")));
        painter.rect_filled(pr.expand(4.0).translate(vec2(0.0, 4.0)), CornerRadius::same(16), egui::Color32::from_black_alpha(60));
        painter.rect_filled(pr, CornerRadius::same(theme::R_LG), theme::with_alpha(theme::INK3, t));
        painter.rect_stroke(pr, CornerRadius::same(theme::R_LG), Stroke::new(1.0, theme::line_strong()), StrokeKind::Inside);
        let mut chosen: Option<usize> = None;
        egui::Area::new(id.with("pop-area")).order(egui::Order::Foreground).fixed_pos(pr.min).show(&ctx, |ui| {
            for (i, s) in sugg.iter().enumerate() {
                let r = Rect::from_min_size(pos2(pr.min.x + 5.0, pr.min.y + 5.0 + i as f32 * row_h), vec2(pr.width() - 10.0, row_h));
                let resp = ui.interact(r, id.with(("s", i)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
                if resp.hovered() && ctx.input(|inp| inp.pointer.delta().length() > 0.0) {
                    app.composer.popup_sel = i;
                }
                let sel = i == app.composer.popup_sel;
                if sel {
                    painter.rect_filled(r, CornerRadius::same(8), theme::INK4);
                }
                let lf = theme::mono(12.5);
                painter.text(pos2(r.min.x + 12.0, r.center().y), Align2::LEFT_CENTER, &s.label, lf.clone(), if sel { theme::BONE } else { theme::TEXT });
                let lw = theme::text_width(&ctx, &s.label, lf);
                let df = theme::body(11.5);
                let avail = r.width() - lw - 36.0;
                if avail > 40.0 {
                    painter.text(pos2(r.min.x + 24.0 + lw, r.center().y), Align2::LEFT_CENTER, theme::elide(&ctx, &s.detail, &df, avail), df, theme::FAINT);
                }
                if resp.clicked() {
                    chosen = Some(i);
                }
            }
        });
        if let Some(i) = chosen {
            apply_suggestion(app, &sugg[i], true);
            app.composer.focus = true;
        }
    }

    // Sürükle-bırak vurgusu
    let hovering_files = ctx.input(|i| !i.raw.hovered_files.is_empty());
    let df = ctx.animate_bool_with_time(id.with("drop"), hovering_files, 0.15);
    if df > 0.01 {
        p.rect_filled(card, CornerRadius::same(theme::R_LG + 2), theme::with_alpha(theme::INK3, df * 0.92));
        p.rect_stroke(card.shrink(3.0), CornerRadius::same(theme::R_LG), Stroke::new(1.5, theme::bone_a((df * 160.0) as u8)), StrokeKind::Inside);
        p.text(card.center(), Align2::CENTER_CENTER, "Bırak: dosya ya da görsel eklenir, klasör çalışma alanı olur", theme::strong(13.0), theme::with_alpha(theme::BONE, df));
    }
    total
}

fn apply_suggestion(app: &mut App, s: &Suggestion, run: bool) {
    if s.label.starts_with('/') {
        if run && s.run {
            let cmd = s.insert.clone();
            app.composer.text.clear();
            app.actions.push(Action::Command(cmd));
        } else {
            app.composer.text = if s.insert.ends_with(' ') { s.insert.clone() } else { format!("{} ", s.insert) };
        }
    } else {
        // @dosya: son sözcüğü dosya yoluyla değiştir
        let text = app.composer.text.clone();
        let cut = text.rfind(|c: char| c.is_whitespace()).map(|i| i + 1).unwrap_or(0);
        app.composer.text = format!("{}@{} ", &text[..cut], s.insert);
        if let Some(root) = app.workspace() {
            app.actions.push(Action::AttachPath(root.join(&s.insert)));
            let t = app.composer.text.clone();
            app.composer.text = t;
        }
    }
    app.composer.popup_sel = 0;
    app.composer.focus = true;
}

/// Dört kademeli mod kadranı: dolu çentik sayısı serbestliği gösterir.
fn mode_dial(app: &mut App, ui: &mut Ui, left_center: egui::Pos2) -> f32 {
    let ctx = ui.ctx().clone();
    let mode = app.settings.mode;
    let label = mode.label();
    let font = theme::strong(12.0);
    let w = theme::text_width(&ctx, label, font.clone()) + 46.0;
    let r = Rect::from_min_size(pos2(left_center.x, left_center.y - 14.0), vec2(w, 28.0));
    let id = Id::unique("mode-dial");
    let resp = ui.interact(r, id, Sense::click()).on_hover_cursor(CursorIcon::PointingHand).on_hover_text(format!("{}\nTıkla ya da Shift+Tab: sonraki mod", mode.hint()));
    let h = ctx.animate_bool_with_time(id.with("h"), resp.hovered(), 0.12);
    let p = ui.painter();
    p.rect_filled(r, CornerRadius::same(8), theme::mix(theme::INK2, theme::INK3, h));
    let level = Mode::ALL.iter().position(|m| *m == mode).unwrap_or(1);
    let anim = ctx.animate_value_with_time(id.with("lvl"), level as f32, 0.2);
    for k in 0..4 {
        let x = r.min.x + 11.0 + k as f32 * 5.5;
        let hgt = 6.0 + k as f32 * 2.2;
        let on = (anim - k as f32 + 1.0).clamp(0.0, 1.0);
        let col = if mode == Mode::Auto { theme::mix(theme::FAINT, theme::WARN, on) } else if mode == Mode::Plan { theme::mix(theme::FAINT, theme::TEXT, on) } else { theme::mix(theme::FAINT, theme::BONE, on) };
        let bar = Rect::from_min_max(pos2(x, r.center().y + 7.0 - hgt), pos2(x + 3.0, r.center().y + 7.0));
        p.rect_filled(bar, CornerRadius::same(1), col);
    }
    p.text(pos2(r.min.x + 36.0, r.center().y), Align2::LEFT_CENTER, label, font, if mode == Mode::Auto { theme::WARN } else { theme::BONE });
    if resp.clicked() {
        app.actions.push(Action::SetMode(mode.next()));
    }
    r.max.x
}

fn model_chip(app: &mut App, ui: &mut Ui, left_center: egui::Pos2, max_x: f32) -> f32 {
    let ctx = ui.ctx().clone();
    let model = app.settings.model();
    let label = if model.is_empty() { "Model seç".to_string() } else { model };
    let font = theme::mono(11.5);
    let avail = (max_x - left_center.x - 30.0).max(40.0);
    let shown = theme::elide(&ctx, &label, &font, avail.min(240.0));
    let w = theme::text_width(&ctx, &shown, font.clone()) + 30.0;
    let r = Rect::from_min_size(pos2(left_center.x, left_center.y - 14.0), vec2(w, 28.0));
    let id = Id::unique("model-chip");
    let resp = ui.interact(r, id, Sense::click()).on_hover_cursor(CursorIcon::PointingHand).on_hover_text("Model değiştir");
    let h = ctx.animate_bool_with_time(id.with("h"), resp.hovered(), 0.12);
    let p = ui.painter();
    p.rect_filled(r, CornerRadius::same(8), theme::mix(theme::INK2, theme::INK3, h));
    p.text(pos2(r.min.x + 10.0, r.center().y), Align2::LEFT_CENTER, shown, font, if app.settings.is_ready() { theme::TEXT } else { theme::WARN });
    // aşağı ok
    let c = pos2(r.max.x - 12.0, r.center().y);
    p.add(egui::Shape::line(vec![c + vec2(-3.0, -1.5), c + vec2(0.0, 1.5), c + vec2(3.0, -1.5)], Stroke::new(1.3, theme::MUTED)));
    if resp.clicked() {
        app.palette.open_with("model ");
        app.overlay = Overlay::Palette;
    }
    r.max.x
}

/// Bağlam doluluğu: ince bir halka.
fn context_gauge(app: &App, ui: &mut Ui, c: egui::Pos2) {
    let used = app.session().approx_tokens() as f32;
    let cap = app.settings.provider().map(|p| p.context_window as f32).unwrap_or(128_000.0).max(1000.0);
    let frac = (used / cap).clamp(0.0, 1.0);
    let p = ui.painter();
    // Dolu dilimli küçük pasta: dönen bir yükleme halkasıyla karışmasın diye halka değil
    let r = 6.5;
    let col = if frac > 0.85 { theme::ERR } else if frac > 0.6 { theme::WARN } else { theme::MUTED };
    p.circle_filled(c, r, theme::INK3);
    if frac > 0.005 {
        let steps = (frac * 48.0).ceil().max(2.0) as usize;
        let mut pts = vec![c];
        for k in 0..=steps {
            let a = -std::f32::consts::FRAC_PI_2 + std::f32::consts::TAU * frac * k as f32 / steps as f32;
            pts.push(c + vec2(a.cos(), a.sin()) * r);
        }
        if frac > 0.5 {
            // Yarıdan büyük dilim dışbükey değil: iki parçada çiz
            let mid = pts.len() / 2;
            p.add(egui::Shape::convex_polygon(pts[..=mid].to_vec(), col, Stroke::NONE));
            let mut rest = vec![c];
            rest.extend_from_slice(&pts[mid..]);
            p.add(egui::Shape::convex_polygon(rest, col, Stroke::NONE));
        } else {
            p.add(egui::Shape::convex_polygon(pts, col, Stroke::NONE));
        }
    }
    p.circle_stroke(c, r + 1.5, Stroke::new(1.0, theme::INK4));
    p.text(
        c - vec2(r + 7.0, 0.0),
        egui::Align2::RIGHT_CENTER,
        format!("%{:.0}", (frac * 100.0).max(1.0)),
        egui::FontId::monospace(10.5),
        theme::FAINT,
    );
    let resp = ui.interact(Rect::from_center_size(c - vec2(12.0, 0.0), vec2(46.0, 22.0)), Id::unique("ctx-gauge"), Sense::hover());
    resp.on_hover_text(format!(
        "Bağlam: yaklaşık {} / {} token (%{:.0})\nDolarsa /ozet ile küçült",
        widgets::fmt_int(used as u64),
        widgets::fmt_int(cap as u64),
        frac * 100.0
    ));
}

// ── Karşılama ──────────────────────────────────────────────────────────────

pub fn welcome(app: &mut App, ui: &mut Ui, rect: Rect, col_x: f32, col_w: f32) {
    let ctx = ui.ctx().clone();
    if app.settings.murmuration && app.motion() > 0.0 {
        let pointer = ctx.input(|i| i.pointer.hover_pos());
        let painter = ui.painter_at(rect);
        let dt = app.dt * app.motion();
        app.flock.step_and_paint(&painter, rect, dt, app.now, pointer, 1.0);
        ctx.request_repaint();
    }

    let mut child = ui.new_child(UiBuilder::new().id_salt("welcome").max_rect(rect));
    child.set_clip_rect(rect);
    egui::ScrollArea::vertical().id_salt("welcome-scroll").auto_shrink([false, false]).show(&mut child, |ui| {
        let inner_w = col_w.min(620.0);
        let x = col_x + (col_w - inner_w) / 2.0;
        let content_h_guess = 470.0;
        let top_pad = ((rect.height() - content_h_guess) * 0.38).max(28.0);
        ui.add_space(top_pad);
        let r = Rect::from_min_size(pos2(x, ui.cursor().min.y), vec2(inner_w, 1.0e6));
        ui.scope_builder(UiBuilder::new().max_rect(r), |ui| {
            // İşaret ve başlık
            let (hr, _) = ui.allocate_exact_size(vec2(inner_w, 112.0), Sense::hover());
            let p = ui.painter();
            let bob = ((app.now * 1.3).sin() as f32) * 2.0 * app.motion();
            let flap = (((app.now * 1.6).sin() as f32) * 0.5 + 0.5) * 0.35 * app.motion();
            theme::crow_mark(p, pos2(hr.center().x, hr.min.y + 30.0 + bob), 52.0, theme::BONE, flap, theme::INK1);
            p.text(pos2(hr.center().x, hr.min.y + 78.0), Align2::CENTER_CENTER, "Open Crow", theme::display(30.0), theme::BONE);
            p.text(pos2(hr.center().x, hr.min.y + 102.0), Align2::CENTER_CENTER, "Kendi anahtarınla çalışan yerel kodlama ajanı", theme::body(13.0), theme::MUTED);
            ui.add_space(22.0);

            if !app.settings.is_ready() {
                quick_setup(app, ui, inner_w);
            } else if app.workspace().is_none() {
                folder_card(app, ui, inner_w);
            } else {
                ready_card(app, ui, inner_w);
            }
        });
        ui.add_space(30.0);
    });
}

fn card_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(theme::INK2)
        .stroke(Stroke::new(1.0, theme::line_strong()))
        .corner_radius(CornerRadius::same(theme::R_LG))
        .inner_margin(Margin::same(20))
}

fn quick_setup(app: &mut App, ui: &mut Ui, w: f32) {
    card_frame().show(ui, |ui| {
        ui.set_width(w - 40.0);
        widgets::section(ui, "Bağlan");
        widgets::hint(ui, "OpenAI uyumlu herhangi bir sağlayıcı çalışır. Anahtar bu bilgisayarın kimlik deposunda saklanır, hiçbir yere gönderilmez.");
        ui.add_space(10.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            for (name, url, ctxw) in PRESETS {
                let sel = app.settings_ui.setup_url == *url;
                if widgets::chip(ui, name, sel).clicked() {
                    app.settings_ui.setup_name = name.to_string();
                    app.settings_ui.setup_url = url.to_string();
                    app.settings_ui.setup_ctx = *ctxw;
                }
            }
        });
        ui.add_space(12.0);
        let fw = w - 40.0;
        ui.label(egui::RichText::new("Adres").font(theme::strong(12.0)).color(theme::MUTED));
        widgets::field_font(ui, &mut app.settings_ui.setup_url, "https://api.example.com/v1", fw, false, theme::mono(12.5));
        ui.add_space(8.0);
        ui.label(egui::RichText::new("API anahtarı").font(theme::strong(12.0)).color(theme::MUTED));
        widgets::field_font(ui, &mut app.settings_ui.setup_key, "yerel sunucularda boş bırakılabilir", fw, true, theme::mono(12.5));
        ui.add_space(14.0);
        ui.horizontal(|ui| {
            let loading = app.models_loading.is_some();
            let enabled = !app.settings_ui.setup_url.trim().is_empty() && !loading;
            let label = if loading { "Modeller alınıyor…" } else { "Bağlan ve modelleri getir" };
            if ui.add_enabled_ui(enabled, |ui| widgets::button_ex(ui, label, Tone::Primary, Some(Icon::Plug), 34.0)).inner.clicked() {
                let id = app.settings_ui.commit_setup(&mut app.settings);
                app.actions.push(Action::FetchModels(id));
                app.actions.push(Action::SaveSettings);
            }
            if loading {
                theme::spinner(ui.painter(), ui.cursor().min + vec2(14.0, 17.0), 6.0, app.now, 0.0);
            }
        });
        // Modeller geldiyse seçim
        if let Some(p) = app.settings.provider().cloned()
            && !p.models.is_empty()
        {
            ui.add_space(14.0);
            widgets::divider(ui);
            ui.label(egui::RichText::new("Model seç").font(theme::strong(12.0)).color(theme::MUTED));
            ui.add_space(4.0);
            widgets::field(ui, &mut app.settings_ui.model_filter, "Ara", fw, false);
            ui.add_space(6.0);
            let q = app.settings_ui.model_filter.to_lowercase();
            egui::ScrollArea::vertical().id_salt("setup-models").max_height(180.0).show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                    for m in p.models.iter().filter(|m| q.is_empty() || m.to_lowercase().contains(&q)).take(120) {
                        if widgets::chip(ui, m, app.settings.model() == *m).clicked() {
                            app.actions.push(Action::SetModel(m.clone()));
                            if let Some(pp) = app.settings.providers.iter_mut().find(|x| x.id == p.id) {
                                pp.default_model = m.clone();
                            }
                        }
                    }
                });
            });
        }
    });
    ui.add_space(10.0);
    ui.horizontal(|ui| {
        if widgets::button_ex(ui, "Tüm ayarlar", Tone::Ghost, Some(Icon::Gear), 28.0).clicked() {
            app.actions.push(Action::OpenSettings(Some(crate::ui::settings::Section::Providers)));
        }
    });
}

fn folder_card(app: &mut App, ui: &mut Ui, w: f32) {
    card_frame().show(ui, |ui| {
        ui.set_width(w - 40.0);
        widgets::section(ui, "Bir klasörle başla");
        widgets::hint(ui, "Open Crow seçtiğin klasörde dosya okur, düzenler ve komut çalıştırır. Araçlar bu klasörün dışına çıkamaz. Klasörü pencereye sürükleyip de bırakabilirsin.");
        ui.add_space(12.0);
        if widgets::button_ex(ui, "Klasör seç", Tone::Primary, Some(Icon::FolderOpen), 34.0).clicked() {
            app.actions.push(Action::PickFolder);
        }
        let recents: Vec<std::path::PathBuf> = app.settings.recent_workspaces.iter().filter(|p| p.is_dir()).cloned().collect();
        if !recents.is_empty() {
            ui.add_space(14.0);
            ui.label(egui::RichText::new("Son kullanılanlar").font(theme::strong(12.0)).color(theme::MUTED));
            ui.add_space(4.0);
            for p in recents {
                recent_row(app, ui, &p, w - 40.0);
            }
        }
        ui.add_space(8.0);
        widgets::hint(ui, "Klasör seçmeden de sohbet edebilirsin; o zaman dosya ve komut araçları kapalı kalır.");
    });
}

fn recent_row(app: &mut App, ui: &mut Ui, path: &std::path::Path, w: f32) {
    let ctx = ui.ctx().clone();
    let (r, resp) = ui.allocate_exact_size(vec2(w, 36.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let h = ctx.animate_bool_with_time(Id::unique(("recent", path)), resp.hovered(), 0.12);
    let p = ui.painter();
    p.rect_filled(r, CornerRadius::same(8), theme::with_alpha(theme::INK3, h));
    super::filetypes::badge(p, Rect::from_center_size(pos2(r.min.x + 16.0, r.center().y), vec2(16.0, 14.0)), "", super::filetypes::Cat::Folder, 0.5 + h * 0.5);
    let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    p.text(pos2(r.min.x + 34.0, r.center().y), Align2::LEFT_CENTER, &name, theme::strong(13.0), theme::BONE);
    let nw = theme::text_width(&ctx, &name, theme::strong(13.0));
    let full = path.to_string_lossy().to_string();
    let mf = theme::mono(11.0);
    p.text(pos2(r.min.x + 44.0 + nw, r.center().y), Align2::LEFT_CENTER, theme::elide_path(&ctx, &full, &mf, w - nw - 70.0), mf, theme::FAINT);
    if resp.clicked() {
        app.actions.push(Action::SetWorkspace(path.to_path_buf()));
    }
}

fn ready_card(app: &mut App, ui: &mut Ui, w: f32) {
    let ws = app.workspace().unwrap_or_default();
    card_frame().show(ui, |ui| {
        ui.set_width(w - 40.0);
        ui.horizontal(|ui| {
            super::filetypes::badge(ui.painter(), Rect::from_min_size(ui.cursor().min + vec2(0.0, 3.0), vec2(18.0, 16.0)), "", super::filetypes::Cat::Folder, 1.0);
            ui.add_space(26.0);
            let name = ws.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            ui.label(egui::RichText::new(name).font(theme::display(17.0)).color(theme::BONE));
        });
        ui.label(egui::RichText::new(ws.to_string_lossy()).font(theme::mono(11.0)).color(theme::FAINT));
        ui.add_space(10.0);
        // Ortam özeti
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(14.0, 4.0);
            let files = app.file_index.len();
            let mcp_ready = app.mcp.tools().len();
            let items = [
                (format!("{} dosya", widgets::fmt_int(files as u64)), files > 0),
                (
                    if app.instructions.is_empty() { "talimat yok".to_string() } else { app.instructions.iter().map(|(f, _)| f.clone()).collect::<Vec<_>>().join(", ") },
                    !app.instructions.is_empty(),
                ),
                (format!("{} beceri", app.skills.len()), !app.skills.is_empty()),
                (format!("{} MCP aracı", mcp_ready), mcp_ready > 0),
                (format!("mod: {}", app.settings.mode.label()), true),
            ];
            for (t, on) in items {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 5.0;
                    let (d, _) = ui.allocate_exact_size(vec2(6.0, 16.0), Sense::hover());
                    ui.painter().circle_filled(d.center(), 2.5, if on { theme::BONE } else { theme::FAINT });
                    ui.label(egui::RichText::new(t).font(theme::body(12.0)).color(if on { theme::TEXT } else { theme::FAINT }));
                });
            }
        });
        if app.instructions.is_empty() {
            ui.add_space(6.0);
            if widgets::button_ex(ui, "OPENCROW.md oluştur", Tone::Ghost, Some(Icon::Book), 26.0).on_hover_text("Projeyi inceleyip talimat dosyası yazdırır (/init)").clicked() {
                app.actions.push(Action::Command("/init".into()));
            }
        }
    });
    ui.add_space(14.0);
    let prompts = [
        ("Projeyi tanı", "Bu projeyi incele: ne yapıyor, nasıl derleniyor ve çalıştırılıyor, ana parçalar neler? Kısa bir harita çıkar."),
        ("Testleri çalıştır", "Projenin testlerini bul ve çalıştır. Başarısız olan varsa nedenini bul ve düzelt."),
        ("Hata avı", "Kodda gözden kaçmış hataları ve riskli yerleri ara; en önemli beşini kanıtıyla listele."),
        ("README yaz", "Projeyi inceleyip açık, güncel bir README.md hazırla."),
    ];
    let cols = if w > 520.0 { 2 } else { 1 };
    let cw = (w - (cols as f32 - 1.0) * 10.0) / cols as f32;
    for chunk in prompts.chunks(cols) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            for (title, prompt) in chunk {
                prompt_tile(app, ui, title, prompt, cw);
            }
        });
        ui.add_space(10.0);
    }
}

fn prompt_tile(app: &mut App, ui: &mut Ui, title: &str, prompt: &str, w: f32) {
    let ctx = ui.ctx().clone();
    let (r, resp) = ui.allocate_exact_size(vec2(w, 64.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let h = ctx.animate_bool_with_time(Id::unique(("tile", title)), resp.hovered(), 0.15);
    let p = ui.painter();
    p.rect_filled(r, CornerRadius::same(theme::R_MD), theme::mix(theme::INK2, theme::INK3, h));
    p.rect_stroke(r, CornerRadius::same(theme::R_MD), Stroke::new(1.0, theme::mix(theme::line(), theme::bone_a(60), h)), StrokeKind::Inside);
    p.text(pos2(r.min.x + 14.0, r.min.y + 18.0), Align2::LEFT_CENTER, title, theme::strong(13.0), theme::BONE);
    let df = theme::body(11.5);
    p.text(pos2(r.min.x + 14.0, r.min.y + 40.0), Align2::LEFT_CENTER, theme::elide(&ctx, prompt, &df, w - 50.0), df, theme::MUTED);
    let ax = r.max.x - 18.0 + h * 3.0;
    theme::icon(p, Rect::from_center_size(pos2(ax, r.min.y + 18.0), vec2(12.0, 12.0)), Icon::Arrow, theme::mix(theme::FAINT, theme::BONE, h));
    if resp.clicked() {
        app.actions.push(Action::SendText(prompt.to_string()));
    }
}
