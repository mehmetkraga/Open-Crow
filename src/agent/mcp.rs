//! MCP (Model Context Protocol) istemcisi: stdio ve Streamable HTTP sunucuları.
//! Yapılandırma Claude Code ile aynı biçimdedir: `{ "mcpServers": { "ad": { "command": ..., "args": [...] } } }`.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin};
use tokio::sync::{Mutex, oneshot};

const PROTOCOL: &str = "2025-06-18";

#[derive(Clone, Debug)]
pub struct McpTool {
    pub server: String,
    pub name: String,
    pub description: String,
    pub schema: Value,
}

impl McpTool {
    /// Modele görünen ad: mcp__sunucu__araç (yalnız güvenli karakterler, en çok 64).
    pub fn exposed_name(&self) -> String {
        let clean = |s: &str| s.chars().map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '-' { c } else { '_' }).collect::<String>();
        let mut n = format!("mcp__{}__{}", clean(&self.server), clean(&self.name));
        n.truncate(64);
        n
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum ServerState {
    Connecting,
    Ready,
    Failed(String),
}

#[derive(Clone, Debug)]
pub struct ServerInfo {
    pub name: String,
    pub state: ServerState,
    pub tools: Vec<McpTool>,
    pub transport: String,
}

enum Transport {
    Stdio {
        stdin: Mutex<ChildStdin>,
        pending: Arc<Mutex<HashMap<u64, oneshot::Sender<Value>>>>,
        _child: Mutex<Child>,
    },
    Http {
        url: String,
        headers: Vec<(String, String)>,
        session: Mutex<Option<String>>,
        http: reqwest::Client,
    },
}

struct Conn {
    transport: Transport,
    next: AtomicU64,
}

impl Conn {
    async fn request(&self, method: &str, params: Value, timeout: Duration) -> anyhow::Result<Value> {
        let id = self.next.fetch_add(1, Ordering::SeqCst);
        let msg = json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params });
        let reply = match &self.transport {
            Transport::Stdio { stdin, pending, .. } => {
                let (tx, rx) = oneshot::channel();
                pending.lock().await.insert(id, tx);
                {
                    let mut w = stdin.lock().await;
                    w.write_all(format!("{msg}\n").as_bytes()).await?;
                    w.flush().await?;
                }
                match tokio::time::timeout(timeout, rx).await {
                    Ok(Ok(v)) => v,
                    Ok(Err(_)) => anyhow::bail!("Sunucu bağlantısı kapandı."),
                    Err(_) => {
                        pending.lock().await.remove(&id);
                        anyhow::bail!("{method} {} sn içinde yanıt vermedi.", timeout.as_secs())
                    }
                }
            }
            Transport::Http { url, headers, session, http } => {
                let mut rb = http
                    .post(url)
                    .timeout(timeout)
                    .header("Accept", "application/json, text/event-stream")
                    .header("MCP-Protocol-Version", PROTOCOL)
                    .json(&msg);
                for (k, v) in headers {
                    rb = rb.header(k.as_str(), v.as_str());
                }
                if let Some(s) = session.lock().await.clone() {
                    rb = rb.header("Mcp-Session-Id", s);
                }
                let resp = rb.send().await?;
                if let Some(s) = resp.headers().get("mcp-session-id").and_then(|v| v.to_str().ok()) {
                    *session.lock().await = Some(s.to_string());
                }
                let status = resp.status();
                let ctype = resp.headers().get("content-type").and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
                let text = resp.text().await?;
                if !status.is_success() {
                    anyhow::bail!("HTTP {}: {}", status.as_u16(), super::provider::parse_error(&text));
                }
                if ctype.contains("event-stream") {
                    text.lines()
                        .filter_map(|l| l.trim().strip_prefix("data:"))
                        .filter_map(|d| serde_json::from_str::<Value>(d.trim()).ok())
                        .find(|v| v.get("id").and_then(|x| x.as_u64()) == Some(id))
                        .ok_or_else(|| anyhow::anyhow!("Yanıt akışında sonuç yok."))?
                } else {
                    serde_json::from_str(&text)?
                }
            }
        };
        if let Some(err) = reply.get("error") {
            let m = err.get("message").and_then(|m| m.as_str()).unwrap_or("bilinmeyen hata");
            anyhow::bail!("{m}");
        }
        Ok(reply.get("result").cloned().unwrap_or(Value::Null))
    }

    async fn notify(&self, method: &str) {
        let msg = json!({ "jsonrpc": "2.0", "method": method });
        match &self.transport {
            Transport::Stdio { stdin, .. } => {
                let mut w = stdin.lock().await;
                let _ = w.write_all(format!("{msg}\n").as_bytes()).await;
                let _ = w.flush().await;
            }
            Transport::Http { url, headers, session, http } => {
                let mut rb = http.post(url).header("Accept", "application/json, text/event-stream").json(&msg);
                for (k, v) in headers {
                    rb = rb.header(k.as_str(), v.as_str());
                }
                if let Some(s) = session.lock().await.clone() {
                    rb = rb.header("Mcp-Session-Id", s);
                }
                let _ = rb.send().await;
            }
        }
    }
}

#[derive(Default)]
pub struct McpHub {
    conns: Mutex<HashMap<String, Arc<Conn>>>,
    info: std::sync::Mutex<Vec<ServerInfo>>,
}

impl McpHub {
    pub fn snapshot(&self) -> Vec<ServerInfo> {
        self.info.lock().map(|g| g.clone()).unwrap_or_default()
    }

    pub fn tools(&self) -> Vec<McpTool> {
        self.snapshot().into_iter().filter(|s| s.state == ServerState::Ready).flat_map(|s| s.tools).collect()
    }

    fn set_info(&self, info: ServerInfo) {
        if let Ok(mut g) = self.info.lock() {
            if let Some(slot) = g.iter_mut().find(|s| s.name == info.name) {
                *slot = info;
            } else {
                g.push(info);
            }
        }
    }

    /// Yapılandırmayı okuyup tüm sunuculara yeniden bağlanır.
    pub async fn reload(self: Arc<Self>, configs: Vec<Value>, on_change: impl Fn() + Send + Sync + 'static) {
        self.conns.lock().await.clear();
        if let Ok(mut g) = self.info.lock() {
            g.clear();
        }
        let on_change = Arc::new(on_change);
        let mut servers: Vec<(String, Value)> = Vec::new();
        for cfg in configs {
            if let Some(map) = cfg.get("mcpServers").and_then(|m| m.as_object()) {
                for (name, sc) in map {
                    if sc.get("disabled").and_then(|d| d.as_bool()) == Some(true) {
                        continue;
                    }
                    servers.retain(|(n, _)| n != name);
                    servers.push((name.clone(), sc.clone()));
                }
            }
        }
        for (name, sc) in servers {
            let transport = if sc.get("url").is_some() { "http" } else { "stdio" };
            self.set_info(ServerInfo { name: name.clone(), state: ServerState::Connecting, tools: vec![], transport: transport.into() });
            on_change();
            let hub = self.clone();
            let cb = on_change.clone();
            tokio::spawn(async move {
                let result = connect(&name, &sc).await;
                match result {
                    Ok((conn, tools)) => {
                        hub.conns.lock().await.insert(name.clone(), Arc::new(conn));
                        hub.set_info(ServerInfo { name, state: ServerState::Ready, tools, transport: transport.into() });
                    }
                    Err(e) => hub.set_info(ServerInfo { name, state: ServerState::Failed(e.to_string()), tools: vec![], transport: transport.into() }),
                }
                cb();
            });
        }
    }

    pub async fn call(&self, exposed: &str, args: Value) -> anyhow::Result<(String, bool)> {
        let tool = self.tools().into_iter().find(|t| t.exposed_name() == exposed).ok_or_else(|| anyhow::anyhow!("MCP aracı bulunamadı: {exposed}"))?;
        let conn = self.conns.lock().await.get(&tool.server).cloned().ok_or_else(|| anyhow::anyhow!("{} sunucusu bağlı değil.", tool.server))?;
        let result = conn
            .request("tools/call", json!({ "name": tool.name, "arguments": if args.is_object() { args } else { json!({}) } }), Duration::from_secs(300))
            .await?;
        let is_error = result.get("isError").and_then(|b| b.as_bool()).unwrap_or(false);
        let mut parts: Vec<String> = Vec::new();
        if let Some(arr) = result.get("content").and_then(|c| c.as_array()) {
            for item in arr {
                match item.get("type").and_then(|t| t.as_str()) {
                    Some("text") => parts.push(item.get("text").and_then(|t| t.as_str()).unwrap_or("").to_string()),
                    Some("image") => parts.push("[görsel içerik]".into()),
                    Some("resource") => {
                        let r = item.get("resource").cloned().unwrap_or(Value::Null);
                        parts.push(r.get("text").and_then(|t| t.as_str()).map(|s| s.to_string()).unwrap_or_else(|| r.to_string()));
                    }
                    _ => parts.push(item.to_string()),
                }
            }
        }
        if parts.is_empty()
            && let Some(sc) = result.get("structuredContent")
        {
            parts.push(serde_json::to_string_pretty(sc).unwrap_or_default());
        }
        Ok((parts.join("\n"), is_error))
    }
}

async fn connect(name: &str, sc: &Value) -> anyhow::Result<(Conn, Vec<McpTool>)> {
    let conn = if let Some(url) = sc.get("url").and_then(|u| u.as_str()) {
        let headers = sc
            .get("headers")
            .and_then(|h| h.as_object())
            .map(|m| m.iter().map(|(k, v)| (k.clone(), v.as_str().unwrap_or("").to_string())).collect())
            .unwrap_or_default();
        Conn {
            transport: Transport::Http { url: url.to_string(), headers, session: Mutex::new(None), http: super::provider::client() },
            next: AtomicU64::new(1),
        }
    } else {
        let command = sc.get("command").and_then(|c| c.as_str()).ok_or_else(|| anyhow::anyhow!("command ya da url gerekli"))?;
        let args: Vec<String> = sc
            .get("args")
            .and_then(|a| a.as_array())
            .map(|a| a.iter().filter_map(|x| x.as_str().map(|s| s.to_string())).collect())
            .unwrap_or_default();
        let mut cmd = if cfg!(windows) {
            // npx, uvx gibi .cmd betikleri doğrudan başlatılamaz: cmd /c üzerinden
            let mut c = tokio::process::Command::new("cmd");
            c.arg("/c").arg(command).args(&args);
            c
        } else {
            let mut c = tokio::process::Command::new(command);
            c.args(&args);
            c
        };
        if let Some(env) = sc.get("env").and_then(|e| e.as_object()) {
            for (k, v) in env {
                cmd.env(k, v.as_str().unwrap_or(""));
            }
        }
        if let Some(cwd) = sc.get("cwd").and_then(|c| c.as_str()) {
            cmd.current_dir(cwd);
        }
        cmd.stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null()).kill_on_drop(true);
        #[cfg(windows)]
        cmd.creation_flags(0x0800_0000);
        let mut child = cmd.spawn().map_err(|e| anyhow::anyhow!("{command} başlatılamadı: {e}"))?;
        let stdin = child.stdin.take().ok_or_else(|| anyhow::anyhow!("stdin yok"))?;
        let stdout = child.stdout.take().ok_or_else(|| anyhow::anyhow!("stdout yok"))?;
        let pending: Arc<Mutex<HashMap<u64, oneshot::Sender<Value>>>> = Arc::default();
        let reader_pending = pending.clone();
        tokio::spawn(async move {
            let mut lines = BufReader::new(stdout).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                let Ok(v) = serde_json::from_str::<Value>(&line) else { continue };
                if let Some(id) = v.get("id").and_then(|x| x.as_u64())
                    && (v.get("result").is_some() || v.get("error").is_some())
                    && let Some(tx) = reader_pending.lock().await.remove(&id)
                {
                    let _ = tx.send(v);
                }
            }
            reader_pending.lock().await.clear();
        });
        Conn { transport: Transport::Stdio { stdin: Mutex::new(stdin), pending, _child: Mutex::new(child) }, next: AtomicU64::new(1) }
    };

    conn.request(
        "initialize",
        json!({ "protocolVersion": PROTOCOL, "capabilities": {}, "clientInfo": { "name": "open-crow", "version": env!("CARGO_PKG_VERSION") } }),
        Duration::from_secs(60),
    )
    .await?;
    conn.notify("notifications/initialized").await;

    let mut tools = Vec::new();
    let mut cursor: Option<String> = None;
    for _ in 0..20 {
        let params = match &cursor {
            Some(c) => json!({ "cursor": c }),
            None => json!({}),
        };
        let r = conn.request("tools/list", params, Duration::from_secs(30)).await?;
        if let Some(arr) = r.get("tools").and_then(|t| t.as_array()) {
            for t in arr {
                tools.push(McpTool {
                    server: name.to_string(),
                    name: t.get("name").and_then(|n| n.as_str()).unwrap_or("").to_string(),
                    description: t.get("description").and_then(|d| d.as_str()).unwrap_or("").to_string(),
                    schema: t.get("inputSchema").cloned().unwrap_or_else(|| json!({ "type": "object", "properties": {} })),
                });
            }
        }
        cursor = r.get("nextCursor").and_then(|c| c.as_str()).map(|s| s.to_string());
        if cursor.is_none() {
            break;
        }
    }
    tools.retain(|t| !t.name.is_empty());
    Ok((conn, tools))
}
