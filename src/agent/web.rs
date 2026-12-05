//! Web erişimi: sayfa indirme (HTML → düz metin) ve DuckDuckGo HTML araması.

use std::sync::LazyLock;
use std::time::Duration;

use regex::Regex;

static RE_DROP: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?is)<(script|style|noscript|svg|head|template|iframe)\b.*?</\s*(script|style|noscript|svg|head|template|iframe)\s*>").expect("re"));
static RE_COMMENT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?s)<!--.*?-->").expect("re"));
static RE_BLOCK: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)</?(p|div|br|li|ul|ol|tr|table|section|article|header|footer|nav|main|h[1-6]|pre|blockquote)\b[^>]*>").expect("re"));
static RE_TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?s)<[^>]+>").expect("re"));
static RE_SPACES: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[ \t\u{a0}]+").expect("re"));
static RE_LINES: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\n\s*\n\s*\n+").expect("re"));
static RE_ENTITY: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"&(#x?[0-9a-fA-F]+|[a-zA-Z]+);").expect("re"));

pub fn decode_entities(s: &str) -> String {
    RE_ENTITY
        .replace_all(s, |c: &regex::Captures| {
            let e = &c[1];
            if let Some(hex) = e.strip_prefix("#x").or_else(|| e.strip_prefix("#X")) {
                return u32::from_str_radix(hex, 16).ok().and_then(char::from_u32).map(|c| c.to_string()).unwrap_or_default();
            }
            if let Some(dec) = e.strip_prefix('#') {
                return dec.parse::<u32>().ok().and_then(char::from_u32).map(|c| c.to_string()).unwrap_or_default();
            }
            match e {
                "amp" => "&",
                "lt" => "<",
                "gt" => ">",
                "quot" => "\"",
                "apos" | "#39" => "'",
                "nbsp" => " ",
                "mdash" => "—",
                "ndash" => "–",
                "hellip" => "…",
                "copy" => "©",
                "rsquo" | "lsquo" => "'",
                "rdquo" | "ldquo" => "\"",
                _ => "",
            }
            .to_string()
        })
        .to_string()
}

pub fn html_to_text(html: &str) -> String {
    let s = RE_DROP.replace_all(html, " ");
    let s = RE_COMMENT.replace_all(&s, " ");
    let s = RE_BLOCK.replace_all(&s, "\n");
    let s = RE_TAG.replace_all(&s, "");
    let s = decode_entities(&s);
    let s = RE_SPACES.replace_all(&s, " ");
    let s: String = s.lines().map(|l| l.trim()).collect::<Vec<_>>().join("\n");
    RE_LINES.replace_all(&s, "\n\n").trim().to_string()
}

fn http() -> reqwest::Client {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(25))
        .redirect(reqwest::redirect::Policy::limited(6))
        .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) OpenCrow/3")
        .build()
        .unwrap_or_default()
}

pub async fn fetch(url: &str, max_chars: usize) -> anyhow::Result<String> {
    let url = url.trim();
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        anyhow::bail!("Yalnızca http(s) adresleri indirilebilir.");
    }
    let resp = http()
        .get(url)
        .header("Accept", "text/html,text/plain,application/json;q=0.9,*/*;q=0.5")
        .send()
        .await
        .map_err(|e| anyhow::anyhow!("Sayfa alınamadı: {e}"))?;
    let status = resp.status();
    let ctype = resp.headers().get("content-type").and_then(|v| v.to_str().ok()).unwrap_or("").to_lowercase();
    if ctype.starts_with("image/") || ctype.contains("octet-stream") || ctype.contains("pdf") || ctype.contains("zip") {
        anyhow::bail!("Bu adres metin değil ({ctype}).");
    }
    let bytes = resp.bytes().await.map_err(|e| anyhow::anyhow!("Okunamadı: {e}"))?;
    let raw = String::from_utf8_lossy(&bytes[..bytes.len().min(3_000_000)]).to_string();
    let text = if ctype.contains("html") || raw.trim_start().to_lowercase().starts_with("<!doctype") || raw.trim_start().starts_with("<html") {
        html_to_text(&raw)
    } else {
        raw
    };
    let mut out = format!("HTTP {} · {url}\n\n", status.as_u16());
    out.push_str(&super::workspace::truncate(&text, max_chars));
    Ok(out)
}

pub struct SearchHit {
    pub title: String,
    pub url: String,
    pub snippet: String,
}

static RE_RESULT_LINK: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"(?s)<a[^>]*class="result__a"[^>]*href="([^"]+)"[^>]*>(.*?)</a>"#).expect("re"));
static RE_SNIPPET: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"(?s)class="result__snippet"[^>]*>(.*?)</(a|div|td)>"#).expect("re"));

fn clean_ddg_url(u: &str) -> String {
    let u = decode_entities(u);
    if let Some(pos) = u.find("uddg=") {
        let rest = &u[pos + 5..];
        let enc = rest.split('&').next().unwrap_or(rest);
        return percent_decode(enc);
    }
    if u.starts_with("//") { format!("https:{u}") } else { u }
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(b) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(b);
                i += 3;
                continue;
            }
        } else if bytes[i] == b'+' {
            out.push(b' ');
            i += 1;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

fn percent_encode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            b' ' => "+".into(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

pub fn parse_ddg(html: &str, limit: usize) -> Vec<SearchHit> {
    let blocks: Vec<&str> = html.split("class=\"result results_links").skip(1).collect();
    let mut out = Vec::new();
    for b in blocks {
        let Some(link) = RE_RESULT_LINK.captures(b) else { continue };
        let url = clean_ddg_url(&link[1]);
        if url.contains("duckduckgo.com/y.js") {
            continue; // reklam
        }
        let title = html_to_text(&link[2]).replace('\n', " ");
        let snippet = RE_SNIPPET.captures(b).map(|c| html_to_text(&c[1]).replace('\n', " ")).unwrap_or_default();
        out.push(SearchHit { title, url, snippet });
        if out.len() >= limit {
            break;
        }
    }
    out
}

pub async fn search(query: &str, limit: usize) -> anyhow::Result<Vec<SearchHit>> {
    let q = query.trim();
    if q.is_empty() {
        anyhow::bail!("Arama metni boş.");
    }
    let url = format!("https://html.duckduckgo.com/html/?q={}", percent_encode(q));
    let html = http()
        .get(&url)
        .header("Accept", "text/html")
        .send()
        .await
        .map_err(|e| anyhow::anyhow!("Arama yapılamadı: {e}"))?
        .text()
        .await
        .unwrap_or_default();
    Ok(parse_ddg(&html, limit))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_html() {
        let t = html_to_text("<html><head><title>x</title></head><body><script>var a=1;</script><p>Merhaba&nbsp;<b>dünya</b></p><p>İki &amp; üç</p></body></html>");
        assert_eq!(t, "Merhaba dünya\n\nİki & üç");
    }

    #[test]
    fn ddg_url() {
        assert_eq!(clean_ddg_url("//duckduckgo.com/l/?uddg=https%3A%2F%2Fdocs.rs%2Fegui&amp;rut=1"), "https://docs.rs/egui");
    }
}
