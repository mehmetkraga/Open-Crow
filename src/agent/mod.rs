//! Ajan döngüsü: model yanıtlar, araç çağırırsa kurallar ve onay uygulanır, araç çalışır,
//! sonuç modele geri verilir. Arayüzle olay kanalı üzerinden konuşur.

pub mod mcp;
pub mod permissions;
pub mod provider;
pub mod tools;
pub mod web;
pub mod workspace;

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use serde_json::{Value, json};
use tokio::sync::oneshot;

use crate::model::{Message, Mode, Role, Todo, ToolCall, ToolStatus, Usage};
use permissions::{Behavior, Rule};
use tools::Kind;

pub enum Approval {
    Once,
    Always,
    Deny,
}

pub enum AgentEvent {
    /// Model metninden yeni parça
    Text(String),
    /// Modelin düşünce akışından yeni parça
    Reasoning(String),
    /// Bir model adımı bitti
    Assistant(Message),
    ToolStart { call: ToolCall },
    Approval { call: ToolCall, reply: oneshot::Sender<Approval> },
    /// Komut çıktısı ya da alt ajan ilerlemesi
    ToolOutput { call_id: String, chunk: String },
    ToolResult(Message),
    Todos(Vec<Todo>),
    Notice(String),
    Error(String),
    Done,
}

#[derive(Clone)]
pub struct Emitter {
    tx: std::sync::mpsc::Sender<AgentEvent>,
    ctx: egui::Context,
}

impl Emitter {
    pub fn new(tx: std::sync::mpsc::Sender<AgentEvent>, ctx: egui::Context) -> Self {
        Self { tx, ctx }
    }
    pub fn send(&self, e: AgentEvent) {
        let _ = self.tx.send(e);
        self.ctx.request_repaint();
    }
}

#[derive(Clone)]
pub struct TurnConfig {
    pub base_url: String,
    pub api_key: String,
    pub model: String,
    pub ask_usage: bool,
    pub workspace: Option<PathBuf>,
    pub mode: Mode,
    pub rules: Arc<Mutex<Vec<Rule>>>,
    pub system_extra: String,
    pub max_steps: u32,
    pub command_timeout: u32,
    pub mcp: Arc<mcp::McpHub>,
}

pub fn system_prompt(cfg: &TurnConfig, subagent: bool) -> String {
    let today = chrono::Local::now().format("%Y-%m-%d").to_string();
    let os = if cfg!(windows) { "Windows (komutlar PowerShell)" } else if cfg!(target_os = "macos") { "macOS" } else { "Linux" };
    let mut p = vec![
        "Sen Open Crow'sun: kullanıcının bilgisayarındaki projelerde çalışan bir kodlama ajanısın.".to_string(),
        "Kısa, net ve somut yaz. Kod bloklarına dil etiketi koy. Varsayılan dil Türkçe; kullanıcı başka dilde yazarsa o dilde yanıt ver.".into(),
        format!("Bugün: {today}. İşletim sistemi: {os}."),
    ];
    match &cfg.workspace {
        None => p.push("Şu an çalışma klasörü seçili değil; dosya ve komut araçların yok. Gerekirse kullanıcıdan bir klasör seçmesini iste.".into()),
        Some(w) => {
            p.push(format!("Çalışma klasörün: {}", w.display()));
            p.push(
                [
                    "Bir dosya hakkında konuşmadan önce araçla oku; tahmin yürütme.",
                    "Değiştirmeden önce dosyayı oku. Mevcut dosyada edit_file ile küçük, odaklı değişiklik yap; write_file yeni dosya ya da tam yeniden yazım içindir.",
                    "Çok adımlı işlerde todo_write ile liste tut, ilerledikçe güncelle.",
                    "Geniş taramaları task aracıyla alt ajana devret.",
                    "Yolları çalışma klasörüne göre göreli yaz. Yıkıcı ya da belirsiz bir işlemde önce sor.",
                    "Araç hata verirse nedenini anla ve düzelt. Kullanıcı bir işlemi reddettiyse aynısını tekrar deneme.",
                    "Değişiklikten sonra mümkünse derleme ya da testle doğrula.",
                    "İş bitince ne yaptığını ve kalan riskleri kısaca özetle.",
                ]
                .join("\n"),
            );
        }
    }
    if cfg.mode == Mode::Plan && !subagent {
        p.push("Plan modundasın: dosya yazamaz, komut çalıştıramazsın. İncele ve adım adım bir plan sun; uygulama kullanıcı modu değiştirince yapılır.".into());
    }
    if subagent {
        p.push("Alt ajan olarak çalışıyorsun: yalnız okuma ve arama yap; sonunda ana ajana kısa, bilgi yoğun bir özet ver.".into());
    }
    if !cfg.system_extra.trim().is_empty() {
        p.push(cfg.system_extra.clone());
    }
    p.join("\n\n")
}

/// Kalıcı mesajı OpenAI biçimine çevirir.
pub fn to_api(m: &Message) -> Value {
    match m.role {
        Role::Tool => json!({ "role": "tool", "tool_call_id": m.tool_call_id.clone().unwrap_or_default(), "content": m.content }),
        Role::Assistant if !m.tool_calls.is_empty() => json!({
            "role": "assistant",
            "content": if m.content.is_empty() { Value::Null } else { Value::String(m.content.clone()) },
            "tool_calls": m.tool_calls.iter().map(|c| json!({ "id": c.id, "type": "function", "function": { "name": c.name, "arguments": c.arguments } })).collect::<Vec<_>>(),
        }),
        Role::Assistant => json!({ "role": "assistant", "content": m.content }),
        Role::System => json!({ "role": "system", "content": m.content }),
        Role::User => {
            let mut text = m.content.clone();
            for a in m.attachments.iter().filter(|a| a.kind == "file") {
                let lang = std::path::Path::new(&a.name).extension().and_then(|e| e.to_str()).unwrap_or("");
                text.push_str(&format!("\n\nEkli dosya: {}\n```{lang}\n{}\n```", a.path.clone().unwrap_or_else(|| a.name.clone()), a.data));
            }
            let images: Vec<&crate::model::Attachment> = m.attachments.iter().filter(|a| a.kind == "image").collect();
            if images.is_empty() {
                json!({ "role": "user", "content": text })
            } else {
                let mut parts = vec![json!({ "type": "text", "text": text })];
                for img in images {
                    parts.push(json!({ "type": "image_url", "image_url": { "url": img.data } }));
                }
                json!({ "role": "user", "content": parts })
            }
        }
    }
}

/// Oturum geçmişinden istek mesajlarını kurar; özet varsa eski kısım özetle değişir.
pub fn build_conversation(system: String, history: &[Message], summary: Option<&str>, summary_upto: usize) -> Vec<Value> {
    let mut conv = vec![json!({ "role": "system", "content": system })];
    let start = if summary.is_some() { summary_upto.min(history.len()) } else { 0 };
    if let Some(s) = summary {
        conv.push(json!({ "role": "user", "content": format!("Önceki konuşmanın özeti (bağlam için, yanıt verme):\n{s}") }));
        conv.push(json!({ "role": "assistant", "content": "Anlaşıldı, özetten devam ediyorum." }));
    }
    // Yarım kalan araç çağrılarını onar: her çağrının bir sonucu olmalı, yoksa sağlayıcı reddeder.
    let slice = &history[start..];
    let mut i = 0;
    while i < slice.len() {
        let m = &slice[i];
        if m.role == Role::Tool || m.role == Role::System {
            // Başıboş araç sonucu sağlayıcıyı bozar; System mesajları yalnız arayüz notudur
            i += 1;
            continue;
        }
        conv.push(to_api(m));
        if m.role == Role::Assistant && !m.tool_calls.is_empty() {
            let mut j = i + 1;
            let mut seen = Vec::new();
            while j < slice.len() && slice[j].role == Role::Tool {
                seen.push(slice[j].tool_call_id.clone().unwrap_or_default());
                conv.push(to_api(&slice[j]));
                j += 1;
            }
            for c in &m.tool_calls {
                if !seen.contains(&c.id) {
                    conv.push(json!({ "role": "tool", "tool_call_id": c.id, "content": "Bu çağrı yarıda kaldı." }));
                }
            }
            i = j;
            continue;
        }
        i += 1;
    }
    conv
}

/// Bir kullanıcı turunu çalıştırır. Model araç çağırmayı bırakana kadar sürer.
pub async fn run_turn(history: Vec<Message>, summary: Option<String>, summary_upto: usize, cfg: TurnConfig, emit: Emitter) {
    let http = provider::client();
    let system = system_prompt(&cfg, false);
    let conv = build_conversation(system, &history, summary.as_deref(), summary_upto);
    match run_loop(&http, conv, &cfg, &emit, false, cfg.max_steps).await {
        Ok(_) => {}
        Err(e) => emit.send(AgentEvent::Error(e.to_string())),
    }
    emit.send(AgentEvent::Done);
}

async fn run_loop(http: &reqwest::Client, mut conv: Vec<Value>, cfg: &TurnConfig, emit: &Emitter, subagent: bool, max_steps: u32) -> anyhow::Result<String> {
    let read_only = cfg.mode == Mode::Plan || subagent;
    let mcp_tools = if subagent { Vec::new() } else { cfg.mcp.tools() };
    let tool_specs = if cfg.workspace.is_some() { tools::specs(read_only, subagent, &mcp_tools) } else { Vec::new() };
    let mut last_text = String::new();

    for _step in 0..max_steps {
        let started = Instant::now();
        let result = provider::stream_chat(
            http,
            provider::ChatRequest {
                base_url: &cfg.base_url,
                api_key: &cfg.api_key,
                model: &cfg.model,
                messages: &conv,
                tools: &tool_specs,
                ask_usage: cfg.ask_usage,
            },
            |text, think| {
                if subagent {
                    return;
                }
                if !text.is_empty() {
                    emit.send(AgentEvent::Text(text.to_string()));
                }
                if !think.is_empty() {
                    emit.send(AgentEvent::Reasoning(think.to_string()));
                }
            },
            |notice| {
                if !subagent {
                    emit.send(AgentEvent::Notice(notice));
                }
            },
        )
        .await?;

        let mut assistant = Message::new(Role::Assistant, result.content.clone());
        assistant.reasoning = (!result.reasoning.trim().is_empty()).then(|| result.reasoning.clone());
        assistant.tool_calls = result.tool_calls.clone();
        assistant.model = Some(cfg.model.clone());
        assistant.usage = result.usage.clone().or_else(|| Some(Usage { prompt: 0, completion: 0 })).filter(|u| u.prompt + u.completion > 0);
        assistant.elapsed_ms = Some(started.elapsed().as_millis() as u64);
        if !result.content.trim().is_empty() {
            last_text = result.content.clone();
        }
        conv.push(to_api(&assistant));
        if !subagent {
            emit.send(AgentEvent::Assistant(assistant.clone()));
        }

        if result.tool_calls.is_empty() {
            if result.finish_reason.as_deref() == Some("length") && !subagent {
                emit.send(AgentEvent::Notice("Yanıt uzunluk sınırına takıldı. Devam etmesi için \"devam\" yazabilirsin.".into()));
            }
            return Ok(last_text);
        }

        for call in &result.tool_calls {
            let msg = run_call(http, call, cfg, emit, subagent).await;
            conv.push(to_api(&msg));
            if !subagent {
                emit.send(AgentEvent::ToolResult(msg));
            } else {
                emit.send(AgentEvent::ToolOutput {
                    call_id: String::new(),
                    chunk: format!("· {} {}\n", tools::label(&call.name), tools::summary(&call.name, &call.args())),
                });
            }
        }
    }
    anyhow::bail!("Adım sınırına ulaşıldı ({max_steps}). Devam etmesi için yeni bir mesaj gönder.")
}

async fn run_call(http: &reqwest::Client, call: &ToolCall, cfg: &TurnConfig, emit: &Emitter, subagent: bool) -> Message {
    let args: Value = match serde_json::from_str(if call.arguments.trim().is_empty() { "{}" } else { &call.arguments }) {
        Ok(v) => v,
        Err(_) => {
            if !subagent {
                emit.send(AgentEvent::ToolStart { call: call.clone() });
            }
            return Message::tool_result(call, "Hata: araç argümanları geçerli JSON değil. Yeniden dene.".into(), ToolStatus::Error, None);
        }
    };
    let kind = tools::kind_of(&call.name);
    let canonical = permissions::canonical(&call.name).to_string();
    let ruled = {
        let rules = cfg.rules.lock().map(|g| g.clone()).unwrap_or_default();
        if subagent { None } else { permissions::evaluate(&rules, &canonical, &args) }
    };
    let verdict = ruled.unwrap_or(if tools::needs_approval(&call.name, cfg.mode) && !subagent { Behavior::Ask } else { Behavior::Allow });

    if !subagent {
        emit.send(AgentEvent::ToolStart { call: call.clone() });
    }
    if verdict == Behavior::Deny {
        return Message::tool_result(call, "Bu işlem izin kurallarıyla engellendi. Başka bir yol dene ya da kullanıcıya sor.".into(), ToolStatus::Denied, None);
    }
    let read_only = cfg.mode == Mode::Plan || subagent;
    if read_only && matches!(kind, Kind::Write | Kind::Exec) {
        let text = if subagent {
            "Alt ajan dosya yazamaz ve komut çalıştıramaz. Bulduklarını özet olarak bırak."
        } else {
            "Plan modunda dosya yazma ve komut çalıştırma kapalı. Planı sun; kullanıcı modu değiştirince uygulanır."
        };
        return Message::tool_result(call, text.into(), ToolStatus::Denied, None);
    }
    if cfg.workspace.is_none() && !matches!(kind, Kind::Network | Kind::Mcp) {
        return Message::tool_result(call, "Çalışma klasörü seçili değil.".into(), ToolStatus::Error, None);
    }
    if verdict == Behavior::Ask {
        let (tx, rx) = oneshot::channel();
        emit.send(AgentEvent::Approval { call: call.clone(), reply: tx });
        match rx.await {
            Ok(Approval::Once) => {}
            Ok(Approval::Always) => {
                if let Some(rule) = permissions::allow_rule_for(&call.name, &args)
                    && let Ok(mut g) = cfg.rules.lock()
                {
                    g.push(rule);
                }
            }
            Ok(Approval::Deny) | Err(_) => {
                return Message::tool_result(
                    call,
                    "Kullanıcı bu işlemi reddetti. Aynısını tekrar deneme; başka bir yol öner ya da ne istediğini sor.".into(),
                    ToolStatus::Denied,
                    None,
                );
            }
        }
    }

    match kind {
        Kind::Delegate => {
            let prompt = args.get("prompt").and_then(|p| p.as_str()).unwrap_or("").to_string();
            if prompt.trim().is_empty() {
                return Message::tool_result(call, "Hata: \"prompt\" boş olamaz.".into(), ToolStatus::Error, None);
            }
            let sub_cfg = TurnConfig { mode: Mode::Plan, ..cfg.clone() };
            let conv = vec![json!({ "role": "system", "content": system_prompt(&sub_cfg, true) }), json!({ "role": "user", "content": prompt })];
            let sub_emit = SubEmitter::wrap(emit, &call.id);
            let res = Box::pin(run_loop(http, conv, &sub_cfg, &sub_emit, true, 16)).await;
            match res {
                Ok(text) if !text.trim().is_empty() => Message::tool_result(call, workspace::truncate(&text, 16_000), ToolStatus::Done, None),
                Ok(_) => Message::tool_result(call, "Alt ajan sonuç üretmedi.".into(), ToolStatus::Error, None),
                Err(e) => Message::tool_result(call, format!("Hata: {e}"), ToolStatus::Error, None),
            }
        }
        Kind::Mcp => match cfg.mcp.call(&call.name, args).await {
            Ok((text, is_err)) => Message::tool_result(
                call,
                workspace::truncate(if text.is_empty() { "(boş yanıt)" } else { &text }, 24_000),
                if is_err { ToolStatus::Error } else { ToolStatus::Done },
                None,
            ),
            Err(e) => Message::tool_result(call, format!("Hata: {e}"), ToolStatus::Error, None),
        },
        _ => {
            let root = cfg.workspace.clone().unwrap_or_default();
            let o = tools::execute(&call.name, &args, &root, cfg.command_timeout, emit, &call.id).await;
            Message::tool_result(call, workspace::truncate(&o.content, 30_000), o.status, o.checkpoint)
        }
    }
}

/// Alt ajanın olaylarını ana kartın çıktısına çevirir.
struct SubEmitter;

impl SubEmitter {
    fn wrap(parent: &Emitter, call_id: &str) -> Emitter {
        let (tx, rx) = std::sync::mpsc::channel::<AgentEvent>();
        let forward = parent.clone();
        let id = call_id.to_string();
        std::thread::spawn(move || {
            while let Ok(e) = rx.recv() {
                if let AgentEvent::ToolOutput { chunk, .. } = e {
                    forward.send(AgentEvent::ToolOutput { call_id: id.clone(), chunk });
                }
            }
        });
        Emitter { tx, ctx: parent.ctx.clone() }
    }
}

/// Konuşmayı özetler (bağlamı küçültmek için).
pub async fn summarize(base_url: String, api_key: String, model: String, history: Vec<Message>) -> anyhow::Result<String> {
    let http = provider::client();
    let mut transcript = String::new();
    for m in &history {
        let who = match m.role {
            Role::User => "Kullanıcı",
            Role::Assistant => "Asistan",
            Role::Tool => "Araç",
            Role::System => "Sistem",
        };
        let body = workspace::truncate(&m.content, 3000);
        transcript.push_str(&format!("[{who}] {body}\n"));
        for c in &m.tool_calls {
            transcript.push_str(&format!("[Araç çağrısı] {} {}\n", c.name, workspace::truncate(&c.arguments, 400)));
        }
    }
    let prompt = format!(
        "Aşağıdaki kodlama oturumunu, işe kaldığı yerden devam edilebilecek şekilde özetle. Şunları koru: kullanıcının amacı, verilen kararlar, değişen dosyalar ve nedenleri, açık kalan işler, önemli hata mesajları. Madde işaretli, yoğun ve Türkçe yaz.\n\n{}",
        workspace::truncate(&transcript, 120_000)
    );
    provider::complete(&http, &base_url, &api_key, &model, vec![json!({ "role": "user", "content": prompt })]).await
}

/// İlk mesajdan kısa bir başlık üretir (model gerekmez).
pub fn title_from(text: &str) -> String {
    let first = text.lines().find(|l| !l.trim().is_empty()).unwrap_or("").trim();
    let cleaned: String = first.chars().filter(|c| !c.is_control()).collect();
    let words: Vec<&str> = cleaned.split_whitespace().collect();
    let mut out = String::new();
    for w in words {
        if out.chars().count() + w.chars().count() > 44 {
            break;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(w);
    }
    if out.is_empty() {
        out = cleaned.chars().take(44).collect();
    }
    if out.is_empty() { "Yeni iz".into() } else { out }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dangling_calls_repaired() {
        let mut a = Message::new(Role::Assistant, "");
        a.tool_calls = vec![ToolCall { id: "c1".into(), name: "read_file".into(), arguments: "{}".into() }];
        let history = vec![Message::new(Role::User, "selam"), a];
        let conv = build_conversation("sys".into(), &history, None, 0);
        assert_eq!(conv.len(), 4);
        assert_eq!(conv[3]["role"], "tool");
        assert_eq!(conv[3]["tool_call_id"], "c1");
    }

    #[test]
    fn titles() {
        assert_eq!(title_from("  \nbu projede login sayfasını düzelt lütfen çok acil"), "bu projede login sayfasını düzelt lütfen çok");
    }
}
