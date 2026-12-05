//! "Kuzgun" tasarım dili: sıcak mürekkep zemin, kemik rengi metin, tek canlı renk olarak
//! karga tüyünün yanardöner parıltısı. Parıltı yalnızca bir şey o an çalışıyorsa görünür.

use std::sync::Arc;

use egui::epaint::text::{FontData, FontDefinitions, FontTweak, VariationCoords};
use egui::{
    Color32, CornerRadius, FontFamily, FontId, Painter, Pos2, Rect, Shape, Stroke, StrokeKind,
    pos2, vec2,
};

// ── Renkler ────────────────────────────────────────────────────────────────

pub const INK0: Color32 = Color32::from_rgb(0x0B, 0x0A, 0x09); // pencere zemini
pub const INK1: Color32 = Color32::from_rgb(0x11, 0x10, 0x0E); // yan yüzeyler
pub const INK2: Color32 = Color32::from_rgb(0x17, 0x15, 0x13); // kart
pub const INK3: Color32 = Color32::from_rgb(0x1F, 0x1C, 0x19); // yükseltilmiş, üzerine gelince
pub const INK4: Color32 = Color32::from_rgb(0x2A, 0x26, 0x22); // etkin
pub const INK5: Color32 = Color32::from_rgb(0x38, 0x33, 0x2D); // en açık yüzey

pub const BONE: Color32 = Color32::from_rgb(0xEE, 0xE7, 0xD8); // başlık, birincil
pub const TEXT: Color32 = Color32::from_rgb(0xCD, 0xC5, 0xB5); // gövde
pub const MUTED: Color32 = Color32::from_rgb(0x93, 0x8B, 0x7D); // ikincil
pub const FAINT: Color32 = Color32::from_rgb(0x64, 0x5E, 0x54); // sönük

pub const OK: Color32 = Color32::from_rgb(0x96, 0xBC, 0x7E); // yosun
pub const WARN: Color32 = Color32::from_rgb(0xDE, 0xA8, 0x5C); // kehribar
pub const ERR: Color32 = Color32::from_rgb(0xDE, 0x70, 0x5D); // pas

pub const DIFF_ADD_BG: Color32 = Color32::from_rgba_premultiplied(0x14, 0x22, 0x12, 0xC0);
pub const DIFF_DEL_BG: Color32 = Color32::from_rgba_premultiplied(0x2A, 0x12, 0x0E, 0xC0);

pub fn line() -> Color32 {
    Color32::from_rgba_unmultiplied(236, 226, 206, 16)
}
pub fn line_strong() -> Color32 {
    Color32::from_rgba_unmultiplied(236, 226, 206, 34)
}
pub fn bone_a(a: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(0xEE, 0xE7, 0xD8, a)
}

/// Tüy parıltısı paleti: camgöbeği → çivit → menekşe → camgöbeği.
const SHEEN: [[f32; 3]; 4] = [
    [0x5E as f32, 0xD6 as f32, 0xC4 as f32],
    [0x7C as f32, 0x8E as f32, 0xF8 as f32],
    [0xB2 as f32, 0x8C as f32, 0xEE as f32],
    [0x5E as f32, 0xD6 as f32, 0xC4 as f32],
];

/// `phase` 0..1 arası döngü. Yanardöner rengi verir.
pub fn sheen(phase: f32) -> Color32 {
    let p = phase.rem_euclid(1.0) * 3.0;
    let i = p.floor() as usize;
    let t = smooth(p - i as f32);
    let a = SHEEN[i.min(2)];
    let b = SHEEN[(i + 1).min(3)];
    Color32::from_rgb(
        (a[0] + (b[0] - a[0]) * t) as u8,
        (a[1] + (b[1] - a[1]) * t) as u8,
        (a[2] + (b[2] - a[2]) * t) as u8,
    )
}

pub fn sheen_a(phase: f32, alpha: f32) -> Color32 {
    let c = sheen(phase);
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), (alpha.clamp(0.0, 1.0) * 255.0) as u8)
}

pub fn with_alpha(c: Color32, alpha: f32) -> Color32 {
    let [r, g, b, a] = c.to_srgba_unmultiplied();
    Color32::from_rgba_unmultiplied(r, g, b, (a as f32 * alpha.clamp(0.0, 1.0)) as u8)
}

pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    let [ar, ag, ab, aa] = a.to_srgba_unmultiplied();
    let [br, bg, bb, ba] = b.to_srgba_unmultiplied();
    Color32::from_rgba_unmultiplied(l(ar, br), l(ag, bg), l(ab, bb), l(aa, ba))
}

pub fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

pub fn ease_out(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

// ── Ölçüler ────────────────────────────────────────────────────────────────

pub const R_LG: u8 = 14;
pub const R_MD: u8 = 10;
pub const R_SM: u8 = 7;

pub const TITLE_H: f32 = 42.0;

// ── Yazı ───────────────────────────────────────────────────────────────────

pub const DISPLAY: &str = "display";
pub const STRONG: &str = "strong";

pub fn body(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}
pub fn strong(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(STRONG.into()))
}
pub fn display(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(DISPLAY.into()))
}
pub fn mono(size: f32) -> FontId {
    FontId::new(size, FontFamily::Monospace)
}

fn system_font(name: &str) -> Option<Vec<u8>> {
    let windir = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into());
    let candidates = [
        format!("{windir}\\Fonts\\{name}"),
        format!("/usr/share/fonts/truetype/{name}"),
        format!("/Library/Fonts/{name}"),
        format!("/System/Library/Fonts/{name}"),
    ];
    candidates.iter().find_map(|p| std::fs::read(p).ok())
}

/// Sistem yazı tiplerini yükler. Bulunamazsa egui'nin gömülü yazıları yedek olarak kalır.
pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let fallback_prop = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    let fallback_mono = fonts.families.get(&FontFamily::Monospace).cloned().unwrap_or_default();

    let mut body_chain: Vec<String> = Vec::new();
    let mut strong_chain: Vec<String> = Vec::new();
    let mut display_chain: Vec<String> = Vec::new();
    let mut mono_chain: Vec<String> = Vec::new();

    if let Some(bytes) = system_font("SegUIVar.ttf") {
        let shared = bytes;
        fonts.font_data.insert(
            "segoe-body".into(),
            Arc::new(FontData::from_owned(shared.clone()).tweak(FontTweak {
                coords: VariationCoords::new([(b"wght", 400.0)]),
                ..Default::default()
            })),
        );
        fonts.font_data.insert(
            "segoe-strong".into(),
            Arc::new(FontData::from_owned(shared).tweak(FontTweak {
                coords: VariationCoords::new([(b"wght", 620.0)]),
                ..Default::default()
            })),
        );
        body_chain.push("segoe-body".into());
        strong_chain.push("segoe-strong".into());
    } else {
        if let Some(bytes) = system_font("segoeui.ttf") {
            fonts.font_data.insert("segoe-body".into(), Arc::new(FontData::from_owned(bytes)));
            body_chain.push("segoe-body".into());
        }
        if let Some(bytes) = system_font("segoeuib.ttf") {
            fonts.font_data.insert("segoe-strong".into(), Arc::new(FontData::from_owned(bytes)));
            strong_chain.push("segoe-strong".into());
        }
    }

    if let Some(bytes) = system_font("bahnschrift.ttf") {
        fonts.font_data.insert(
            "bahn-display".into(),
            Arc::new(FontData::from_owned(bytes).tweak(FontTweak {
                coords: VariationCoords::new([(b"wght", 560.0), (b"wdth", 82.0)]),
                ..Default::default()
            })),
        );
        display_chain.push("bahn-display".into());
    }

    if let Some(bytes) = system_font("CascadiaMono.ttf") {
        fonts.font_data.insert(
            "cascadia".into(),
            Arc::new(FontData::from_owned(bytes).tweak(FontTweak { scale: 0.96, ..Default::default() })),
        );
        mono_chain.push("cascadia".into());
    }

    // Türkçe ve sembol yedekleri için egui'nin kendi yazıları zincirin sonunda kalır.
    body_chain.extend(fallback_prop.iter().cloned());
    if strong_chain.is_empty() {
        strong_chain = body_chain.clone();
    } else {
        strong_chain.extend(body_chain.iter().cloned());
    }
    if display_chain.is_empty() {
        display_chain = strong_chain.clone();
    } else {
        display_chain.extend(strong_chain.iter().cloned());
    }
    mono_chain.extend(fallback_mono.iter().cloned());
    mono_chain.extend(body_chain.iter().cloned());

    fonts.families.insert(FontFamily::Proportional, body_chain);
    fonts.families.insert(FontFamily::Monospace, mono_chain);
    fonts.families.insert(FontFamily::Name(STRONG.into()), strong_chain);
    fonts.families.insert(FontFamily::Name(DISPLAY.into()), display_chain);
    ctx.set_fonts(fonts);
}

/// egui'nin varsayılan görünümünü tamamen bizim dilimize çevirir.
pub fn install_style(ctx: &egui::Context) {
    ctx.all_styles_mut(|style| {
        use egui::{TextStyle, style::Selection};
        style.text_styles = [
            (TextStyle::Small, body(11.5)),
            (TextStyle::Body, body(13.5)),
            (TextStyle::Button, body(13.0)),
            (TextStyle::Heading, display(20.0)),
            (TextStyle::Monospace, mono(12.5)),
        ]
        .into();

        let s = &mut style.spacing;
        s.item_spacing = vec2(8.0, 6.0);
        s.button_padding = vec2(10.0, 5.0);
        s.interact_size = vec2(24.0, 26.0);
        s.scroll = egui::style::ScrollStyle {
            floating: true,
            bar_width: 8.0,
            floating_width: 3.0,
            floating_allocated_width: 0.0,
            handle_min_length: 28.0,
            bar_inner_margin: 3.0,
            bar_outer_margin: 2.0,
            dormant_background_opacity: 0.0,
            active_background_opacity: 0.0,
            interact_background_opacity: 0.0,
            dormant_handle_opacity: 0.0,
            active_handle_opacity: 0.45,
            interact_handle_opacity: 0.8,
            ..egui::style::ScrollStyle::floating()
        };

        let v = &mut style.visuals;
        v.dark_mode = true;
        v.override_text_color = None;
        v.panel_fill = INK0;
        v.window_fill = INK2;
        v.extreme_bg_color = INK0;
        v.faint_bg_color = INK2;
        v.text_edit_bg_color = Some(INK1);
        v.window_stroke = Stroke::new(1.0, line_strong());
        v.window_corner_radius = CornerRadius::same(R_LG);
        v.menu_corner_radius = CornerRadius::same(R_MD);
        v.window_shadow = egui::epaint::Shadow { offset: [0, 14], blur: 36, spread: 0, color: Color32::from_black_alpha(150) };
        v.popup_shadow = egui::epaint::Shadow { offset: [0, 10], blur: 26, spread: 0, color: Color32::from_black_alpha(140) };
        v.hyperlink_color = BONE;
        v.selection = Selection { bg_fill: Color32::from_rgba_unmultiplied(124, 142, 248, 70), stroke: Stroke::new(1.0, BONE) };
        v.text_cursor.stroke = Stroke::new(2.0, BONE);
        v.text_cursor.blink = true;
        v.text_cursor.on_duration = 0.6;
        v.text_cursor.off_duration = 0.45;

        let w = &mut v.widgets;
        let radius = CornerRadius::same(R_SM);
        w.noninteractive.bg_fill = INK2;
        w.noninteractive.weak_bg_fill = INK2;
        w.noninteractive.bg_stroke = Stroke::new(1.0, line());
        w.noninteractive.fg_stroke = Stroke::new(1.0, TEXT);
        w.noninteractive.corner_radius = radius;

        w.inactive.bg_fill = INK3;
        w.inactive.weak_bg_fill = INK2;
        w.inactive.bg_stroke = Stroke::new(1.0, line());
        w.inactive.fg_stroke = Stroke::new(1.0, TEXT);
        w.inactive.corner_radius = radius;
        w.inactive.expansion = 0.0;

        w.hovered.bg_fill = INK4;
        w.hovered.weak_bg_fill = INK3;
        w.hovered.bg_stroke = Stroke::new(1.0, line_strong());
        w.hovered.fg_stroke = Stroke::new(1.0, BONE);
        w.hovered.corner_radius = radius;
        w.hovered.expansion = 0.0;

        w.active.bg_fill = INK5;
        w.active.weak_bg_fill = INK4;
        w.active.bg_stroke = Stroke::new(1.0, bone_a(80));
        w.active.fg_stroke = Stroke::new(1.0, BONE);
        w.active.corner_radius = radius;
        w.active.expansion = 0.0;

        w.open = w.active;

        style.interaction.tooltip_delay = 0.35;
        style.interaction.selectable_labels = false;
        style.animation_time = 0.16;
    });
}

// ── Çizim yardımcıları ─────────────────────────────────────────────────────

/// Kenarı boyunca dolaşan yanardöner ışık: bir şey çalışırken kartın etrafında akar.
pub fn sheen_border(p: &Painter, rect: Rect, r: f32, time: f64, strength: f32) {
    if strength <= 0.01 {
        return;
    }
    let pts = rounded_rect_points(rect, r, 6);
    let n = pts.len();
    if n < 3 {
        return;
    }
    let head = (time as f32 * 0.35).rem_euclid(1.0);
    for i in 0..n {
        let a = pts[i];
        let b = pts[(i + 1) % n];
        let f = i as f32 / n as f32;
        let mut d = (f - head).rem_euclid(1.0);
        d = d.min(1.0 - d);
        let glow = (1.0 - (d / 0.22)).clamp(0.0, 1.0);
        let alpha = (0.18 + glow * 0.82) * strength;
        p.line_segment([a, b], Stroke::new(1.2, sheen_a(f + time as f32 * 0.08, alpha)));
    }
}

pub fn rounded_rect_points(rect: Rect, r: f32, seg: usize) -> Vec<Pos2> {
    let r = r.min(rect.width() / 2.0).min(rect.height() / 2.0);
    let mut out = Vec::with_capacity(seg * 4 + 4);
    let corners = [
        (pos2(rect.max.x - r, rect.min.y + r), -90.0_f32),
        (pos2(rect.max.x - r, rect.max.y - r), 0.0),
        (pos2(rect.min.x + r, rect.max.y - r), 90.0),
        (pos2(rect.min.x + r, rect.min.y + r), 180.0),
    ];
    for (c, start) in corners {
        for k in 0..=seg {
            let a = (start + 90.0 * k as f32 / seg as f32).to_radians();
            out.push(c + vec2(a.cos(), a.sin()) * r);
        }
    }
    out
}

/// Karga işareti: geometrik profil. `flap` 0..1 kanat açısı, `glint` gözdeki parıltı.
pub fn crow_mark(p: &Painter, center: Pos2, size: f32, color: Color32, flap: f32, glint: Color32) {
    let s = size / 24.0;
    let pt = |x: f32, y: f32| pos2(center.x + (x - 12.0) * s, center.y + (y - 12.0) * s);
    // Gövde ve baş (dışbükey parçalara bölünmüş)
    let head = vec![pt(14.6, 4.6), pt(18.4, 6.0), pt(22.2, 8.0), pt(18.4, 9.8), pt(16.0, 11.2), pt(12.6, 9.0), pt(12.8, 6.0)];
    let body = vec![pt(12.6, 9.0), pt(16.0, 11.2), pt(15.2, 15.8), pt(11.6, 19.2), pt(7.0, 19.6), pt(8.6, 13.2)];
    let tail = vec![pt(7.0, 19.6), pt(11.6, 19.2), pt(5.4, 23.0), pt(1.4, 23.2)];
    // İnce aynı renk kenar: parçalar arasındaki yumuşatma çizgisini kapatır
    let seam = Stroke::new((0.35 * s).clamp(0.5, 1.2), color);
    p.add(Shape::convex_polygon(head, color, seam));
    p.add(Shape::convex_polygon(body, color, seam));
    p.add(Shape::convex_polygon(tail, color, seam));
    // Kanat: omuzdan menteşeli üçgen
    let hinge = pt(12.4, 10.4);
    let lift = flap.clamp(0.0, 1.0);
    let tip = pt(3.2 + lift * 2.0, 12.6 - lift * 9.0);
    let back = pt(9.0, 16.4 - lift * 3.0);
    let wing_color = mix(color, INK0, 0.28);
    p.add(Shape::convex_polygon(vec![hinge, tip, back], wing_color, Stroke::NONE));
    // Göz
    p.circle_filled(pt(16.4, 7.2), 1.05 * s, glint);
}

// ── Elle çizilen simgeler ──────────────────────────────────────────────────

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[allow(dead_code)] // Chevron ve Image ileride kullanılmak üzere simge setinde
pub enum Icon {
    Plus,
    Close,
    Minimize,
    Maximize,
    Restore,
    Search,
    Folder,
    FolderOpen,
    File,
    Gear,
    Send,
    Stop,
    Chevron,
    Copy,
    Check,
    Undo,
    Terminal,
    Branch,
    Rail,
    Desk,
    Sparkle,
    Globe,
    Pencil,
    Eye,
    Trash,
    Pin,
    Clip,
    Image,
    Dots,
    Refresh,
    ListTodo,
    Diff,
    Plug,
    Key,
    Bolt,
    Book,
    Arrow,
}

/// Simgeyi `rect` içine 1.5 px çizgiyle çizer.
pub fn icon(p: &Painter, rect: Rect, icon: Icon, color: Color32) {
    let c = rect.center();
    let s = rect.width().min(rect.height()) / 16.0;
    let st = Stroke::new(1.5 * s.max(0.8), color);
    let q = |x: f32, y: f32| pos2(c.x + (x - 8.0) * s, c.y + (y - 8.0) * s);
    let l = |a: Pos2, b: Pos2| {
        p.line_segment([a, b], st);
    };
    match icon {
        Icon::Plus => {
            l(q(8.0, 3.0), q(8.0, 13.0));
            l(q(3.0, 8.0), q(13.0, 8.0));
        }
        Icon::Close => {
            l(q(4.0, 4.0), q(12.0, 12.0));
            l(q(12.0, 4.0), q(4.0, 12.0));
        }
        Icon::Minimize => l(q(4.0, 8.5), q(12.0, 8.5)),
        Icon::Maximize => {
            p.rect_stroke(Rect::from_min_max(q(4.0, 4.0), q(12.0, 12.0)), CornerRadius::same(1), st, StrokeKind::Middle);
        }
        Icon::Restore => {
            p.rect_stroke(Rect::from_min_max(q(4.0, 6.0), q(10.0, 12.0)), CornerRadius::same(1), st, StrokeKind::Middle);
            l(q(6.0, 4.0), q(12.0, 4.0));
            l(q(12.0, 4.0), q(12.0, 10.0));
        }
        Icon::Search => {
            p.circle_stroke(q(7.0, 7.0), 4.0 * s, st);
            l(q(10.0, 10.0), q(13.5, 13.5));
        }
        Icon::Folder | Icon::FolderOpen => {
            let pts = vec![q(2.5, 4.0), q(6.5, 4.0), q(8.0, 5.5), q(13.5, 5.5), q(13.5, 12.5), q(2.5, 12.5), q(2.5, 4.0)];
            p.add(Shape::line(pts, st));
            if icon == Icon::FolderOpen {
                l(q(2.5, 8.0), q(13.5, 8.0));
            }
        }
        Icon::File => {
            let pts = vec![q(4.0, 2.5), q(9.5, 2.5), q(12.5, 5.5), q(12.5, 13.5), q(4.0, 13.5), q(4.0, 2.5)];
            p.add(Shape::line(pts, st));
            p.add(Shape::line(vec![q(9.5, 2.5), q(9.5, 5.5), q(12.5, 5.5)], st));
        }
        Icon::Gear => {
            p.circle_stroke(c, 2.2 * s, st);
            for k in 0..6 {
                let a = (k as f32 * 60.0).to_radians();
                let d = vec2(a.cos(), a.sin());
                l(c + d * 4.2 * s, c + d * 6.0 * s);
            }
            p.circle_stroke(c, 4.2 * s, Stroke::new(st.width * 0.8, color));
        }
        Icon::Send => {
            l(q(8.0, 13.0), q(8.0, 3.5));
            l(q(4.0, 7.5), q(8.0, 3.5));
            l(q(12.0, 7.5), q(8.0, 3.5));
        }
        Icon::Stop => {
            p.rect_filled(Rect::from_min_max(q(4.5, 4.5), q(11.5, 11.5)), CornerRadius::same(2), color);
        }
        Icon::Chevron => {
            l(q(6.0, 4.0), q(10.0, 8.0));
            l(q(10.0, 8.0), q(6.0, 12.0));
        }
        Icon::Copy => {
            p.rect_stroke(Rect::from_min_max(q(5.5, 5.5), q(13.0, 13.0)), CornerRadius::same(2), st, StrokeKind::Middle);
            p.add(Shape::line(vec![q(3.0, 10.5), q(3.0, 3.0), q(10.5, 3.0)], st));
        }
        Icon::Check => {
            p.add(Shape::line(vec![q(3.5, 8.5), q(6.8, 11.5), q(12.5, 4.5)], st));
        }
        Icon::Undo => {
            p.add(Shape::line(vec![q(5.5, 3.5), q(2.5, 6.5), q(5.5, 9.5)], st));
            let mut pts = vec![q(2.5, 6.5)];
            for k in 0..=10 {
                let a = (-90.0 + 180.0 * k as f32 / 10.0).to_radians();
                pts.push(q(9.0, 9.5) + vec2(a.cos(), a.sin()) * 3.5 * s);
            }
            pts.push(q(5.0, 13.0));
            p.add(Shape::line(pts, st));
        }
        Icon::Terminal => {
            p.add(Shape::line(vec![q(3.0, 4.5), q(7.0, 8.0), q(3.0, 11.5)], st));
            l(q(8.5, 12.0), q(13.0, 12.0));
        }
        Icon::Branch => {
            p.circle_stroke(q(5.0, 3.8), 1.6 * s, st);
            p.circle_stroke(q(5.0, 12.2), 1.6 * s, st);
            p.circle_stroke(q(11.5, 6.0), 1.6 * s, st);
            l(q(5.0, 5.4), q(5.0, 10.6));
            p.add(Shape::line(vec![q(11.5, 7.6), q(11.5, 8.6), q(5.0, 10.6)], st));
        }
        Icon::Rail => {
            p.rect_stroke(Rect::from_min_max(q(2.5, 3.0), q(13.5, 13.0)), CornerRadius::same(2), st, StrokeKind::Middle);
            l(q(6.5, 3.0), q(6.5, 13.0));
        }
        Icon::Desk => {
            p.rect_stroke(Rect::from_min_max(q(2.5, 3.0), q(13.5, 13.0)), CornerRadius::same(2), st, StrokeKind::Middle);
            l(q(9.5, 3.0), q(9.5, 13.0));
        }
        Icon::Sparkle => {
            let pts = vec![q(8.0, 2.0), q(9.4, 6.6), q(14.0, 8.0), q(9.4, 9.4), q(8.0, 14.0), q(6.6, 9.4), q(2.0, 8.0), q(6.6, 6.6), q(8.0, 2.0)];
            p.add(Shape::line(pts, st));
        }
        Icon::Globe => {
            p.circle_stroke(c, 5.5 * s, st);
            l(q(2.5, 8.0), q(13.5, 8.0));
            let mut pts = Vec::new();
            for k in 0..=12 {
                let a = (-90.0 + 180.0 * k as f32 / 12.0).to_radians();
                pts.push(c + vec2(a.cos() * 2.4, a.sin() * 5.5) * s);
            }
            p.add(Shape::line(pts.clone(), st));
            p.add(Shape::line(pts.iter().map(|pt| pos2(2.0 * c.x - pt.x, pt.y)).collect(), st));
        }
        Icon::Pencil => {
            p.add(Shape::line(vec![q(3.0, 13.0), q(3.5, 10.0), q(10.5, 3.0), q(13.0, 5.5), q(6.0, 12.5), q(3.0, 13.0)], st));
            l(q(9.0, 4.5), q(11.5, 7.0));
        }
        Icon::Eye => {
            let mut top = Vec::new();
            let mut bot = Vec::new();
            for k in 0..=12 {
                let t = k as f32 / 12.0;
                let x = 2.0 + t * 12.0;
                let y = (t * std::f32::consts::PI).sin() * 4.2;
                top.push(q(x, 8.0 - y));
                bot.push(q(x, 8.0 + y));
            }
            p.add(Shape::line(top, st));
            p.add(Shape::line(bot, st));
            p.circle_filled(c, 1.8 * s, color);
        }
        Icon::Trash => {
            l(q(3.0, 4.5), q(13.0, 4.5));
            l(q(6.5, 4.5), q(6.5, 2.8));
            l(q(6.5, 2.8), q(9.5, 2.8));
            l(q(9.5, 2.8), q(9.5, 4.5));
            p.add(Shape::line(vec![q(4.5, 4.5), q(5.2, 13.2), q(10.8, 13.2), q(11.5, 4.5)], st));
        }
        Icon::Pin => {
            p.add(Shape::line(vec![q(6.0, 2.5), q(10.0, 2.5), q(9.5, 7.0), q(12.0, 9.5), q(4.0, 9.5), q(6.5, 7.0), q(6.0, 2.5)], st));
            l(q(8.0, 9.5), q(8.0, 14.0));
        }
        Icon::Clip => {
            // Klasik ataş: dikey çizilip 40° döndürülür
            let mut pts: Vec<(f32, f32)> = Vec::new();
            let mut arc = |cx: f32, cy: f32, r: f32, a0: f32, a1: f32| {
                for k in 0..=8 {
                    let a = a0 + (a1 - a0) * k as f32 / 8.0;
                    pts.push((cx + r * a.cos(), cy + r * a.sin()));
                }
            };
            use std::f32::consts::PI;
            arc(8.0, 10.5, 1.0, 0.0, PI);
            arc(8.75, 4.0, 1.75, PI, 2.0 * PI);
            arc(8.25, 11.5, 2.25, 0.0, PI);
            let mut path = vec![(9.0, 6.0)];
            path.extend(pts);
            path.push((6.0, 6.5));
            let (sa, ca) = (0.7f32).sin_cos();
            let pts: Vec<Pos2> = path.iter().map(|(x, y)| {
                let (dx, dy) = (x - 8.25, y - 7.75);
                q(8.0 + dx * ca - dy * sa, 8.0 + dx * sa + dy * ca)
            }).collect();
            p.add(Shape::line(pts, st));
        }
        Icon::Image => {
            p.rect_stroke(Rect::from_min_max(q(2.5, 3.5), q(13.5, 12.5)), CornerRadius::same(2), st, StrokeKind::Middle);
            p.add(Shape::line(vec![q(2.5, 11.0), q(6.5, 7.5), q(9.0, 10.0), q(10.5, 8.5), q(13.5, 11.0)], st));
            p.circle_filled(q(10.5, 6.0), 1.1 * s, color);
        }
        Icon::Dots => {
            for x in [4.0, 8.0, 12.0] {
                p.circle_filled(q(x, 8.0), 1.2 * s, color);
            }
        }
        Icon::Refresh => {
            let mut pts = Vec::new();
            for k in 0..=14 {
                let a = (20.0 + 290.0 * k as f32 / 14.0).to_radians();
                pts.push(c + vec2(a.cos(), a.sin()) * 5.0 * s);
            }
            let end = *pts.last().unwrap_or(&c);
            p.add(Shape::line(pts, st));
            l(end, end + vec2(2.6, 0.4) * s);
            l(end, end + vec2(0.2, 2.8) * s);
        }
        Icon::ListTodo => {
            for (i, y) in [4.0_f32, 8.0, 12.0].iter().enumerate() {
                p.rect_stroke(Rect::from_center_size(q(4.0, *y), vec2(2.6, 2.6) * s), CornerRadius::same(1), st, StrokeKind::Middle);
                l(q(7.0, *y), q(13.5 - i as f32 * 1.5, *y));
            }
        }
        Icon::Diff => {
            l(q(5.0, 2.5), q(5.0, 8.5));
            l(q(2.0, 5.5), q(8.0, 5.5));
            l(q(8.0, 12.5), q(14.0, 12.5));
        }
        Icon::Plug => {
            l(q(6.0, 2.5), q(6.0, 5.5));
            l(q(10.0, 2.5), q(10.0, 5.5));
            p.add(Shape::line(vec![q(4.0, 5.5), q(12.0, 5.5), q(12.0, 8.0), q(10.0, 10.5), q(6.0, 10.5), q(4.0, 8.0), q(4.0, 5.5)], st));
            l(q(8.0, 10.5), q(8.0, 13.5));
        }
        Icon::Key => {
            p.circle_stroke(q(5.0, 8.0), 2.6 * s, st);
            l(q(7.6, 8.0), q(14.0, 8.0));
            l(q(11.5, 8.0), q(11.5, 10.5));
            l(q(13.5, 8.0), q(13.5, 10.0));
        }
        Icon::Bolt => {
            p.add(Shape::line(vec![q(9.0, 2.0), q(4.5, 9.0), q(8.0, 9.0), q(7.0, 14.0), q(11.5, 7.0), q(8.0, 7.0), q(9.0, 2.0)], st));
        }
        Icon::Book => {
            p.add(Shape::line(vec![q(8.0, 4.0), q(5.0, 3.0), q(2.5, 3.5), q(2.5, 12.5), q(5.0, 12.0), q(8.0, 13.0)], st));
            p.add(Shape::line(vec![q(8.0, 4.0), q(11.0, 3.0), q(13.5, 3.5), q(13.5, 12.5), q(11.0, 12.0), q(8.0, 13.0)], st));
            l(q(8.0, 4.0), q(8.0, 13.0));
        }
        Icon::Arrow => {
            l(q(3.0, 8.0), q(13.0, 8.0));
            l(q(9.0, 4.0), q(13.0, 8.0));
            l(q(9.0, 12.0), q(13.0, 8.0));
        }
    }
}

/// Dönen bir yay: yükleniyor göstergesi.
pub fn spinner(p: &Painter, center: Pos2, radius: f32, time: f64, color_phase: f32) {
    let start = time as f32 * 4.2;
    let sweep = 1.6 + (time as f32 * 2.1).sin() * 0.9;
    let mut pts = Vec::new();
    for k in 0..=16 {
        let a = start + sweep * k as f32 / 16.0;
        pts.push(center + vec2(a.cos(), a.sin()) * radius);
    }
    p.add(Shape::line(pts, Stroke::new(1.8, sheen(color_phase + time as f32 * 0.1))));
}

pub fn text_width(ctx: &egui::Context, text: &str, font: FontId) -> f32 {
    ctx.fonts_mut(|f| f.layout_no_wrap(text.to_owned(), font, Color32::WHITE).size().x)
}

/// Uzun metni genişliğe sığdırır, sona "…" koyar.
pub fn elide(ctx: &egui::Context, text: &str, font: &FontId, max_w: f32) -> String {
    if text_width(ctx, text, font.clone()) <= max_w {
        return text.to_owned();
    }
    let chars: Vec<char> = text.chars().collect();
    let (mut lo, mut hi) = (0usize, chars.len());
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        let candidate: String = chars[..mid].iter().collect::<String>() + "…";
        if text_width(ctx, &candidate, font.clone()) <= max_w {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    chars[..lo].iter().collect::<String>() + "…"
}

/// Yolu baştan kısaltır: "…/src/ui/app.rs".
pub fn elide_path(ctx: &egui::Context, path: &str, font: &FontId, max_w: f32) -> String {
    if text_width(ctx, path, font.clone()) <= max_w {
        return path.to_owned();
    }
    let chars: Vec<char> = path.chars().collect();
    let (mut lo, mut hi) = (0usize, chars.len());
    while lo < hi {
        let mid = (lo + hi) / 2;
        let candidate: String = "…".to_owned() + &chars[mid..].iter().collect::<String>();
        if text_width(ctx, &candidate, font.clone()) <= max_w {
            hi = mid;
        } else {
            lo = mid + 1;
        }
    }
    "…".to_owned() + &chars[lo.min(chars.len())..].iter().collect::<String>()
}
