//! Ajan araçları: tanımlar, onay politikası ve yürütücü.

use std::path::Path;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, BufReader};

use super::workspace::{relative, resolve, truncate};
use super::{AgentEvent, Emitter};
use crate::model::{Checkpoint, Mode, Todo, ToolStatus};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Read,
    Write,
    Exec,
    Network,
    Delegate,
    Mcp,
}

pub fn kind_of(name: &str) -> Kind {
    match name {
        "list_dir" | "read_file" | "grep" | "glob" | "todo_write" => Kind::Read,
        "write_file" | "edit_file" | "delete_file" => Kind::Write,
        "run_command" => Kind::Exec,
        "web_fetch" | "web_search" => Kind::Network,
        "task" => Kind::Delegate,
        n if n.starts_with("mcp__") => Kind::Mcp,
        _ => Kind::Read,
    }
}

/// Moda göre onay gerekir mi. Plan modunda yazma ve komut hiç çalışmaz (engel, onay değil).
pub fn needs_approval(name: &str, mode: Mode) -> bool {
    match kind_of(name) {
        Kind::Read | Kind::Network | Kind::Delegate => false,
        Kind::Write => matches!(mode, Mode::Ask),
        Kind::Exec => matches!(mode, Mode::Ask | Mode::Edits),
        Kind::Mcp => !matches!(mode, Mode::Auto),
    }
}

pub fn specs(read_only: bool, subagent: bool, mcp: &[super::mcp::McpTool]) -> Vec<Value> {
    let mut out = Vec::new();
    let mut add = |name: &str, desc: &str, params: Value| {
        out.push(json!({ "type": "function", "function": { "name": name, "description": desc, "parameters": params } }));
    };
    add(
        "list_dir",
        "Bir klasörün doğrudan içeriğini listeler. Yol boşsa çalışma klasörünün kökünü listeler.",
        json!({ "type": "object", "properties": { "path": { "type": "string", "description": "Çalışma klasörüne göre göreli yol" } } }),
    );
    add(
        "read_file",
        "Bir dosyayı satır numaralarıyla okur. Büyük dosyalarda start_line ve end_line ile aralık ver.",
        json!({ "type": "object", "properties": {
            "path": { "type": "string" },
            "start_line": { "type": "integer", "description": "1 tabanlı başlangıç" },
            "end_line": { "type": "integer", "description": "1 tabanlı bitiş (dahil)" }
        }, "required": ["path"] }),
    );
    if !read_only {
        add(
            "write_file",
            "Bir dosyayı tamamen yazar; yoksa oluşturur. Mevcut dosyada küçük değişiklik için edit_file kullan.",
            json!({ "type": "object", "properties": { "path": { "type": "string" }, "content": { "type": "string" } }, "required": ["path", "content"] }),
        );
        add(
            "edit_file",
            "Dosyada birebir eşleşen metni yenisiyle değiştirir. old_string dosyada tek kez geçmeli; benzersiz olması için çevre satırları ekle. Hepsini değiştirmek için replace_all.",
            json!({ "type": "object", "properties": {
                "path": { "type": "string" },
                "old_string": { "type": "string" },
                "new_string": { "type": "string" },
                "replace_all": { "type": "boolean" }
            }, "required": ["path", "old_string", "new_string"] }),
        );
        add(
            "delete_file",
            "Bir dosyayı siler. Geri alma ile geri getirilebilir.",
            json!({ "type": "object", "properties": { "path": { "type": "string" } }, "required": ["path"] }),
        );
        add(
            "run_command",
            if cfg!(windows) {
                "Çalışma klasöründe PowerShell komutu çalıştırır. Çıktı ve çıkış kodu döner. Uzun süren sunucuları başlatma; testler, derleme ve git için kullan."
            } else {
                "Çalışma klasöründe kabuk (sh) komutu çalıştırır. Çıktı ve çıkış kodu döner."
            },
            json!({ "type": "object", "properties": {
                "command": { "type": "string" },
                "timeout_sec": { "type": "integer", "description": "En çok bekleme süresi (varsayılan ayarlardaki değer)" }
            }, "required": ["command"] }),
        );
    }
    add(
        "grep",
        "Çalışma klasöründe düzenli ifade arar (.gitignore'a uyar). Dosya:satır: metin döner.",
        json!({ "type": "object", "properties": {
            "pattern": { "type": "string" },
            "glob": { "type": "string", "description": "Dosya süzgeci, örn. **/*.rs" },
            "ignore_case": { "type": "boolean" }
        }, "required": ["pattern"] }),
    );
    add(
        "glob",
        "Glob deseniyle dosya yollarını bulur, örn. src/**/*.tsx.",
        json!({ "type": "object", "properties": { "pattern": { "type": "string" } }, "required": ["pattern"] }),
    );
    add(
        "web_fetch",
        "Bir web sayfasını indirip düz metin döndürür. Belgeler ve referanslar için.",
        json!({ "type": "object", "properties": { "url": { "type": "string" } }, "required": ["url"] }),
    );
    add(
        "web_search",
        "İnternette arar; başlık, bağlantı ve özet listesi döner.",
        json!({ "type": "object", "properties": { "query": { "type": "string" } }, "required": ["query"] }),
    );
    add(
        "todo_write",
        "Çok adımlı işlerde yapılacaklar listesini günceller. Her seferinde tüm listeyi gönder. Aynı anda tek madde in_progress olsun.",
        json!({ "type": "object", "properties": { "todos": { "type": "array", "items": { "type": "object", "properties": {
            "content": { "type": "string" },
            "status": { "type": "string", "enum": ["pending", "in_progress", "completed"] }
        }, "required": ["content", "status"] } } }, "required": ["todos"] }),
    );
    if !subagent {
        add(
            "task",
            "Bağımsız bir araştırma işini salt okunur alt ajana devreder; sonuç özet olarak döner. Ana sohbeti şişirecek geniş taramalar için.",
            json!({ "type": "object", "properties": {
                "description": { "type": "string", "description": "3-5 kelimelik başlık" },
                "prompt": { "type": "string", "description": "Alt ajanın yapacağı işin tam tarifi" }
            }, "required": ["description", "prompt"] }),
        );
    }
    if !subagent {
        for t in mcp {
            out.push(json!({ "type": "function", "function": {
                "name": t.exposed_name(),
                "description": format!("[MCP · {}] {}", t.server, t.description),
                "parameters": t.schema,
            }}));
        }
    }
    out
}

/// Kartta ve onayda gösterilen kısa özet.
pub fn summary(name: &str, args: &Value) -> String {
    let s = |k: &str| args.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string();
    match name {
        "run_command" => s("command"),
        "grep" => {
            let g = s("glob");
            if g.is_empty() { s("pattern") } else { format!("{}  ·  {g}", s("pattern")) }
        }
        "glob" => s("pattern"),
        "web_fetch" => s("url"),
        "web_search" => s("query"),
        "list_dir" => {
            let p = s("path");
            if p.is_empty() { ".".into() } else { p }
        }
        "todo_write" => args.get("todos").and_then(|t| t.as_array()).map(|a| format!("{} madde", a.len())).unwrap_or_default(),
        "task" => s("description"),
        "read_file" => {
            let p = s("path");
            match (args.get("start_line").and_then(|v| v.as_u64()), args.get("end_line").and_then(|v| v.as_u64())) {
                (Some(a), Some(b)) => format!("{p}  ·  {a}-{b}"),
                (Some(a), None) => format!("{p}  ·  {a}-"),
                _ => p,
            }
        }
        n if n.starts_with("mcp__") => {
            let compact = args.to_string();
            if compact.len() > 120 { format!("{}…", &compact[..compact.floor_char_boundary(120)]) } else { compact }
        }
        _ => s("path"),
    }
}

/// İnsan dilinde araç adı.
pub fn label(name: &str) -> String {
    match name {
        "list_dir" => "Klasör".into(),
        "read_file" => "Okuma".into(),
        "write_file" => "Yazma".into(),
        "edit_file" => "Düzenleme".into(),
        "delete_file" => "Silme".into(),
        "run_command" => "Komut".into(),
        "grep" => "Arama".into(),
        "glob" => "Dosya bulma".into(),
        "web_fetch" => "Sayfa".into(),
        "web_search" => "Web araması".into(),
        "todo_write" => "Görevler".into(),
        "task" => "Alt ajan".into(),
        n if n.starts_with("mcp__") => {
            let rest = &n[5..];
            match rest.split_once("__") {
                Some((srv, tool)) => format!("{srv} · {tool}"),
                None => rest.to_string(),
            }
        }
        other => other.to_string(),
    }
}

pub struct Outcome {
    pub content: String,
    pub status: ToolStatus,
    pub checkpoint: Option<Checkpoint>,
}

impl Outcome {
    fn ok(content: String) -> Self {
        Self { content, status: ToolStatus::Done, checkpoint: None }
    }
}

fn arg_str<'a>(args: &'a Value, key: &str) -> anyhow::Result<&'a str> {
    args.get(key).and_then(|v| v.as_str()).ok_or_else(|| anyhow::anyhow!("\"{key}\" metin olmalı."))
}

fn read_text(path: &Path) -> anyhow::Result<String> {
    let bytes = std::fs::read(path).map_err(|e| anyhow::anyhow!("{} okunamadı: {e}", path.display()))?;
    if bytes.len() > 8 * 1024 * 1024 {
        anyhow::bail!("Dosya çok büyük ({} MB). Aralık vererek okuyamayacak kadar büyük; grep kullan.", bytes.len() / 1024 / 1024);
    }
    if bytes.iter().take(8000).any(|b| *b == 0) {
        anyhow::bail!("İkili (binary) dosya; metin olarak okunamaz.");
    }
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

fn write_text(path: &Path, content: &str) -> anyhow::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, content).map_err(|e| anyhow::anyhow!("{} yazılamadı: {e}", path.display()))
}

/// Satır sonu biçimini korur: dosya CRLF ise yeni metin de CRLF olur.
fn match_line_endings(original: &str, text: &str) -> String {
    if original.contains("\r\n") && !text.contains("\r\n") { text.replace('\n', "\r\n") } else { text.to_string() }
}

pub async fn execute(name: &str, args: &Value, root: &Path, timeout_default: u32, emit: &Emitter, call_id: &str) -> Outcome {
    match run(name, args, root, timeout_default, emit, call_id).await {
        Ok(o) => o,
        Err(e) => Outcome { content: format!("Hata: {e}"), status: ToolStatus::Error, checkpoint: None },
    }
}

async fn run(name: &str, args: &Value, root: &Path, timeout_default: u32, emit: &Emitter, call_id: &str) -> anyhow::Result<Outcome> {
    match name {
        "list_dir" => {
            let dir = resolve(root, args.get("path").and_then(|v| v.as_str()).unwrap_or("."))?;
            let mut items: Vec<(bool, String, u64)> = std::fs::read_dir(&dir)
                .map_err(|e| anyhow::anyhow!("{} açılamadı: {e}", relative(root, &dir)))?
                .flatten()
                .map(|e| {
                    let md = e.metadata().ok();
                    (md.as_ref().map(|m| m.is_dir()).unwrap_or(false), e.file_name().to_string_lossy().to_string(), md.map(|m| m.len()).unwrap_or(0))
                })
                .collect();
            items.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.to_lowercase().cmp(&b.1.to_lowercase())));
            let total = items.len();
            let lines: Vec<String> = items
                .into_iter()
                .take(400)
                .map(|(d, n, size)| if d { format!("{n}/") } else { format!("{n}  ({})", human_size(size)) })
                .collect();
            let mut out = if lines.is_empty() { "(boş klasör)".to_string() } else { lines.join("\n") };
            if total > 400 {
                out.push_str(&format!("\n… ve {} öğe daha", total - 400));
            }
            Ok(Outcome::ok(out))
        }
        "read_file" => {
            let file = resolve(root, arg_str(args, "path")?)?;
            let text = read_text(&file)?;
            let lines: Vec<&str> = text.lines().collect();
            let n = lines.len().max(1);
            let start = args.get("start_line").and_then(|v| v.as_u64()).unwrap_or(1).max(1) as usize;
            let end = args.get("end_line").and_then(|v| v.as_u64()).map(|e| e as usize).unwrap_or(start + 1999).min(n).max(start);
            let body: String = lines
                .iter()
                .enumerate()
                .skip(start - 1)
                .take(end + 1 - start)
                .map(|(i, l)| {
                    let l = if l.len() > 2000 { &l[..l.floor_char_boundary(2000)] } else { l };
                    format!("{:>5}\t{l}\n", i + 1)
                })
                .collect();
            let more = if end < lines.len() { format!("\n… dosyada {} satır daha var (end_line ile devam et)", lines.len() - end) } else { String::new() };
            Ok(Outcome::ok(format!("{} ({} satır, {start}-{end})\n{body}{more}", relative(root, &file), lines.len())))
        }
        "write_file" => {
            let file = resolve(root, arg_str(args, "path")?)?;
            let content = arg_str(args, "content")?;
            let before = std::fs::read_to_string(&file).ok();
            let final_text = match &before {
                Some(b) => match_line_endings(b, content),
                None => content.to_string(),
            };
            write_text(&file, &final_text)?;
            let rel = relative(root, &file);
            let verb = if before.is_some() { "Yeniden yazıldı" } else { "Oluşturuldu" };
            Ok(Outcome {
                content: format!("{verb}: {rel} ({} satır)", content.lines().count()),
                status: ToolStatus::Done,
                checkpoint: Some(Checkpoint { path: file.to_string_lossy().to_string(), before }),
            })
        }
        "edit_file" => {
            let file = resolve(root, arg_str(args, "path")?)?;
            let old = arg_str(args, "old_string")?;
            let new = arg_str(args, "new_string")?;
            if old.is_empty() {
                anyhow::bail!("old_string boş olamaz. Yeni dosya için write_file kullan.");
            }
            if old == new {
                anyhow::bail!("old_string ve new_string aynı.");
            }
            let original = read_text(&file)?;
            let crlf = original.contains("\r\n");
            // Model çoğu zaman LF gönderir; dosya CRLF ise karşılaştırmayı LF üzerinden yap.
            let work = if crlf { original.replace("\r\n", "\n") } else { original.clone() };
            let old_n = old.replace("\r\n", "\n");
            let new_n = new.replace("\r\n", "\n");
            let count = work.matches(&old_n).count();
            if count == 0 {
                anyhow::bail!("old_string dosyada bulunamadı. Dosyayı yeniden oku ve metni boşluklarıyla birebir kopyala.");
            }
            let all = args.get("replace_all").and_then(|v| v.as_bool()).unwrap_or(false);
            if count > 1 && !all {
                anyhow::bail!("old_string dosyada {count} kez geçiyor. Daha fazla çevre satırı ekle ya da replace_all kullan.");
            }
            let updated = if all { work.replace(&old_n, &new_n) } else { work.replacen(&old_n, &new_n, 1) };
            let updated = if crlf { updated.replace('\n', "\r\n") } else { updated };
            write_text(&file, &updated)?;
            Ok(Outcome {
                content: format!("Düzenlendi: {} ({} değişiklik)", relative(root, &file), if all { count } else { 1 }),
                status: ToolStatus::Done,
                checkpoint: Some(Checkpoint { path: file.to_string_lossy().to_string(), before: Some(original) }),
            })
        }
        "delete_file" => {
            let file = resolve(root, arg_str(args, "path")?)?;
            if file.is_dir() {
                anyhow::bail!("Klasörler silinemez; yalnız dosya.");
            }
            let before = read_text(&file)?;
            std::fs::remove_file(&file)?;
            Ok(Outcome {
                content: format!("Silindi: {}", relative(root, &file)),
                status: ToolStatus::Done,
                checkpoint: Some(Checkpoint { path: file.to_string_lossy().to_string(), before: Some(before) }),
            })
        }
        "grep" => {
            let pattern = arg_str(args, "pattern")?;
            let ic = args.get("ignore_case").and_then(|v| v.as_bool()).unwrap_or(false);
            let re = regex::RegexBuilder::new(pattern).case_insensitive(ic).size_limit(4 << 20).build().map_err(|e| anyhow::anyhow!("Geçersiz düzenli ifade: {e}"))?;
            let filter = args.get("glob").and_then(|v| v.as_str()).filter(|s| !s.is_empty()).map(|g| globset::Glob::new(g).map(|g| g.compile_matcher())).transpose()?;
            let root_owned = root.to_path_buf();
            let (lines, truncated) = tokio::task::spawn_blocking(move || {
                let mut out = Vec::new();
                let mut truncated = false;
                for entry in ignore::WalkBuilder::new(&root_owned).hidden(false).filter_entry(|e| e.file_name() != ".git").build().flatten() {
                    if !entry.file_type().map(|t| t.is_file()).unwrap_or(false) {
                        continue;
                    }
                    let rel = relative(&root_owned, entry.path());
                    if let Some(m) = &filter
                        && !m.is_match(&rel)
                        && !m.is_match(entry.file_name())
                    {
                        continue;
                    }
                    if entry.metadata().map(|m| m.len() > 2_000_000).unwrap_or(true) {
                        continue;
                    }
                    let Ok(bytes) = std::fs::read(entry.path()) else { continue };
                    if bytes.iter().take(4000).any(|b| *b == 0) {
                        continue;
                    }
                    let text = String::from_utf8_lossy(&bytes);
                    for (i, line) in text.lines().enumerate() {
                        if re.is_match(line) {
                            let shown = if line.len() > 240 { format!("{}…", &line[..line.floor_char_boundary(240)]) } else { line.to_string() };
                            out.push(format!("{rel}:{}: {}", i + 1, shown.trim_end()));
                            if out.len() >= 150 {
                                truncated = true;
                                return (out, truncated);
                            }
                        }
                    }
                }
                (out, truncated)
            })
            .await?;
            if lines.is_empty() {
                return Ok(Outcome::ok("Eşleşme yok.".into()));
            }
            let mut out = lines.join("\n");
            if truncated {
                out.push_str("\n… (ilk 150 eşleşme; aramayı daralt)");
            }
            Ok(Outcome::ok(out))
        }
        "glob" => {
            let pattern = arg_str(args, "pattern")?.to_string();
            let m = globset::GlobBuilder::new(&pattern).literal_separator(true).build().map_err(|e| anyhow::anyhow!("Geçersiz desen: {e}"))?.compile_matcher();
            let loose = globset::Glob::new(&format!("**/{pattern}")).ok().map(|g| g.compile_matcher());
            let root_owned = root.to_path_buf();
            let mut files: Vec<String> = tokio::task::spawn_blocking(move || {
                let mut out = Vec::new();
                for entry in ignore::WalkBuilder::new(&root_owned).hidden(false).filter_entry(|e| e.file_name() != ".git").build().flatten() {
                    if !entry.file_type().map(|t| t.is_file()).unwrap_or(false) {
                        continue;
                    }
                    let rel = relative(&root_owned, entry.path());
                    let hit = m.is_match(&rel) || (!pattern.contains('/') && loose.as_ref().map(|l| l.is_match(&rel)).unwrap_or(false));
                    if hit {
                        out.push(rel);
                        if out.len() > 500 {
                            break;
                        }
                    }
                }
                out
            })
            .await?;
            files.sort();
            if files.is_empty() {
                return Ok(Outcome::ok("Eşleşen dosya yok.".into()));
            }
            let more = files.len() > 300;
            files.truncate(300);
            let mut out = files.join("\n");
            if more {
                out.push_str("\n… (liste kırpıldı)");
            }
            Ok(Outcome::ok(out))
        }
        "run_command" => {
            let command = arg_str(args, "command")?.to_string();
            let limit = args.get("timeout_sec").and_then(|v| v.as_u64()).unwrap_or(timeout_default as u64).clamp(5, 3600);
            run_command(&command, root, Duration::from_secs(limit), emit, call_id).await
        }
        "web_fetch" => {
            let url = arg_str(args, "url")?;
            Ok(Outcome::ok(super::web::fetch(url, 24_000).await?))
        }
        "web_search" => {
            let q = arg_str(args, "query")?;
            let hits = super::web::search(q, 8).await?;
            if hits.is_empty() {
                return Ok(Outcome::ok("Sonuç bulunamadı.".into()));
            }
            Ok(Outcome::ok(
                hits.iter().enumerate().map(|(i, h)| format!("{}. {}\n   {}\n   {}", i + 1, h.title, h.url, h.snippet)).collect::<Vec<_>>().join("\n"),
            ))
        }
        "todo_write" => {
            let todos = parse_todos(args)?;
            emit.send(AgentEvent::Todos(todos.clone()));
            let done = todos.iter().filter(|t| t.status == "completed").count();
            let list = todos
                .iter()
                .map(|t| {
                    let mark = match t.status.as_str() {
                        "completed" => "[x]",
                        "in_progress" => "[~]",
                        _ => "[ ]",
                    };
                    format!("{mark} {}", t.content)
                })
                .collect::<Vec<_>>()
                .join("\n");
            Ok(Outcome::ok(format!("Görevler ({done}/{}):\n{list}", todos.len())))
        }
        other => anyhow::bail!("Bilinmeyen araç: {other}"),
    }
}

pub fn parse_todos(args: &Value) -> anyhow::Result<Vec<Todo>> {
    let arr = args.get("todos").and_then(|t| t.as_array()).ok_or_else(|| anyhow::anyhow!("\"todos\" bir liste olmalı."))?;
    arr.iter()
        .enumerate()
        .map(|(i, t)| {
            let content = t.get("content").and_then(|c| c.as_str()).unwrap_or("").trim().to_string();
            if content.is_empty() {
                anyhow::bail!("todos[{i}].content boş olamaz.");
            }
            let status = t.get("status").and_then(|s| s.as_str()).unwrap_or("pending");
            let status = if matches!(status, "pending" | "in_progress" | "completed") { status } else { "pending" };
            Ok(Todo { content, status: status.to_string() })
        })
        .collect()
}

pub fn human_size(n: u64) -> String {
    match n {
        0..1024 => format!("{n} B"),
        1024..1_048_576 => format!("{:.1} KB", n as f64 / 1024.0),
        _ => format!("{:.1} MB", n as f64 / 1_048_576.0),
    }
}

/// Komutu çalıştırır; çıktıyı satır satır arayüze akıtır, süre dolarsa süreci öldürür.
async fn run_command(command: &str, root: &Path, limit: Duration, emit: &Emitter, call_id: &str) -> anyhow::Result<Outcome> {
    let mut cmd = shell_command(command);
    cmd.current_dir(root)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true)
        .env("NO_COLOR", "1")
        .env("TERM", "dumb");
    let started = Instant::now();
    let mut child = cmd.spawn().map_err(|e| anyhow::anyhow!("Komut başlatılamadı: {e}"))?;
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();

    let out_emit = emit.clone();
    let out_id = call_id.to_string();
    let out_task = tokio::spawn(async move {
        let mut acc = String::new();
        if let Some(s) = stdout {
            let mut lines = BufReader::new(s).lines();
            while let Ok(Some(l)) = lines.next_line().await {
                out_emit.send(AgentEvent::ToolOutput { call_id: out_id.clone(), chunk: format!("{l}\n") });
                if acc.len() < 400_000 {
                    acc.push_str(&l);
                    acc.push('\n');
                }
            }
        }
        acc
    });
    let err_emit = emit.clone();
    let err_id = call_id.to_string();
    let err_task = tokio::spawn(async move {
        let mut acc = String::new();
        if let Some(s) = stderr {
            let mut lines = BufReader::new(s).lines();
            while let Ok(Some(l)) = lines.next_line().await {
                err_emit.send(AgentEvent::ToolOutput { call_id: err_id.clone(), chunk: format!("{l}\n") });
                if acc.len() < 200_000 {
                    acc.push_str(&l);
                    acc.push('\n');
                }
            }
        }
        acc
    });

    let (code, timed_out) = match tokio::time::timeout(limit, child.wait()).await {
        Ok(Ok(status)) => (status.code().unwrap_or(-1), false),
        Ok(Err(e)) => anyhow::bail!("Komut beklenirken hata: {e}"),
        Err(_) => {
            let _ = child.kill().await;
            (-1, true)
        }
    };
    let stdout = out_task.await.unwrap_or_default();
    let stderr = err_task.await.unwrap_or_default();
    let secs = started.elapsed().as_secs_f32();
    let mut parts = vec![if timed_out {
        format!("Süre doldu ({} sn), süreç durduruldu.", limit.as_secs())
    } else {
        format!("çıkış kodu: {code} · {secs:.1} sn")
    }];
    if !stdout.trim().is_empty() {
        parts.push(format!("stdout:\n{}", truncate(stdout.trim_end(), 12_000)));
    }
    if !stderr.trim().is_empty() {
        parts.push(format!("stderr:\n{}", truncate(stderr.trim_end(), 6_000)));
    }
    Ok(Outcome { content: parts.join("\n"), status: if code == 0 { ToolStatus::Done } else { ToolStatus::Error }, checkpoint: None })
}

pub fn shell_command(command: &str) -> tokio::process::Command {
    #[cfg(windows)]
    {
        let exe = if which("pwsh.exe") { "pwsh.exe" } else { "powershell.exe" };
        let mut c = tokio::process::Command::new(exe);
        let prefixed = format!("[Console]::OutputEncoding=[System.Text.Encoding]::UTF8; $OutputEncoding=[System.Text.Encoding]::UTF8; $ProgressPreference='SilentlyContinue'; {command}");
        c.args(["-NoLogo", "-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", &prefixed]);
        c.creation_flags(0x0800_0000);
        c
    }
    #[cfg(not(windows))]
    {
        let mut c = tokio::process::Command::new("sh");
        c.args(["-lc", command]);
        c
    }
}

#[cfg(windows)]
fn which(exe: &str) -> bool {
    static FOUND: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *FOUND.get_or_init(|| {
        std::env::var_os("PATH").map(|p| std::env::split_paths(&p).any(|d| d.join(exe).is_file())).unwrap_or(false)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn approval_matrix() {
        assert!(!needs_approval("read_file", Mode::Ask));
        assert!(needs_approval("edit_file", Mode::Ask));
        assert!(!needs_approval("edit_file", Mode::Edits));
        assert!(needs_approval("run_command", Mode::Edits));
        assert!(!needs_approval("run_command", Mode::Auto));
        assert!(needs_approval("mcp__gh__issues", Mode::Edits));
    }

    #[test]
    fn crlf_kept() {
        assert_eq!(match_line_endings("a\r\nb", "x\ny"), "x\r\ny");
        assert_eq!(match_line_endings("a\nb", "x\ny"), "x\ny");
    }
}
