//! İzin kuralları: allow / ask / deny. Sıra: önce deny, sonra ask, sonra allow.
//! Biçim Claude Code ile uyumludur: "Bash(npm test)", "Bash(npm run *)", "Read(src/**)", "WebFetch(domain:x.com)".

use regex::Regex;
use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Behavior {
    Allow,
    Ask,
    Deny,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Rule {
    pub behavior: Behavior,
    pub tool: String,
    pub specifier: Option<String>,
}

impl Rule {
    pub fn parse(text: &str, behavior: Behavior) -> Option<Rule> {
        let t = text.trim();
        if t.is_empty() {
            return None;
        }
        let (tool, spec) = match t.find('(') {
            Some(i) if t.ends_with(')') => (t[..i].trim(), Some(t[i + 1..t.len() - 1].trim().to_string())),
            Some(_) => return None,
            None => (t, None),
        };
        if tool != "*" && !tool.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
            return None;
        }
        Some(Rule { behavior, tool: tool.to_string(), specifier: spec.filter(|s| !s.is_empty()) })
    }

    pub fn format(&self) -> String {
        match &self.specifier {
            Some(s) => format!("{}({s})", self.tool),
            None => self.tool.clone(),
        }
    }
}

/// Uygulama araç adını kanonik izin adına çevirir.
pub fn canonical(tool: &str) -> &str {
    match tool {
        "list_dir" | "read_file" => "Read",
        "write_file" => "Write",
        "edit_file" | "delete_file" => "Edit",
        "grep" => "Grep",
        "glob" => "Glob",
        "run_command" => "Bash",
        "web_fetch" => "WebFetch",
        "web_search" => "WebSearch",
        "task" => "Task",
        "todo_write" => "TodoWrite",
        other => other,
    }
}

/// '*' komutlarda her şeyle; yol kipinde '*' tek seviye, '**' alt seviyelerle eşleşir.
pub fn glob_regex(pattern: &str, segment_mode: bool) -> Regex {
    let mut out = String::from("(?i)^");
    let chars: Vec<char> = pattern.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '*' {
            if i + 1 < chars.len() && chars[i + 1] == '*' {
                out.push_str(".*");
                i += 2;
                continue;
            }
            out.push_str(if segment_mode { "[^/]*" } else { ".*" });
        } else {
            out.push_str(&regex::escape(&c.to_string()));
        }
        i += 1;
    }
    out.push('$');
    Regex::new(&out).unwrap_or_else(|_| Regex::new("^$").expect("boş kalıp"))
}

fn norm_path(s: &str) -> String {
    s.replace('\\', "/").trim_start_matches("./").to_string()
}

fn host_of(url: &str) -> Option<String> {
    let after = url.split("://").nth(1)?;
    let host = after.split(['/', '?', '#']).next()?;
    let host = host.rsplit('@').next()?;
    Some(host.split(':').next()?.to_lowercase())
}

pub fn matches(rule: &Rule, tool: &str, args: &Value) -> bool {
    if rule.tool != "*" && !rule.tool.eq_ignore_ascii_case(tool) {
        return false;
    }
    let Some(spec) = &rule.specifier else { return true };
    let s = |k: &str| args.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string();
    match tool {
        "Bash" => glob_regex(spec, false).is_match(s("command").trim()),
        "Read" | "Write" | "Edit" | "Glob" | "Grep" => glob_regex(&norm_path(spec), true).is_match(&norm_path(&s("path"))),
        "WebFetch" => {
            let url = s("url");
            if let Some(domain) = spec.strip_prefix("domain:") {
                let d = domain.to_lowercase();
                host_of(&url).map(|h| h == d || h.ends_with(&format!(".{d}"))).unwrap_or(false)
            } else {
                glob_regex(spec, false).is_match(&url)
            }
        }
        _ => {
            // MCP ve diğer araçlar: kalıp araç adına uygulanır
            glob_regex(spec, false).is_match(tool)
        }
    }
}

pub fn evaluate(rules: &[Rule], tool: &str, args: &Value) -> Option<Behavior> {
    for b in [Behavior::Deny, Behavior::Ask, Behavior::Allow] {
        if rules.iter().any(|r| r.behavior == b && matches(r, tool, args)) {
            return Some(b);
        }
    }
    None
}

/// `.opencrow/settings.json` ya da Claude Code biçimindeki `permissions` bloğu.
pub fn from_settings(v: &Value) -> Vec<Rule> {
    let mut out = Vec::new();
    let Some(p) = v.get("permissions") else { return out };
    for (key, b) in [("allow", Behavior::Allow), ("ask", Behavior::Ask), ("deny", Behavior::Deny)] {
        if let Some(list) = p.get(key).and_then(|l| l.as_array()) {
            for e in list {
                if let Some(r) = e.as_str().and_then(|s| Rule::parse(s, b)) {
                    out.push(r);
                }
            }
        }
    }
    out
}

pub fn from_lists(allow: &[String], ask: &[String], deny: &[String]) -> Vec<Rule> {
    let mut out = Vec::new();
    for (list, b) in [(allow, Behavior::Allow), (ask, Behavior::Ask), (deny, Behavior::Deny)] {
        out.extend(list.iter().filter_map(|s| Rule::parse(s, b)));
    }
    out
}

/// "Hep izin ver" için bu çağrıya uyan kural.
pub fn allow_rule_for(tool_name: &str, args: &Value) -> Option<Rule> {
    let tool = canonical(tool_name);
    let s = |k: &str| args.get(k).and_then(|v| v.as_str()).map(|x| x.trim().to_string()).filter(|x| !x.is_empty());
    match tool {
        "Bash" => s("command").map(|c| {
            // İlk kelime + yıldız: "npm test" → "npm test*" yerine tam komut; güvenli taraf
            Rule { behavior: Behavior::Allow, tool: "Bash".into(), specifier: Some(c) }
        }),
        "Write" | "Edit" => s("path").map(|p| Rule { behavior: Behavior::Allow, tool: tool.into(), specifier: Some(norm_path(&p)) }),
        _ if tool_name.starts_with("mcp__") => Some(Rule { behavior: Behavior::Allow, tool: tool_name.into(), specifier: None }),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn order_deny_first() {
        let rules = vec![
            Rule::parse("Bash(npm *)", Behavior::Allow).unwrap(),
            Rule::parse("Bash(npm publish*)", Behavior::Deny).unwrap(),
        ];
        assert_eq!(evaluate(&rules, "Bash", &json!({"command":"npm test"})), Some(Behavior::Allow));
        assert_eq!(evaluate(&rules, "Bash", &json!({"command":"npm publish --tag x"})), Some(Behavior::Deny));
        assert_eq!(evaluate(&rules, "Bash", &json!({"command":"cargo build"})), None);
    }

    #[test]
    fn path_segments() {
        let r = Rule::parse("Read(src/*)", Behavior::Deny).unwrap();
        assert!(matches(&r, "Read", &json!({"path":"src/a.rs"})));
        assert!(!matches(&r, "Read", &json!({"path":"src/x/a.rs"})));
        let r2 = Rule::parse("Read(src/**)", Behavior::Deny).unwrap();
        assert!(matches(&r2, "Read", &json!({"path":"src\\x\\a.rs"})));
    }

    #[test]
    fn domains() {
        let r = Rule::parse("WebFetch(domain:docs.rs)", Behavior::Allow).unwrap();
        assert!(matches(&r, "WebFetch", &json!({"url":"https://docs.rs/egui"})));
        assert!(matches(&r, "WebFetch", &json!({"url":"https://x.docs.rs/"})));
        assert!(!matches(&r, "WebFetch", &json!({"url":"https://evildocs.rs/"})));
    }
}
