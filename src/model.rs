//! Sohbet verisi: mesajlar, araç çağrıları, oturumlar. Diske JSON olarak yazılır.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    User,
    Assistant,
    Tool,
    System,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum ToolStatus {
    #[default]
    Running,
    Waiting,
    Done,
    Error,
    Denied,
    Cancelled,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct ToolCall {
    pub id: String,
    pub name: String,
    pub arguments: String,
}

impl ToolCall {
    pub fn args(&self) -> serde_json::Value {
        serde_json::from_str(&self.arguments).unwrap_or(serde_json::Value::Null)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Checkpoint {
    pub path: String,
    /// Değişiklikten önceki içerik; dosya yoksa None (geri alma dosyayı siler)
    pub before: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Default, PartialEq)]
pub struct Usage {
    pub prompt: u64,
    pub completion: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Attachment {
    pub name: String,
    /// "image" ya da "file"
    pub kind: String,
    /// Görsel için data URL, dosya için içerik
    pub data: String,
    #[serde(default)]
    pub path: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Message {
    pub id: String,
    pub role: Role,
    #[serde(default)]
    pub content: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tool_calls: Vec<ToolCall>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_status: Option<ToolStatus>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checkpoint: Option<Checkpoint>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attachments: Vec<Attachment>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usage: Option<Usage>,
    /// Yanıt süresi (ms)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub elapsed_ms: Option<u64>,
    pub ts: i64,
}

impl Message {
    pub fn new(role: Role, content: impl Into<String>) -> Self {
        Self {
            id: new_id(),
            role,
            content: content.into(),
            reasoning: None,
            tool_calls: Vec::new(),
            tool_call_id: None,
            tool_name: None,
            tool_status: None,
            checkpoint: None,
            attachments: Vec::new(),
            model: None,
            usage: None,
            elapsed_ms: None,
            ts: now_ms(),
        }
    }

    pub fn tool_result(call: &ToolCall, content: String, status: ToolStatus, checkpoint: Option<Checkpoint>) -> Self {
        let mut m = Self::new(Role::Tool, content);
        m.tool_call_id = Some(call.id.clone());
        m.tool_name = Some(call.name.clone());
        m.tool_status = Some(status);
        m.checkpoint = checkpoint;
        m
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    /// Yalnız okuma ve plan
    Plan,
    /// Yazma ve komutlar sorulur
    #[default]
    Ask,
    /// Düzenlemeler otomatik, komutlar sorulur
    Edits,
    /// Her şey otomatik
    Auto,
}

impl Mode {
    pub const ALL: [Mode; 4] = [Mode::Plan, Mode::Ask, Mode::Edits, Mode::Auto];

    pub fn label(self) -> &'static str {
        match self {
            Mode::Plan => "Plan",
            Mode::Ask => "Sor",
            Mode::Edits => "Düzenle",
            Mode::Auto => "Serbest",
        }
    }

    pub fn hint(self) -> &'static str {
        match self {
            Mode::Plan => "Yalnız okur ve plan sunar, hiçbir şeyi değiştirmez",
            Mode::Ask => "Her dosya değişikliğini ve komutu onayına sunar",
            Mode::Edits => "Düzenlemeleri kendisi yapar, komutları sorar",
            Mode::Auto => "Hiçbir şey sormaz; yalnız güvendiğin klasörde kullan",
        }
    }

    pub fn next(self) -> Mode {
        match self {
            Mode::Plan => Mode::Ask,
            Mode::Ask => Mode::Edits,
            Mode::Edits => Mode::Auto,
            Mode::Auto => Mode::Plan,
        }
    }

    pub fn parse(s: &str) -> Option<Mode> {
        match s.trim().to_lowercase().as_str() {
            "plan" => Some(Mode::Plan),
            "ask" | "sor" => Some(Mode::Ask),
            "edits" | "duzenle" | "düzenle" => Some(Mode::Edits),
            "auto" | "serbest" | "oto" => Some(Mode::Auto),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Todo {
    pub content: String,
    /// pending | in_progress | completed
    pub status: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Session {
    pub id: String,
    pub title: String,
    pub created: i64,
    pub updated: i64,
    #[serde(default)]
    pub workspace: Option<PathBuf>,
    #[serde(default)]
    pub messages: Vec<Message>,
    #[serde(default)]
    pub todos: Vec<Todo>,
    /// /ozet ile üretilen özet; varsa `summary_upto` öncesi mesajlar yerine gönderilir
    #[serde(default)]
    pub summary: Option<String>,
    #[serde(default)]
    pub summary_upto: usize,
    #[serde(default)]
    pub pinned: bool,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub provider: Option<String>,
}

impl Session {
    pub fn new(workspace: Option<PathBuf>) -> Self {
        let now = now_ms();
        Self {
            id: new_id(),
            title: "Yeni iz".into(),
            created: now,
            updated: now,
            workspace,
            messages: Vec::new(),
            todos: Vec::new(),
            summary: None,
            summary_upto: 0,
            pinned: false,
            model: None,
            provider: None,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.messages.is_empty()
    }

    /// Kullanıcı mesajı sayısı = tur sayısı.
    pub fn turn_count(&self) -> usize {
        self.messages.iter().filter(|m| m.role == Role::User).count()
    }

    /// Bir turdaki dosya değişiklikleri (aynı dosyanın ilk "before" değeri esas).
    pub fn changes_in_turn(&self, turn: usize) -> Vec<Checkpoint> {
        let mut t = 0;
        let mut out: Vec<Checkpoint> = Vec::new();
        for m in &self.messages {
            if m.role == Role::User {
                t += 1;
            }
            if t != turn || m.role != Role::Tool {
                continue;
            }
            if let Some(cp) = &m.checkpoint
                && !out.iter().any(|c| c.path == cp.path)
            {
                out.push(cp.clone());
            }
        }
        out
    }

    /// Tüm oturumdaki değişen dosyalar, ilk "before" değeriyle.
    pub fn all_changes(&self) -> Vec<(usize, Checkpoint)> {
        let mut t = 0;
        let mut out: Vec<(usize, Checkpoint)> = Vec::new();
        for m in &self.messages {
            if m.role == Role::User {
                t += 1;
            }
            if let Some(cp) = &m.checkpoint
                && !out.iter().any(|(_, c)| c.path == cp.path)
            {
                out.push((t, cp.clone()));
            }
        }
        out
    }

    /// Bağlam büyüklüğü tahmini (yaklaşık token).
    pub fn approx_tokens(&self) -> usize {
        let start = if self.summary.is_some() { self.summary_upto } else { 0 };
        let mut chars = self.summary.as_ref().map(|s| s.len()).unwrap_or(0);
        for m in self.messages.iter().skip(start) {
            chars += m.content.len();
            for c in &m.tool_calls {
                chars += c.arguments.len() + c.name.len();
            }
            for a in &m.attachments {
                chars += if a.kind == "image" { 3000 } else { a.data.len() };
            }
        }
        chars / 4 + 1800
    }
}

pub fn new_id() -> String {
    uuid::Uuid::new_v4().simple().to_string()[..12].to_string()
}

pub fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}
