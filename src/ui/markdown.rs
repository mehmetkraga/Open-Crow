//! Markdown: pulldown-cmark ile ayrıştırılır, bloklar kendi çizimimizle gösterilir.

use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use egui::text::{LayoutJob, TextFormat};
use egui::{Color32, CornerRadius, Label, Margin, Sense, Stroke, Ui, pos2, vec2};
use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag, TagEnd};

use super::highlight;
use crate::theme;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Span {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub code: bool,
    pub strike: bool,
    pub link: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Block {
    Para(Vec<Span>),
    Heading(u8, Vec<Span>),
    Code { lang: String, code: String },
    List { start: Option<u64>, items: Vec<Item> },
    Quote(Vec<Block>),
    Rule,
    Table { head: Vec<Vec<Span>>, rows: Vec<Vec<Vec<Span>>> },
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Item {
    pub task: Option<bool>,
    pub blocks: Vec<Block>,
}

enum Frame {
    Root(Vec<Block>),
    Quote(Vec<Block>),
    List { start: Option<u64>, items: Vec<Item> },
    Item(Item),
}

impl Frame {
    fn blocks(&mut self) -> Option<&mut Vec<Block>> {
        match self {
            Frame::Root(b) | Frame::Quote(b) => Some(b),
            Frame::Item(i) => Some(&mut i.blocks),
            Frame::List { .. } => None,
        }
    }
}

struct TableState {
    head: Vec<Vec<Span>>,
    rows: Vec<Vec<Vec<Span>>>,
    in_head: bool,
}

pub fn parse(src: &str) -> Vec<Block> {
    let mut opts = Options::empty();
    opts.insert(Options::ENABLE_TABLES);
    opts.insert(Options::ENABLE_STRIKETHROUGH);
    opts.insert(Options::ENABLE_TASKLISTS);
    let mut stack: Vec<Frame> = vec![Frame::Root(Vec::new())];
    let mut inline: Vec<Span> = Vec::new();
    let (mut bold, mut italic, mut strike) = (0i32, 0i32, 0i32);
    let mut link: Option<String> = None;
    let mut code: Option<(String, String)> = None;
    let mut heading: Option<u8> = None;
    let mut table: Option<TableState> = None;
    let mut cell: Vec<Span> = Vec::new();
    let mut row: Vec<Vec<Span>> = Vec::new();

    fn push_block(stack: &mut [Frame], b: Block) {
        for f in stack.iter_mut().rev() {
            if let Some(v) = f.blocks() {
                v.push(b);
                return;
            }
        }
    }
    fn flush(stack: &mut [Frame], inline: &mut Vec<Span>) {
        if inline.iter().any(|s| !s.text.trim().is_empty()) {
            push_block(stack, Block::Para(std::mem::take(inline)));
        } else {
            inline.clear();
        }
    }

    fn add_text(t: &str, is_code: bool, st: (i32, i32, i32, &Option<String>), inline: &mut Vec<Span>, cell: &mut Vec<Span>, table_active: bool) {
        let s = Span { text: t.to_string(), bold: st.0 > 0, italic: st.1 > 0, code: is_code, strike: st.2 > 0, link: st.3.clone() };
        let target = if table_active { cell } else { inline };
        if let Some(last) = target.last_mut()
            && last.bold == s.bold
            && last.italic == s.italic
            && last.code == s.code
            && last.strike == s.strike
            && last.link == s.link
        {
            last.text.push_str(&s.text);
            return;
        }
        target.push(s);
    }

    for ev in Parser::new_ext(src, opts) {
        let link_now = link.clone();
        let st = (bold, italic, strike, &link_now);
        match ev {
            Event::Start(tag) => match tag {
                Tag::Paragraph => {}
                Tag::Heading { level, .. } => {
                    flush(&mut stack, &mut inline);
                    heading = Some(level as u8);
                }
                Tag::BlockQuote(_) => {
                    flush(&mut stack, &mut inline);
                    stack.push(Frame::Quote(Vec::new()));
                }
                Tag::CodeBlock(kind) => {
                    flush(&mut stack, &mut inline);
                    let lang = match kind {
                        CodeBlockKind::Fenced(l) => l.split([' ', ',', '{']).next().unwrap_or("").to_string(),
                        CodeBlockKind::Indented => String::new(),
                    };
                    code = Some((lang, String::new()));
                }
                Tag::List(start) => {
                    flush(&mut stack, &mut inline);
                    stack.push(Frame::List { start, items: Vec::new() });
                }
                Tag::Item => stack.push(Frame::Item(Item::default())),
                Tag::Table(_) => {
                    flush(&mut stack, &mut inline);
                    table = Some(TableState { head: Vec::new(), rows: Vec::new(), in_head: false });
                }
                Tag::TableHead => {
                    if let Some(t) = table.as_mut() {
                        t.in_head = true;
                    }
                    row.clear();
                }
                Tag::TableRow => row.clear(),
                Tag::TableCell => cell.clear(),
                Tag::Emphasis => italic += 1,
                Tag::Strong => bold += 1,
                Tag::Strikethrough => strike += 1,
                Tag::Link { dest_url, .. } => link = Some(dest_url.to_string()),
                Tag::Image { dest_url, .. } => {
                    let t = format!("[görsel: {dest_url}]");
                    add_text(&t, false, st, &mut inline, &mut cell, table.is_some());
                }
                _ => {}
            },
            Event::End(tag) => match tag {
                TagEnd::Paragraph => flush(&mut stack, &mut inline),
                TagEnd::Heading(_) => {
                    let lvl = heading.take().unwrap_or(2);
                    push_block(&mut stack, Block::Heading(lvl, std::mem::take(&mut inline)));
                }
                TagEnd::BlockQuote(_) => {
                    flush(&mut stack, &mut inline);
                    if let Some(Frame::Quote(b)) = stack.pop() {
                        push_block(&mut stack, Block::Quote(b));
                    }
                }
                TagEnd::CodeBlock => {
                    if let Some((lang, mut c)) = code.take() {
                        if c.ends_with('\n') {
                            c.pop();
                        }
                        push_block(&mut stack, Block::Code { lang, code: c });
                    }
                }
                TagEnd::List(_) => {
                    flush(&mut stack, &mut inline);
                    if let Some(Frame::List { start, items }) = stack.pop() {
                        push_block(&mut stack, Block::List { start, items });
                    }
                }
                TagEnd::Item => {
                    flush(&mut stack, &mut inline);
                    if let Some(Frame::Item(it)) = stack.pop()
                        && let Some(Frame::List { items, .. }) = stack.last_mut()
                    {
                        items.push(it);
                    }
                }
                TagEnd::TableCell => row.push(std::mem::take(&mut cell)),
                TagEnd::TableHead => {
                    if let Some(t) = table.as_mut() {
                        t.head = std::mem::take(&mut row);
                        t.in_head = false;
                    }
                }
                TagEnd::TableRow => {
                    if let Some(t) = table.as_mut() {
                        if t.in_head {
                            t.head = std::mem::take(&mut row);
                        } else {
                            t.rows.push(std::mem::take(&mut row));
                        }
                    }
                }
                TagEnd::Table => {
                    if let Some(t) = table.take() {
                        push_block(&mut stack, Block::Table { head: t.head, rows: t.rows });
                    }
                }
                TagEnd::Emphasis => italic -= 1,
                TagEnd::Strong => bold -= 1,
                TagEnd::Strikethrough => strike -= 1,
                TagEnd::Link => link = None,
                _ => {}
            },
            Event::Text(t) => {
                if let Some((_, c)) = code.as_mut() {
                    c.push_str(&t);
                } else {
                    add_text(&t, false, st, &mut inline, &mut cell, table.is_some());
                }
            }
            Event::Code(t) => add_text(&t, true, st, &mut inline, &mut cell, table.is_some()),
            Event::SoftBreak => add_text(" ", false, st, &mut inline, &mut cell, table.is_some()),
            Event::HardBreak => add_text("\n", false, st, &mut inline, &mut cell, table.is_some()),
            Event::Rule => {
                flush(&mut stack, &mut inline);
                push_block(&mut stack, Block::Rule);
            }
            Event::TaskListMarker(done) => {
                if let Some(Frame::Item(it)) = stack.last_mut() {
                    it.task = Some(done);
                }
            }
            Event::Html(h) | Event::InlineHtml(h) => {
                if code.is_none() {
                    add_text(&h, false, st, &mut inline, &mut cell, table.is_some());
                }
            }
            _ => {}
        }
    }
    // Akış yarıda kesildiyse açık kalan kod bloğu da gösterilsin
    if let Some((lang, c)) = code.take() {
        push_block(&mut stack, Block::Code { lang, code: c });
    }
    flush(&mut stack, &mut inline);
    while stack.len() > 1 {
        match stack.pop() {
            Some(Frame::Quote(b)) => push_block(&mut stack, Block::Quote(b)),
            Some(Frame::List { start, items }) => push_block(&mut stack, Block::List { start, items }),
            Some(Frame::Item(it)) => {
                if let Some(Frame::List { items, .. }) = stack.last_mut() {
                    items.push(it);
                }
            }
            _ => {}
        }
    }
    match stack.pop() {
        Some(Frame::Root(b)) => b,
        _ => Vec::new(),
    }
}

/// Ayrıştırılmış blok önbelleği.
#[derive(Default)]
pub struct MdCache {
    map: HashMap<u64, (Arc<Vec<Block>>, f64)>,
}

impl MdCache {
    pub fn get(&mut self, src: &str, now: f64) -> Arc<Vec<Block>> {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        src.hash(&mut h);
        let k = h.finish();
        if let Some((b, t)) = self.map.get_mut(&k) {
            *t = now;
            return b.clone();
        }
        let b = Arc::new(parse(src));
        if self.map.len() > 600 {
            let cutoff = now - 20.0;
            self.map.retain(|_, (_, t)| *t > cutoff);
        }
        self.map.insert(k, (b.clone(), now));
        b
    }
}

pub struct Ctx<'a> {
    pub hl: &'a mut highlight::Cache,
    pub now: f64,
    pub size: f32,
    pub code_size: f32,
    pub color: Color32,
    /// Kopyalanan kod bloğu kimliği ve zamanı (onay işareti için)
    pub copied: &'a mut HashMap<egui::Id, f64>,
}

fn span_format(s: &Span, size: f32, color: Color32) -> TextFormat {
    let font = if s.code {
        theme::mono(size * 0.9)
    } else if s.bold {
        theme::strong(size)
    } else {
        theme::body(size)
    };
    let mut f = TextFormat { font_id: font, color, line_height: Some(size * 1.5), ..Default::default() };
    if s.bold {
        f.color = theme::BONE;
    }
    if s.italic {
        f.italics = true;
    }
    if s.code {
        f.color = Color32::from_rgb(0xE8, 0xD6, 0xB4);
        f.background = theme::INK3;
        f.background_corner_radius = CornerRadius::same(4);
        f.background_margin = Margin::symmetric(3, 1);
        f.expand_bg = 0.0;
    }
    if s.strike {
        f.strikethrough = Stroke::new(1.0, theme::MUTED);
    }
    if s.link.is_some() {
        f.color = theme::BONE;
        f.underline = Stroke::new(1.0, theme::bone_a(90));
    }
    f
}

pub fn spans_job(spans: &[Span], size: f32, color: Color32, wrap: f32) -> LayoutJob {
    let mut job = LayoutJob::default();
    for s in spans {
        job.append(&s.text, 0.0, span_format(s, size, color));
    }
    job.wrap.max_width = wrap;
    job
}

fn paragraph(ui: &mut Ui, spans: &[Span], size: f32, color: Color32) {
    let width = ui.available_width();
    if spans.iter().any(|s| s.link.is_some()) {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            for s in spans {
                let mut job = LayoutJob::default();
                job.append(&s.text, 0.0, span_format(s, size, color));
                if let Some(url) = &s.link {
                    let r = ui.add(Label::new(job).sense(Sense::click()));
                    let r = r.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(url);
                    if r.clicked() {
                        let _ = open::that_detached(url);
                    }
                } else {
                    ui.add(Label::new(job).selectable(true));
                }
            }
        });
    } else {
        let job = spans_job(spans, size, color, width);
        ui.add(Label::new(job).selectable(true));
    }
}

pub fn render(ui: &mut Ui, blocks: &[Block], cx: &mut Ctx) {
    let n = blocks.len();
    for (i, b) in blocks.iter().enumerate() {
        block(ui, b, cx, i);
        if i + 1 < n {
            ui.add_space(match b {
                Block::Heading(..) => 4.0,
                _ => 9.0,
            });
        }
    }
}

fn block(ui: &mut Ui, b: &Block, cx: &mut Ctx, idx: usize) {
    match b {
        Block::Para(spans) => paragraph(ui, spans, cx.size, cx.color),
        Block::Heading(level, spans) => {
            if idx > 0 {
                ui.add_space(6.0);
            }
            let (font, color) = match level {
                1 => (theme::display(cx.size + 8.0), theme::BONE),
                2 => (theme::display(cx.size + 4.5), theme::BONE),
                3 => (theme::strong(cx.size + 1.5), theme::BONE),
                _ => (theme::strong(cx.size), theme::BONE),
            };
            let mut job = LayoutJob::default();
            for s in spans {
                let mut f = span_format(s, font.size, color);
                if !s.code {
                    f.font_id = font.clone();
                }
                f.color = if s.code { f.color } else { color };
                job.append(&s.text, 0.0, f);
            }
            job.wrap.max_width = ui.available_width();
            ui.add(Label::new(job).selectable(true));
            if *level <= 2 {
                let r = ui.min_rect();
                let y = ui.cursor().min.y + 1.0;
                ui.painter().hline(r.min.x..=r.min.x + 28.0, y, Stroke::new(1.5, theme::bone_a(60)));
                ui.add_space(4.0);
            }
        }
        Block::Code { lang, code } => code_block(ui, lang, code, cx),
        Block::List { start, items } => {
            for (k, it) in items.iter().enumerate() {
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    let gutter = if start.is_some() { 24.0 } else { 18.0 };
                    let (r, _) = ui.allocate_exact_size(vec2(gutter, cx.size * 1.5), Sense::hover());
                    let p = ui.painter();
                    match (it.task, start) {
                        (Some(done), _) => {
                            let bx = egui::Rect::from_center_size(pos2(r.min.x + 7.0, r.center().y), vec2(11.0, 11.0));
                            p.rect_stroke(bx, CornerRadius::same(3), Stroke::new(1.2, if done { theme::OK } else { theme::MUTED }), egui::StrokeKind::Inside);
                            if done {
                                theme::icon(p, bx.shrink(1.0), theme::Icon::Check, theme::OK);
                            }
                        }
                        (None, Some(s)) => {
                            p.text(
                                pos2(r.max.x - 7.0, r.center().y),
                                egui::Align2::RIGHT_CENTER,
                                format!("{}.", s + k as u64),
                                theme::mono(cx.size * 0.86),
                                theme::MUTED,
                            );
                        }
                        (None, None) => {
                            let c = pos2(r.min.x + 6.0, r.center().y);
                            let d = 2.6;
                            p.add(egui::Shape::convex_polygon(
                                vec![c + vec2(0.0, -d), c + vec2(d, 0.0), c + vec2(0.0, d), c + vec2(-d, 0.0)],
                                theme::MUTED,
                                Stroke::NONE,
                            ));
                        }
                    }
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 4.0;
                        let dim = it.task == Some(true);
                        let saved = cx.color;
                        if dim {
                            cx.color = theme::MUTED;
                        }
                        render(ui, &it.blocks, cx);
                        cx.color = saved;
                    });
                });
                if k + 1 < items.len() {
                    ui.add_space(3.0);
                }
            }
        }
        Block::Quote(inner) => {
            let top = ui.cursor().min;
            let resp = ui
                .scope(|ui| {
                    egui::Frame::new().inner_margin(Margin { left: 14, right: 0, top: 2, bottom: 2 }).show(ui, |ui| {
                        let saved = cx.color;
                        cx.color = theme::MUTED;
                        render(ui, inner, cx);
                        cx.color = saved;
                    })
                })
                .response;
            let r = resp.rect;
            ui.painter().vline(top.x + 2.0, r.min.y..=r.max.y, Stroke::new(2.0, theme::line_strong()));
        }
        Block::Rule => {
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 12.0), Sense::hover());
            let y = r.center().y;
            let x0 = r.min.x;
            let x1 = r.max.x;
            ui.painter().hline(x0..=x1, y, Stroke::new(1.0, theme::line()));
            let mid = (x0 + x1) / 2.0;
            for dx in [-10.0, 0.0, 10.0] {
                ui.painter().circle_filled(pos2(mid + dx, y), 1.4, theme::FAINT);
            }
        }
        Block::Table { head, rows } => table(ui, head, rows, cx),
    }
}

fn table(ui: &mut Ui, head: &[Vec<Span>], rows: &[Vec<Vec<Span>>], cx: &mut Ctx) {
    let cols = head.len().max(rows.iter().map(|r| r.len()).max().unwrap_or(0)).max(1);
    let id = ui.next_auto_id();
    egui::Frame::new().fill(theme::INK1).stroke(Stroke::new(1.0, theme::line())).corner_radius(CornerRadius::same(theme::R_MD)).inner_margin(Margin::same(0)).show(ui, |ui| {
        egui::ScrollArea::horizontal().id_salt(id).auto_shrink([false, true]).show(ui, |ui| {
            egui::Frame::new().inner_margin(Margin::symmetric(12, 8)).show(ui, |ui| {
                egui::Grid::new(id.with("g")).num_columns(cols).spacing(vec2(22.0, 7.0)).min_col_width(40.0).show(ui, |ui| {
                    for c in 0..cols {
                        let spans = head.get(c).cloned().unwrap_or_default();
                        let mut job = LayoutJob::default();
                        for s in &spans {
                            let mut f = span_format(s, cx.size * 0.92, theme::BONE);
                            if !s.code {
                                f.font_id = theme::strong(cx.size * 0.92);
                            }
                            job.append(&s.text, 0.0, f);
                        }
                        ui.add(Label::new(job));
                    }
                    ui.end_row();
                    for row in rows {
                        for c in 0..cols {
                            let spans = row.get(c).cloned().unwrap_or_default();
                            let mut job = spans_job(&spans, cx.size * 0.92, cx.color, 360.0);
                            job.wrap.max_width = 360.0;
                            ui.add(Label::new(job).selectable(true));
                        }
                        ui.end_row();
                    }
                });
            });
        });
    });
}

fn code_block(ui: &mut Ui, lang: &str, code: &str, cx: &mut Ctx) {
    let id = ui.next_auto_id();
    let width = ui.available_width();
    egui::Frame::new()
        .fill(theme::INK1)
        .stroke(Stroke::new(1.0, theme::line()))
        .corner_radius(CornerRadius::same(theme::R_MD))
        .show(ui, |ui| {
            ui.set_width(width);
            // Başlık şeridi
            let (head, _) = ui.allocate_exact_size(vec2(width, 28.0), Sense::hover());
            let p = ui.painter();
            p.rect_filled(
                head,
                CornerRadius { nw: theme::R_MD, ne: theme::R_MD, sw: 0, se: 0 },
                theme::with_alpha(theme::INK2, 0.9),
            );
            p.hline(head.x_range(), head.max.y, Stroke::new(1.0, theme::line()));
            let label = if lang.is_empty() { "metin".to_string() } else { lang.to_lowercase() };
            p.text(pos2(head.min.x + 12.0, head.center().y), egui::Align2::LEFT_CENTER, label, theme::mono(11.0), theme::FAINT);
            let lines = code.lines().count();
            if lines > 1 {
                p.text(
                    pos2(head.max.x - 40.0, head.center().y),
                    egui::Align2::RIGHT_CENTER,
                    format!("{lines} satır"),
                    theme::body(11.0),
                    theme::FAINT,
                );
            }
            let btn = egui::Rect::from_center_size(pos2(head.max.x - 17.0, head.center().y), vec2(22.0, 22.0));
            let r = ui.interact(btn, id.with("copy"), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text("Kopyala");
            let copied = cx.copied.get(&id).map(|t| cx.now - t < 1.6).unwrap_or(false);
            if r.hovered() {
                ui.painter().rect_filled(btn, CornerRadius::same(6), theme::INK3);
            }
            theme::icon(
                ui.painter(),
                btn.shrink(4.0),
                if copied { theme::Icon::Check } else { theme::Icon::Copy },
                if copied { theme::OK } else if r.hovered() { theme::BONE } else { theme::MUTED },
            );
            if r.clicked() {
                ui.ctx().copy_text(code.to_string());
                cx.copied.insert(id, cx.now);
            }
            if copied {
                ui.ctx().request_repaint_after_secs(0.3);
            }
            // Gövde
            let job = cx.hl.get(code, lang, &theme::mono(cx.code_size), cx.now);
            egui::ScrollArea::horizontal().id_salt(id.with("h")).auto_shrink([false, true]).show(ui, |ui| {
                egui::Frame::new().inner_margin(Margin { left: 12, right: 12, top: 9, bottom: 10 }).show(ui, |ui| {
                    ui.add(Label::new(job).extend().selectable(true));
                });
            });
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_structure() {
        let md = "# Başlık\n\nMetin **kalın** ve `kod`.\n\n- [x] bitti\n- [ ] kaldı\n\n```rust\nfn a() {}\n```\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\n> alıntı\n";
        let b = parse(md);
        assert!(matches!(b[0], Block::Heading(1, _)));
        assert!(matches!(b[1], Block::Para(_)));
        match &b[2] {
            Block::List { items, .. } => {
                assert_eq!(items.len(), 2);
                assert_eq!(items[0].task, Some(true));
            }
            other => panic!("liste bekleniyordu: {other:?}"),
        }
        assert!(matches!(&b[3], Block::Code { lang, .. } if lang == "rust"));
        assert!(matches!(&b[4], Block::Table { rows, .. } if rows.len() == 1));
        assert!(matches!(b[5], Block::Quote(_)));
    }

    #[test]
    fn unfinished_code_fence_shows() {
        let b = parse("Bak:\n\n```py\nprint(1)");
        assert!(matches!(&b[1], Block::Code { code, .. } if code.contains("print")));
    }

    #[test]
    fn nested_list() {
        let b = parse("1. bir\n   - iç\n2. iki\n");
        match &b[0] {
            Block::List { start: Some(1), items } => {
                assert_eq!(items.len(), 2);
                assert!(items[0].blocks.iter().any(|x| matches!(x, Block::List { .. })));
            }
            other => panic!("{other:?}"),
        }
    }
}
