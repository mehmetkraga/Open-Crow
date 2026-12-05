//! Sözdizimi renklendirme: syntect ayrıştırır, renkleri kendi paletimizden kapsam sınıfına göre veririz.
//! Böylece her dil aynı sakin, sıcak paleti kullanır.

use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::sync::OnceLock;

use egui::text::{LayoutJob, TextFormat};
use egui::{Color32, FontId};
use syntect::parsing::{ParseState, ScopeStack, ScopeStackOp, SyntaxReference, SyntaxSet};

use crate::theme;

fn syntaxes() -> &'static SyntaxSet {
    static SET: OnceLock<SyntaxSet> = OnceLock::new();
    SET.get_or_init(SyntaxSet::load_defaults_newlines)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tok {
    Plain,
    Comment,
    String,
    Number,
    Keyword,
    Function,
    Type,
    Tag,
    Attr,
    Punct,
    Variable,
    Invalid,
}

pub fn color(t: Tok) -> Color32 {
    match t {
        Tok::Plain => theme::TEXT,
        Tok::Comment => Color32::from_rgb(0x70, 0x69, 0x5E),
        Tok::String => Color32::from_rgb(0xAE, 0xC6, 0x9B),
        Tok::Number => Color32::from_rgb(0xE2, 0xA4, 0x7E),
        Tok::Keyword => Color32::from_rgb(0xE9, 0xD9, 0xB8),
        Tok::Function => Color32::from_rgb(0xA9, 0xC6, 0xE4),
        Tok::Type => Color32::from_rgb(0xD8, 0xC0, 0x8C),
        Tok::Tag => Color32::from_rgb(0xD9, 0x9E, 0x8C),
        Tok::Attr => Color32::from_rgb(0xC2, 0xB4, 0xE2),
        Tok::Punct => Color32::from_rgb(0x8F, 0x88, 0x7B),
        Tok::Variable => Color32::from_rgb(0xD6, 0xCE, 0xBF),
        Tok::Invalid => theme::ERR,
    }
}

fn classify(stack: &ScopeStack) -> Tok {
    for scope in stack.as_slice().iter().rev() {
        let s = scope.build_string();
        let t = if s.starts_with("comment") {
            Tok::Comment
        } else if s.starts_with("string") || s.starts_with("constant.character.escape") {
            Tok::String
        } else if s.starts_with("constant.numeric") || s.starts_with("constant.language") || s.starts_with("constant.other") {
            Tok::Number
        } else if s.starts_with("keyword.operator") || s.starts_with("punctuation") {
            Tok::Punct
        } else if s.starts_with("keyword") || s.starts_with("storage") {
            Tok::Keyword
        } else if s.starts_with("entity.name.function") || s.starts_with("support.function") || s.starts_with("meta.function-call") || s.starts_with("variable.function") {
            Tok::Function
        } else if s.starts_with("entity.name.type")
            || s.starts_with("entity.name.class")
            || s.starts_with("entity.name.struct")
            || s.starts_with("entity.name.enum")
            || s.starts_with("support.type")
            || s.starts_with("support.class")
            || s.starts_with("entity.other.inherited-class")
        {
            Tok::Type
        } else if s.starts_with("entity.name.tag") || s.starts_with("markup.heading") {
            Tok::Tag
        } else if s.starts_with("entity.other.attribute-name") || s.starts_with("support.type.property-name") || s.starts_with("meta.attribute") {
            Tok::Attr
        } else if s.starts_with("variable.parameter") || s.starts_with("variable.other.member") || s.starts_with("variable.language") {
            Tok::Variable
        } else if s.starts_with("invalid") {
            Tok::Invalid
        } else {
            continue;
        };
        return t;
    }
    Tok::Plain
}

pub fn find_syntax(lang_or_ext: &str) -> Option<&'static SyntaxReference> {
    let set = syntaxes();
    let l = lang_or_ext.trim().trim_start_matches('.').to_lowercase();
    if l.is_empty() {
        return None;
    }
    let alias = match l.as_str() {
        "ts" | "tsx" | "typescript" | "mts" | "cts" => "js",
        "jsx" | "mjs" | "cjs" | "javascript" | "node" => "js",
        "py" | "python3" => "py",
        "rs" | "rust" => "rs",
        "sh" | "bash" | "zsh" | "shell" | "console" => "sh",
        "ps1" | "powershell" | "pwsh" | "psm1" | "bat" | "cmd" => "sh",
        "yml" | "yaml" => "yaml",
        "md" | "markdown" => "md",
        "c++" | "cpp" | "hpp" | "cc" | "hh" => "cpp",
        "cs" | "csharp" | "c#" => "cs",
        "kt" | "kotlin" | "kts" => "java",
        "vue" | "svelte" | "html" | "htm" => "html",
        "toml" | "ini" | "cfg" | "conf" | "env" => "ini",
        "jsonc" | "json5" | "json" => "json",
        "dockerfile" => "sh",
        "golang" | "go" => "go",
        "rb" | "ruby" => "rb",
        "scss" | "sass" | "less" | "css" => "css",
        "sql" => "sql",
        other => other,
    };
    set.find_syntax_by_token(alias).or_else(|| set.find_syntax_by_extension(alias)).or_else(|| set.find_syntax_by_token(&l))
}

/// Kodu tek LayoutJob'a çevirir. `max_lines` aşılırsa sonrası düz yazılır.
pub fn highlight(code: &str, lang: &str, font: FontId) -> LayoutJob {
    let mut job = LayoutJob::default();
    let plain = |job: &mut LayoutJob, text: &str| {
        job.append(text, 0.0, TextFormat { font_id: font.clone(), color: theme::TEXT, ..Default::default() });
    };
    let Some(syntax) = find_syntax(lang) else {
        plain(&mut job, code);
        return job;
    };
    let mut state = ParseState::new(syntax);
    let mut stack = ScopeStack::new();
    for (n, line) in code.split_inclusive('\n').enumerate() {
        if n > 6000 || line.len() > 4000 {
            plain(&mut job, line);
            continue;
        }
        let Ok(ops) = state.parse_line(line, syntaxes()) else {
            plain(&mut job, line);
            continue;
        };
        let mut last = 0;
        for (pos, op) in ops {
            if pos > last {
                let tok = classify(&stack);
                job.append(&line[last..pos], 0.0, TextFormat { font_id: font.clone(), color: color(tok), ..Default::default() });
                last = pos;
            }
            apply(&mut stack, &op);
        }
        if last < line.len() {
            let tok = classify(&stack);
            job.append(&line[last..], 0.0, TextFormat { font_id: font.clone(), color: color(tok), ..Default::default() });
        }
    }
    job
}

fn apply(stack: &mut ScopeStack, op: &ScopeStackOp) {
    let _ = stack.apply(op);
}

/// Satır satır renklendirme (dosya görüntüleyicide sanal kaydırma için).
pub fn highlight_lines(code: &str, lang: &str) -> Vec<Vec<(usize, usize, Tok)>> {
    let mut out = Vec::new();
    let syntax = find_syntax(lang);
    let mut state = syntax.map(ParseState::new);
    let mut stack = ScopeStack::new();
    for (n, line) in code.split_inclusive('\n').enumerate() {
        let body_len = line.trim_end_matches(['\n', '\r']).len();
        let mut spans: Vec<(usize, usize, Tok)> = Vec::new();
        match state.as_mut() {
            Some(st) if n <= 20_000 && line.len() <= 4000 => {
                if let Ok(ops) = st.parse_line(line, syntaxes()) {
                    let mut last = 0;
                    for (pos, op) in ops {
                        let pos = pos.min(body_len);
                        if pos > last {
                            spans.push((last, pos, classify(&stack)));
                            last = pos;
                        }
                        apply(&mut stack, &op);
                    }
                    if last < body_len {
                        spans.push((last, body_len, classify(&stack)));
                    }
                } else {
                    spans.push((0, body_len, Tok::Plain));
                }
            }
            _ => spans.push((0, body_len, Tok::Plain)),
        }
        out.push(spans);
    }
    if code.ends_with('\n') || code.is_empty() {
        out.push(Vec::new());
    }
    out
}

/// Renklendirme önbelleği: aynı kod her karede yeniden ayrıştırılmaz.
#[derive(Default)]
pub struct Cache {
    map: HashMap<u64, (LayoutJob, f64)>,
}

impl Cache {
    pub fn get(&mut self, code: &str, lang: &str, font: &FontId, now: f64) -> LayoutJob {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        code.hash(&mut h);
        lang.hash(&mut h);
        font.size.to_bits().hash(&mut h);
        let key = h.finish();
        if let Some((job, t)) = self.map.get_mut(&key) {
            *t = now;
            return job.clone();
        }
        let job = highlight(code, lang, font.clone());
        if self.map.len() > 400 {
            let cutoff = now - 30.0;
            self.map.retain(|_, (_, t)| *t > cutoff);
        }
        self.map.insert(key, (job.clone(), now));
        job
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_common_languages() {
        for l in ["rs", "ts", "py", "json", "html", "css", "sh", "md", "go", "java", "c", "cpp", "yaml", "sql", "ps1"] {
            assert!(find_syntax(l).is_some(), "{l}");
        }
    }

    #[test]
    fn lines_cover_text() {
        let code = "fn main() {\n    let x = 1; // yorum\n}\n";
        let lines = highlight_lines(code, "rs");
        assert_eq!(lines.len(), 4);
        assert!(lines[1].iter().any(|(_, _, t)| *t == Tok::Comment));
        assert!(lines[0].iter().any(|(_, _, t)| *t == Tok::Keyword));
    }
}
