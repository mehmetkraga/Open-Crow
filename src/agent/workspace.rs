//! Çalışma klasörü: yol güvenliği, proje talimatları (OPENCROW.md, CLAUDE.md, AGENTS.md) ve beceriler.

use std::path::{Component, Path, PathBuf};

/// Yolu çalışma klasörüne çözer; klasör dışına çıkan yolu reddeder.
pub fn resolve(root: &Path, input: &str) -> anyhow::Result<PathBuf> {
    let raw = input.trim().trim_matches('"');
    let candidate = if raw.is_empty() || raw == "." {
        root.to_path_buf()
    } else {
        let p = Path::new(raw);
        if p.is_absolute() { p.to_path_buf() } else { root.join(p) }
    };
    let normalized = normalize(&candidate);
    let root_n = normalize(root);
    if !starts_with_ci(&normalized, &root_n) {
        anyhow::bail!("Yol çalışma klasörünün dışında: {input}");
    }
    Ok(normalized)
}

fn starts_with_ci(p: &Path, root: &Path) -> bool {
    if cfg!(windows) {
        let a = p.to_string_lossy().to_lowercase().replace('/', "\\");
        let b = root.to_string_lossy().to_lowercase().replace('/', "\\");
        let b = b.trim_end_matches('\\');
        a == b || a.starts_with(&format!("{b}\\"))
    } else {
        p.starts_with(root)
    }
}

/// Diske dokunmadan "." ve ".." bileşenlerini çözer.
pub fn normalize(p: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => {}
            other => out.push(other.as_os_str()),
        }
    }
    out
}

pub fn relative(root: &Path, p: &Path) -> String {
    let rel = p.strip_prefix(root).map(|r| r.to_path_buf()).unwrap_or_else(|_| p.to_path_buf());
    let s = rel.to_string_lossy().replace('\\', "/");
    if s.is_empty() { ".".into() } else { s }
}

pub fn truncate(s: &str, max: usize) -> String {
    if s.len() <= max {
        return s.to_string();
    }
    let head = s.floor_char_boundary(max * 2 / 3);
    let tail_start = s.ceil_char_boundary(s.len() - max / 3);
    format!("{}\n… ({} karakter kırpıldı) …\n{}", &s[..head], tail_start - head, &s[tail_start..])
}

pub const INSTRUCTION_FILES: [&str; 3] = ["OPENCROW.md", "CLAUDE.md", "AGENTS.md"];
const MAX_INSTRUCTIONS: usize = 24_000;

pub fn load_instructions(root: &Path) -> Vec<(String, String)> {
    INSTRUCTION_FILES
        .iter()
        .filter_map(|f| {
            let text = std::fs::read_to_string(root.join(f)).ok()?;
            let t = text.trim();
            (!t.is_empty()).then(|| (f.to_string(), t.to_string()))
        })
        .collect()
}

pub fn render_instructions(items: &[(String, String)]) -> String {
    if items.is_empty() {
        return String::new();
    }
    let body = items.iter().map(|(f, c)| format!("### {f}\n{c}")).collect::<Vec<_>>().join("\n\n");
    format!("Proje talimatları (kullanıcı tanımlı, bunlara uy):\n{}", truncate(&body, MAX_INSTRUCTIONS))
}

#[derive(Clone, Debug)]
pub struct Skill {
    pub name: String,
    pub description: String,
    pub body: String,
    pub source: PathBuf,
}

/// SKILL.md: `---` arasında basit anahtar: değer, ardından gövde.
pub fn parse_skill(source: &str, fallback: &str, path: PathBuf) -> Skill {
    let mut name = String::new();
    let mut description = String::new();
    let mut body = source.to_string();
    let trimmed = source.trim_start_matches('\u{feff}');
    if let Some(rest) = trimmed.strip_prefix("---") {
        if let Some(end) = rest.find("\n---") {
            let meta = &rest[..end];
            body = rest[end + 4..].trim_start_matches(['\r', '\n']).to_string();
            for line in meta.lines() {
                if let Some((k, v)) = line.split_once(':') {
                    let v = v.trim().trim_matches(['"', '\'']).to_string();
                    match k.trim() {
                        "name" => name = v,
                        "description" => description = v,
                        _ => {}
                    }
                }
            }
        }
    }
    if name.is_empty() {
        name = fallback.to_string();
    }
    if description.is_empty() {
        description = body.lines().find(|l| !l.trim().is_empty()).unwrap_or("").trim_start_matches('#').trim().to_string();
    }
    Skill { name: slug(&name), description, body: body.trim().to_string(), source: path }
}

fn slug(s: &str) -> String {
    let out: String = s
        .trim()
        .to_lowercase()
        .chars()
        .map(|c| if c.is_alphanumeric() || c == '-' || c == '_' || c == ':' { c } else { '-' })
        .collect();
    out.trim_matches('-').to_string()
}

/// Becerileri tarar: çalışma klasöründe `.opencrow/skills`, `.claude/skills`, `.agents/skills`
/// ve kullanıcı genelinde veri klasöründeki `skills`.
pub fn load_skills(root: Option<&Path>, global_dir: &Path) -> Vec<Skill> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Some(r) = root {
        for d in [".opencrow/skills", ".claude/skills", ".agents/skills"] {
            dirs.push(r.join(d));
        }
    }
    dirs.push(global_dir.join("skills"));
    let mut out: Vec<Skill> = Vec::new();
    for dir in dirs {
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            let file = if p.is_dir() { p.join("SKILL.md") } else { p.clone() };
            if file.extension().and_then(|x| x.to_str()).map(|x| !x.eq_ignore_ascii_case("md")).unwrap_or(true) {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(&file) else { continue };
            let fallback = if p.is_dir() {
                p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()
            } else {
                p.file_stem().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()
            };
            let skill = parse_skill(&text, &fallback, file);
            if !skill.name.is_empty() && !out.iter().any(|s| s.name == skill.name) {
                out.push(skill);
            }
        }
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

/// Çalışma klasörünün `.opencrow/settings.json` dosyası (yoksa `.claude/settings.json`).
pub fn project_settings(root: &Path) -> serde_json::Value {
    for f in [".opencrow/settings.json", ".claude/settings.json", ".claude/settings.local.json"] {
        if let Ok(t) = std::fs::read_to_string(root.join(f))
            && let Ok(v) = serde_json::from_str(&t)
        {
            return v;
        }
    }
    serde_json::Value::Null
}

/// "Hep izin ver" kuralını `.opencrow/settings.json` içine ekler.
pub fn persist_allow_rule(root: &Path, rule: &str) -> anyhow::Result<()> {
    let path = root.join(".opencrow/settings.json");
    let mut v: serde_json::Value =
        std::fs::read_to_string(&path).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_else(|| serde_json::json!({}));
    if !v.is_object() {
        v = serde_json::json!({});
    }
    let perms = v.as_object_mut().expect("nesne").entry("permissions").or_insert_with(|| serde_json::json!({}));
    if !perms.is_object() {
        *perms = serde_json::json!({});
    }
    let allow = perms.as_object_mut().expect("nesne").entry("allow").or_insert_with(|| serde_json::json!([]));
    if let Some(arr) = allow.as_array_mut()
        && !arr.iter().any(|x| x.as_str() == Some(rule))
    {
        arr.push(serde_json::Value::String(rule.to_string()));
    }
    std::fs::create_dir_all(path.parent().expect("üst klasör"))?;
    std::fs::write(&path, serde_json::to_string_pretty(&v)?)?;
    Ok(())
}

/// Sıradan bir klasör ağacı için gizlenecek adlar.
pub fn is_noise(name: &str) -> bool {
    matches!(
        name,
        ".git" | "node_modules" | "target" | ".next" | "dist" | "build" | ".venv" | "venv" | "__pycache__" | ".idea" | ".vs" | ".gradle" | ".DS_Store" | "Thumbs.db"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escape_blocked() {
        let root = if cfg!(windows) { Path::new("C:\\w\\proj") } else { Path::new("/w/proj") };
        assert!(resolve(root, "src/a.rs").is_ok());
        assert!(resolve(root, "../other/x").is_err());
        assert!(resolve(root, "src/../../x").is_err());
        assert!(resolve(root, ".").is_ok());
    }

    #[test]
    fn skill_frontmatter() {
        let s = parse_skill("---\nname: Deploy Site\ndescription: \"Yayına al\"\n---\n# Adımlar\n1. build", "x", PathBuf::new());
        assert_eq!(s.name, "deploy-site");
        assert_eq!(s.description, "Yayına al");
        assert!(s.body.starts_with("# Adımlar"));
    }
}
