//! OpenAI uyumlu sağlayıcılar için akışlı (SSE) istemci: metin, düşünce, araç çağrısı ve kullanım.

use std::collections::BTreeMap;
use std::time::Duration;

use futures_util::StreamExt;
use serde_json::{Value, json};

use crate::model::{ToolCall, Usage};

pub fn client() -> reqwest::Client {
    reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(20))
        .pool_idle_timeout(Duration::from_secs(90))
        .user_agent(concat!("OpenCrow/", env!("CARGO_PKG_VERSION")))
        .build()
        .unwrap_or_default()
}

/// Kullanıcının girdiği adresi `.../v1/<endpoint>` biçimine getirir.
pub fn endpoint(base: &str, path: &str) -> String {
    let mut b = base.trim().to_string();
    if b.is_empty() {
        return String::new();
    }
    if !b.starts_with("http://") && !b.starts_with("https://") {
        b = if b.starts_with("localhost") || b.starts_with("127.0.0.1") { format!("http://{b}") } else { format!("https://{b}") };
    }
    while b.ends_with('/') {
        b.pop();
    }
    for suffix in ["/chat/completions", "/models", "/messages"] {
        if let Some(stripped) = b.strip_suffix(suffix) {
            b = stripped.to_string();
        }
    }
    let has_version = b.rsplit('/').next().map(|seg| seg.len() >= 2 && seg.starts_with('v') && seg[1..].chars().all(|c| c.is_ascii_digit() || c.is_ascii_alphabetic())).unwrap_or(false)
        || b.ends_with("/openai");
    if has_version { format!("{b}{path}") } else { format!("{b}/v1{path}") }
}

pub fn parse_error(text: &str) -> String {
    if let Ok(v) = serde_json::from_str::<Value>(text) {
        let msg = v
            .pointer("/error/message")
            .and_then(|m| m.as_str())
            .or_else(|| v.get("error").and_then(|e| e.as_str()))
            .or_else(|| v.get("message").and_then(|m| m.as_str()))
            .or_else(|| v.get("detail").and_then(|m| m.as_str()));
        if let Some(m) = msg {
            return m.to_string();
        }
    }
    let t = text.trim();
    if t.len() > 400 { format!("{}…", &t[..t.floor_char_boundary(400)]) } else { t.to_string() }
}

pub struct StreamResult {
    pub content: String,
    pub reasoning: String,
    pub tool_calls: Vec<ToolCall>,
    pub finish_reason: Option<String>,
    pub usage: Option<Usage>,
}

#[derive(Default)]
struct Acc {
    content: String,
    reasoning: String,
    calls: BTreeMap<u64, (String, String, String)>,
    finish: Option<String>,
    usage: Option<Usage>,
}

impl Acc {
    /// Bir parçayı ekler; yeni gelen (metin, düşünce) farkını döndürür.
    fn push(&mut self, chunk: &Value) -> (String, String) {
        if let Some(u) = chunk.get("usage").filter(|u| u.is_object()) {
            self.usage = Some(Usage {
                prompt: u.get("prompt_tokens").and_then(|x| x.as_u64()).unwrap_or(0),
                completion: u.get("completion_tokens").and_then(|x| x.as_u64()).unwrap_or(0),
            });
        }
        let Some(choice) = chunk.get("choices").and_then(|c| c.get(0)) else { return Default::default() };
        let delta = choice.get("delta").cloned().unwrap_or(Value::Null);
        let mut text = String::new();
        let mut think = String::new();
        if let Some(s) = delta.get("content").and_then(|c| c.as_str()) {
            text.push_str(s);
        }
        for key in ["reasoning_content", "reasoning"] {
            if let Some(s) = delta.get(key).and_then(|c| c.as_str()) {
                think.push_str(s);
                break;
            }
        }
        if let Some(arr) = delta.get("tool_calls").and_then(|t| t.as_array()) {
            for (i, tc) in arr.iter().enumerate() {
                let idx = tc.get("index").and_then(|x| x.as_u64()).unwrap_or(i as u64);
                let entry = self.calls.entry(idx).or_default();
                if let Some(id) = tc.get("id").and_then(|x| x.as_str())
                    && !id.is_empty()
                {
                    entry.0 = id.to_string();
                }
                if let Some(f) = tc.get("function") {
                    if let Some(n) = f.get("name").and_then(|x| x.as_str()) {
                        entry.1.push_str(n);
                    }
                    if let Some(a) = f.get("arguments").and_then(|x| x.as_str()) {
                        entry.2.push_str(a);
                    }
                }
            }
        }
        if let Some(f) = choice.get("finish_reason").and_then(|f| f.as_str()) {
            self.finish = Some(f.to_string());
        }
        self.content.push_str(&text);
        self.reasoning.push_str(&think);
        (text, think)
    }

    fn finish(self) -> StreamResult {
        let stamp = crate::model::now_ms();
        let tool_calls = self
            .calls
            .into_values()
            .enumerate()
            .filter(|(_, (_, n, _))| !n.is_empty())
            .map(|(i, (id, name, args))| ToolCall {
                id: if id.is_empty() { format!("call_{i}_{stamp}") } else { id },
                name,
                arguments: if args.trim().is_empty() { "{}".into() } else { args },
            })
            .collect();
        StreamResult { content: self.content, reasoning: self.reasoning, tool_calls, finish_reason: self.finish, usage: self.usage }
    }
}

pub struct ChatRequest<'a> {
    pub base_url: &'a str,
    pub api_key: &'a str,
    pub model: &'a str,
    pub messages: &'a [Value],
    pub tools: &'a [Value],
    pub ask_usage: bool,
}

/// Akışlı tamamlama. `on_delta(metin, düşünce)` her parçada çağrılır.
/// Hız sınırı ve geçici sunucu hatalarında iki kez yeniden dener.
pub async fn stream_chat(
    http: &reqwest::Client,
    req: ChatRequest<'_>,
    mut on_delta: impl FnMut(&str, &str),
    mut on_notice: impl FnMut(String),
) -> anyhow::Result<StreamResult> {
    let url = endpoint(req.base_url, "/chat/completions");
    if url.is_empty() {
        anyhow::bail!("API adresi tanımlı değil. Ayarlar › Sağlayıcılar bölümünden ekle.");
    }
    let mut ask_usage = req.ask_usage;
    let mut attempt = 0;
    loop {
        attempt += 1;
        let mut body = json!({ "model": req.model, "messages": req.messages, "stream": true });
        if !req.tools.is_empty() {
            body["tools"] = Value::Array(req.tools.to_vec());
        }
        if ask_usage {
            body["stream_options"] = json!({ "include_usage": true });
        }
        let mut rb = http.post(&url).json(&body);
        if !req.api_key.is_empty() {
            rb = rb.bearer_auth(req.api_key);
        }
        let resp = match rb.send().await {
            Ok(r) => r,
            Err(e) => {
                if attempt < 3 {
                    on_notice(format!("Bağlantı koptu, yeniden deneniyor ({attempt}/2)"));
                    tokio::time::sleep(Duration::from_millis(1200 * attempt as u64)).await;
                    continue;
                }
                anyhow::bail!("Sağlayıcıya bağlanılamadı: {}. Adresi ve internet bağlantını kontrol et.", short_err(&e));
            }
        };
        let status = resp.status();
        if !status.is_success() {
            let text = resp.text().await.unwrap_or_default();
            let msg = parse_error(&text);
            if status.as_u16() == 400 && ask_usage && (msg.contains("stream_options") || msg.contains("include_usage")) {
                ask_usage = false;
                continue;
            }
            if (status.as_u16() == 429 || status.is_server_error()) && attempt < 3 {
                on_notice(format!("Sağlayıcı meşgul ({}), {} sn sonra yeniden deneniyor", status.as_u16(), 2 * attempt));
                tokio::time::sleep(Duration::from_secs(2 * attempt as u64)).await;
                continue;
            }
            if status.as_u16() == 401 || status.as_u16() == 403 {
                anyhow::bail!("Yetki reddedildi ({}): API anahtarını kontrol et. {msg}", status.as_u16());
            }
            anyhow::bail!("Sağlayıcı hatası ({}): {msg}", status.as_u16());
        }

        let mut acc = Acc::default();
        let mut buf: Vec<u8> = Vec::new();
        let mut stream = resp.bytes_stream();
        let mut done = false;
        while let Some(piece) = stream.next().await {
            let piece = piece.map_err(|e| anyhow::anyhow!("Akış kesildi: {}", short_err(&e)))?;
            buf.extend_from_slice(&piece);
            while let Some(pos) = buf.iter().position(|b| *b == b'\n') {
                let line: Vec<u8> = buf.drain(..=pos).collect();
                let line = String::from_utf8_lossy(&line);
                match handle_line(&line, &mut acc, &mut on_delta)? {
                    LineOutcome::Done => {
                        done = true;
                        break;
                    }
                    LineOutcome::Continue => {}
                }
            }
            if done {
                break;
            }
        }
        if !done && !buf.is_empty() {
            let line = String::from_utf8_lossy(&buf).to_string();
            let _ = handle_line(&line, &mut acc, &mut on_delta)?;
        }
        return Ok(acc.finish());
    }
}

enum LineOutcome {
    Continue,
    Done,
}

fn handle_line(line: &str, acc: &mut Acc, on_delta: &mut impl FnMut(&str, &str)) -> anyhow::Result<LineOutcome> {
    let t = line.trim();
    let Some(payload) = t.strip_prefix("data:") else { return Ok(LineOutcome::Continue) };
    let payload = payload.trim();
    if payload == "[DONE]" {
        return Ok(LineOutcome::Done);
    }
    let Ok(v) = serde_json::from_str::<Value>(payload) else { return Ok(LineOutcome::Continue) };
    if let Some(err) = v.get("error") {
        let msg = err.get("message").and_then(|m| m.as_str()).or(err.as_str()).unwrap_or("Sağlayıcı akış sırasında hata verdi.");
        anyhow::bail!("{msg}");
    }
    let (text, think) = acc.push(&v);
    if !text.is_empty() || !think.is_empty() {
        on_delta(&text, &think);
    }
    Ok(LineOutcome::Continue)
}

fn short_err(e: &reqwest::Error) -> String {
    let s = e.to_string();
    if s.len() > 200 { format!("{}…", &s[..s.floor_char_boundary(200)]) } else { s }
}

/// Tek seferlik (akışsız) istek: özetleme gibi yan işler için.
pub async fn complete(http: &reqwest::Client, base_url: &str, api_key: &str, model: &str, messages: Vec<Value>) -> anyhow::Result<String> {
    let url = endpoint(base_url, "/chat/completions");
    let mut rb = http.post(&url).json(&json!({ "model": model, "messages": messages }));
    if !api_key.is_empty() {
        rb = rb.bearer_auth(api_key);
    }
    let resp = rb.send().await.map_err(|e| anyhow::anyhow!("Bağlanılamadı: {}", short_err(&e)))?;
    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        anyhow::bail!("Sağlayıcı hatası ({}): {}", status.as_u16(), parse_error(&text));
    }
    let v: Value = serde_json::from_str(&text)?;
    Ok(v.pointer("/choices/0/message/content").and_then(|c| c.as_str()).unwrap_or("").to_string())
}

/// Sağlayıcının model listesi. `{data:[...]}`, `{models:[...]}` ve düz dizi biçimleri desteklenir.
pub async fn fetch_models(base_url: &str, api_key: &str) -> anyhow::Result<Vec<String>> {
    let url = endpoint(base_url, "/models");
    if url.is_empty() {
        anyhow::bail!("Adres boş.");
    }
    let http = client();
    let mut rb = http.get(&url).timeout(Duration::from_secs(25));
    if !api_key.is_empty() {
        rb = rb.bearer_auth(api_key).header("x-api-key", api_key).header("anthropic-version", "2023-06-01");
    }
    let resp = rb.send().await.map_err(|e| anyhow::anyhow!("Bağlanılamadı: {}", short_err(&e)))?;
    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    if status.as_u16() == 401 || status.as_u16() == 403 {
        anyhow::bail!("Anahtar geçersiz ya da eksik ({}).", status.as_u16());
    }
    if !status.is_success() {
        anyhow::bail!("Model listesi alınamadı ({}): {}", status.as_u16(), parse_error(&text));
    }
    let v: Value = serde_json::from_str(&text).map_err(|_| anyhow::anyhow!("Beklenmeyen yanıt biçimi."))?;
    let arr = v
        .as_array()
        .cloned()
        .or_else(|| v.get("data").and_then(|d| d.as_array()).cloned())
        .or_else(|| v.get("models").and_then(|d| d.as_array()).cloned())
        .unwrap_or_default();
    let mut ids: Vec<String> = arr
        .iter()
        .filter_map(|m| {
            m.as_str()
                .map(|s| s.to_string())
                .or_else(|| m.get("id").and_then(|x| x.as_str()).map(|s| s.to_string()))
                .or_else(|| m.get("name").and_then(|x| x.as_str()).map(|s| s.to_string()))
        })
        .map(|s| s.trim_start_matches("models/").to_string())
        .filter(|s| !s.is_empty())
        .collect();
    ids.sort();
    ids.dedup();
    Ok(ids)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn endpoint_forms() {
        assert_eq!(endpoint("https://api.openai.com/v1", "/models"), "https://api.openai.com/v1/models");
        assert_eq!(endpoint("api.openai.com", "/models"), "https://api.openai.com/v1/models");
        assert_eq!(endpoint("localhost:1234", "/models"), "http://localhost:1234/v1/models");
        assert_eq!(endpoint("https://x.ai/v1/chat/completions", "/models"), "https://x.ai/v1/models");
        assert_eq!(
            endpoint("https://generativelanguage.googleapis.com/v1beta/openai", "/models"),
            "https://generativelanguage.googleapis.com/v1beta/openai/models"
        );
        assert_eq!(endpoint("https://openrouter.ai/api/v1/", "/chat/completions"), "https://openrouter.ai/api/v1/chat/completions");
    }

    #[test]
    fn tool_call_accumulates() {
        let mut acc = Acc::default();
        acc.push(&json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"a","function":{"name":"read_","arguments":"{\"pa"}}]}}]}));
        acc.push(&json!({"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"name":"file","arguments":"th\":1}"}}]},"finish_reason":"tool_calls"}]}));
        let r = acc.finish();
        assert_eq!(r.tool_calls.len(), 1);
        assert_eq!(r.tool_calls[0].name, "read_file");
        assert_eq!(r.tool_calls[0].arguments, "{\"path\":1}");
        assert_eq!(r.finish_reason.as_deref(), Some("tool_calls"));
    }
}
