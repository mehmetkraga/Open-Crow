//! Dosya türleri: kategori, kısa etiket ve rozet çizimi. Renk yerine biçim ayırır:
//! kod köşeli, belge kıvrık köşeli, görsel çerçeveli, veri süslü parantezli.

use egui::{CornerRadius, Painter, Rect, Shape, Stroke, StrokeKind, pos2, vec2};

use crate::theme;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Cat {
    Code,
    Markup,
    Style,
    Data,
    Config,
    Doc,
    Image,
    Media,
    Archive,
    Binary,
    Lock,
    Folder,
    Other,
}

pub fn ext_of(name: &str) -> String {
    let lower = name.to_lowercase();
    match lower.as_str() {
        "dockerfile" => return "docker".into(),
        "makefile" => return "make".into(),
        "license" | "licence" => return "lic".into(),
        ".gitignore" | ".gitattributes" => return "git".into(),
        ".env" | ".env.local" => return "env".into(),
        _ => {}
    }
    lower.rsplit_once('.').map(|(_, e)| e.to_string()).unwrap_or_default()
}

pub fn category(name: &str) -> Cat {
    let e = ext_of(name);
    match e.as_str() {
        "rs" | "ts" | "tsx" | "js" | "jsx" | "mjs" | "cjs" | "py" | "go" | "java" | "kt" | "kts" | "c" | "h" | "cpp" | "hpp" | "cc" | "cs" | "swift" | "rb" | "php"
        | "lua" | "dart" | "scala" | "zig" | "sh" | "ps1" | "bat" | "cmd" | "sql" | "r" | "ex" | "exs" | "erl" | "hs" | "ml" | "clj" | "vue" | "svelte" | "gd" | "glsl"
        | "wgsl" | "hlsl" | "make" | "docker" => Cat::Code,
        "html" | "htm" | "xml" | "xaml" | "svg" => Cat::Markup,
        "css" | "scss" | "sass" | "less" | "styl" => Cat::Style,
        "json" | "jsonc" | "json5" | "csv" | "tsv" | "yaml" | "yml" | "ndjson" | "jsonl" | "parquet" | "db" | "sqlite" => Cat::Data,
        "toml" | "ini" | "cfg" | "conf" | "env" | "git" | "editorconfig" | "properties" | "gradle" => Cat::Config,
        "md" | "mdx" | "txt" | "rst" | "pdf" | "doc" | "docx" | "odt" | "rtf" | "lic" | "tex" | "xls" | "xlsx" | "ppt" | "pptx" => Cat::Doc,
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "ico" | "tiff" | "avif" | "heic" => Cat::Image,
        "mp3" | "wav" | "ogg" | "flac" | "mp4" | "mov" | "mkv" | "webm" | "avi" | "m4a" => Cat::Media,
        "zip" | "7z" | "rar" | "tar" | "gz" | "xz" | "bz2" | "tgz" => Cat::Archive,
        "exe" | "dll" | "so" | "dylib" | "bin" | "o" | "obj" | "wasm" | "class" | "jar" | "pdb" | "apk" | "aab" | "msi" => Cat::Binary,
        "lock" => Cat::Lock,
        _ => Cat::Other,
    }
}

/// Rozette görünen 1-4 harflik etiket.
pub fn short(name: &str) -> String {
    let e = ext_of(name);
    let s = match e.as_str() {
        "" => "·",
        "javascript" => "js",
        "typescript" => "ts",
        "markdown" => "md",
        "jpeg" => "jpg",
        "yaml" => "yml",
        "docker" => "dkr",
        "make" => "mk",
        other => other,
    };
    s.chars().take(4).collect()
}

pub fn is_image(name: &str) -> bool {
    matches!(ext_of(name).as_str(), "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "ico" | "svg")
}

/// Rozet: biçim kategoriyi, etiket uzantıyı söyler. Tek ton, `strength` vurgu.
pub fn badge(p: &Painter, rect: Rect, name: &str, cat: Cat, strength: f32) {
    let ink = theme::mix(theme::FAINT, theme::BONE, strength);
    let line = Stroke::new(1.1, theme::with_alpha(ink, 0.9));
    let r = rect.shrink(1.0);
    match cat {
        Cat::Folder => {
            let pts = vec![
                pos2(r.min.x, r.min.y + 2.0),
                pos2(r.min.x + r.width() * 0.42, r.min.y + 2.0),
                pos2(r.min.x + r.width() * 0.55, r.min.y + 4.0),
                pos2(r.max.x, r.min.y + 4.0),
                pos2(r.max.x, r.max.y - 1.0),
                pos2(r.min.x, r.max.y - 1.0),
            ];
            p.add(Shape::convex_polygon(pts.clone(), theme::with_alpha(ink, 0.16), Stroke::NONE));
            let mut closed = pts;
            closed.push(closed[0]);
            p.add(Shape::line(closed, line));
            return;
        }
        Cat::Doc | Cat::Lock => {
            let fold = 4.0;
            let pts = vec![
                pos2(r.min.x + 1.0, r.min.y),
                pos2(r.max.x - fold, r.min.y),
                pos2(r.max.x, r.min.y + fold),
                pos2(r.max.x, r.max.y),
                pos2(r.min.x + 1.0, r.max.y),
                pos2(r.min.x + 1.0, r.min.y),
            ];
            p.add(Shape::line(pts, line));
            p.add(Shape::line(vec![pos2(r.max.x - fold, r.min.y), pos2(r.max.x - fold, r.min.y + fold), pos2(r.max.x, r.min.y + fold)], line));
        }
        Cat::Image | Cat::Media => {
            p.rect_stroke(r, CornerRadius::same(3), line, StrokeKind::Inside);
            p.add(Shape::line(vec![pos2(r.min.x + 2.0, r.max.y - 3.0), pos2(r.center().x - 1.0, r.center().y + 1.0), pos2(r.max.x - 2.0, r.max.y - 4.0)], line));
            return;
        }
        Cat::Data => {
            p.rect_filled(r, CornerRadius::same(4), theme::with_alpha(ink, 0.10));
        }
        Cat::Archive | Cat::Binary => {
            p.rect_stroke(r, CornerRadius::same(2), Stroke::new(1.0, theme::with_alpha(ink, 0.6)), StrokeKind::Inside);
            for k in 0..3 {
                let y = r.min.y + 3.0 + k as f32 * 3.0;
                p.hline(r.center().x - 1.5..=r.center().x + 1.5, y, Stroke::new(1.0, theme::with_alpha(ink, 0.7)));
            }
            return;
        }
        Cat::Code | Cat::Markup | Cat::Style | Cat::Config | Cat::Other => {
            p.rect_filled(r, CornerRadius::same(3), theme::with_alpha(ink, if cat == Cat::Code { 0.16 } else { 0.09 }));
            if cat == Cat::Markup {
                p.rect_stroke(r, CornerRadius::same(3), Stroke::new(1.0, theme::with_alpha(ink, 0.35)), StrokeKind::Inside);
            }
        }
    }
    let label = short(name);
    let size = if label.chars().count() >= 4 { 6.2 } else if label.chars().count() == 3 { 7.0 } else { 7.8 };
    p.text(r.center() + vec2(0.0, 0.5), egui::Align2::CENTER_CENTER, label, theme::mono(size), theme::with_alpha(ink, 1.0));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn categories() {
        assert_eq!(category("main.rs"), Cat::Code);
        assert_eq!(category("README.md"), Cat::Doc);
        assert_eq!(category("logo.PNG"), Cat::Image);
        assert_eq!(category("Cargo.lock"), Cat::Lock);
        assert_eq!(category("Dockerfile"), Cat::Code);
        assert_eq!(short("package.json"), "json");
    }
}
