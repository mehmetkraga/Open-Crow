//! Ayarlar ve kalıcı depolama. Anahtarlar işletim sisteminin kimlik deposunda tutulur
//! (Windows Kimlik Bilgisi Yöneticisi). Depo yoksa ayar dosyasına düşer.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::model::{Mode, Session};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Provider {
    pub id: String,
    pub name: String,
    pub base_url: String,
    #[serde(default)]
    pub models: Vec<String>,
    #[serde(default)]
    pub default_model: String,
    /// Bağlam penceresi (token). Göstergede kullanılır.
    #[serde(default = "default_ctx")]
    pub context_window: u32,
    /// Anahtar kimlik deposunda değilse burada durur
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fallback_key: Option<String>,
    /// Akışta kullanım bilgisini iste (desteklemeyen sağlayıcıda kendiliğinden kapanır)
    #[serde(default = "yes")]
    pub ask_usage: bool,
}

fn default_ctx() -> u32 {
    128_000
}
fn yes() -> bool {
    true
}

impl Provider {
    pub fn key(&self) -> String {
        if let Ok(entry) = keyring::Entry::new("open-crow", &self.id)
            && let Ok(secret) = entry.get_password()
        {
            return secret;
        }
        self.fallback_key.clone().unwrap_or_default()
    }

    /// Anahtarı kimlik deposuna yazar. Başarısız olursa ayar dosyasına düşer.
    pub fn set_key(&mut self, key: &str) {
        let key = key.trim();
        let stored = keyring::Entry::new("open-crow", &self.id).and_then(|e| {
            if key.is_empty() {
                let _ = e.delete_credential();
                Ok(())
            } else {
                e.set_password(key)
            }
        });
        match stored {
            Ok(()) => self.fallback_key = None,
            Err(_) => self.fallback_key = if key.is_empty() { None } else { Some(key.to_owned()) },
        }
    }

    pub fn delete_key(&self) {
        if let Ok(e) = keyring::Entry::new("open-crow", &self.id) {
            let _ = e.delete_credential();
        }
    }
}

/// Hazır sağlayıcı şablonları: ad, adres, önerilen bağlam.
pub const PRESETS: &[(&str, &str, u32)] = &[
    ("OpenAI", "https://api.openai.com/v1", 400_000),
    ("OpenRouter", "https://openrouter.ai/api/v1", 200_000),
    ("Anthropic", "https://api.anthropic.com/v1", 200_000),
    ("Google Gemini", "https://generativelanguage.googleapis.com/v1beta/openai", 1_000_000),
    ("DeepSeek", "https://api.deepseek.com/v1", 128_000),
    ("Groq", "https://api.groq.com/openai/v1", 128_000),
    ("Mistral", "https://api.mistral.ai/v1", 128_000),
    ("xAI", "https://api.x.ai/v1", 256_000),
    ("LM Studio", "http://localhost:1234/v1", 32_000),
    ("Ollama", "http://localhost:11434/v1", 32_000),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Motion {
    #[default]
    Full,
    Reduced,
    Off,
}

impl Motion {
    pub fn label(self) -> &'static str {
        match self {
            Motion::Full => "Tam",
            Motion::Reduced => "Azaltılmış",
            Motion::Off => "Kapalı",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Style {
    #[default]
    Normal,
    Concise,
    Explanatory,
}

impl Style {
    pub fn label(self) -> &'static str {
        match self {
            Style::Normal => "Dengeli",
            Style::Concise => "Kısa",
            Style::Explanatory => "Açıklayıcı",
        }
    }
    pub fn instruction(self) -> &'static str {
        match self {
            Style::Normal => "",
            Style::Concise => "Yanıt stili: olabildiğince kısa. Gereksiz açıklama yok; sonuç ve gerekli ayrıntı.",
            Style::Explanatory => {
                "Yanıt stili: açıklayıcı. Yaptığın seçimlerin nedenini ve öğrenilecek noktaları kısa notlarla anlat."
            }
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Settings {
    #[serde(default)]
    pub providers: Vec<Provider>,
    #[serde(default)]
    pub active_provider: Option<String>,
    #[serde(default)]
    pub active_model: Option<String>,
    #[serde(default)]
    pub mode: Mode,
    #[serde(default)]
    pub style: Style,
    #[serde(default)]
    pub motion: Motion,
    #[serde(default = "one")]
    pub ui_scale: f32,
    #[serde(default = "code_size")]
    pub code_size: f32,
    #[serde(default = "max_steps")]
    pub max_steps: u32,
    #[serde(default = "cmd_timeout")]
    pub command_timeout: u32,
    /// Genel izin kuralları ("Bash(npm test)" gibi)
    #[serde(default)]
    pub allow: Vec<String>,
    #[serde(default)]
    pub ask: Vec<String>,
    #[serde(default)]
    pub deny: Vec<String>,
    /// Genel MCP yapılandırması (mcpServers JSON metni)
    #[serde(default = "mcp_default")]
    pub mcp_json: String,
    #[serde(default)]
    pub recent_workspaces: Vec<PathBuf>,
    #[serde(default = "yes")]
    pub show_rail: bool,
    #[serde(default = "yes")]
    pub show_desk: bool,
    #[serde(default = "rail_w")]
    pub rail_width: f32,
    #[serde(default = "desk_w")]
    pub desk_width: f32,
    #[serde(default)]
    pub custom_instructions: String,
    #[serde(default = "yes")]
    pub murmuration: bool,
}

fn one() -> f32 {
    1.0
}
fn code_size() -> f32 {
    12.5
}
fn max_steps() -> u32 {
    40
}
fn cmd_timeout() -> u32 {
    180
}
fn rail_w() -> f32 {
    252.0
}
fn desk_w() -> f32 {
    430.0
}
fn mcp_default() -> String {
    "{\n  \"mcpServers\": {}\n}".into()
}

impl Default for Settings {
    fn default() -> Self {
        serde_json::from_str("{}").expect("varsayılan ayarlar")
    }
}

impl Settings {
    pub fn provider(&self) -> Option<&Provider> {
        let id = self.active_provider.as_ref()?;
        self.providers.iter().find(|p| &p.id == id).or(self.providers.first())
    }

    pub fn model(&self) -> String {
        if let Some(m) = &self.active_model
            && !m.is_empty()
        {
            return m.clone();
        }
        self.provider().map(|p| p.default_model.clone()).unwrap_or_default()
    }

    pub fn is_ready(&self) -> bool {
        self.provider().map(|p| !p.base_url.trim().is_empty()).unwrap_or(false) && !self.model().is_empty()
    }

    pub fn remember_workspace(&mut self, path: &Path) {
        self.recent_workspaces.retain(|p| p != path);
        self.recent_workspaces.insert(0, path.to_path_buf());
        self.recent_workspaces.truncate(8);
    }
}

// ── Diskte yerler ──────────────────────────────────────────────────────────

/// Veri klasörü. `OPENCROW_DATA` ortam değişkeni verilirse orası kullanılır (taşınabilir kurulum, deneme).
pub fn data_dir() -> PathBuf {
    let dir = std::env::var_os("OPENCROW_DATA").map(PathBuf::from).filter(|p| !p.as_os_str().is_empty()).unwrap_or_else(|| {
        directories::ProjectDirs::from("org", "OpenCrow", "OpenCrow").map(|d| d.data_dir().to_path_buf()).unwrap_or_else(|| PathBuf::from(".opencrow-data"))
    });
    let _ = std::fs::create_dir_all(dir.join("sessions"));
    dir
}

fn settings_path() -> PathBuf {
    data_dir().join("settings.json")
}

pub fn load_settings() -> Settings {
    std::fs::read_to_string(settings_path())
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn save_settings(s: &Settings) {
    write_atomic(&settings_path(), &serde_json::to_string_pretty(s).unwrap_or_default());
}

pub fn load_sessions() -> Vec<Session> {
    let mut out = Vec::new();
    if let Ok(rd) = std::fs::read_dir(data_dir().join("sessions")) {
        for e in rd.flatten() {
            if e.path().extension().and_then(|x| x.to_str()) != Some("json") {
                continue;
            }
            if let Ok(text) = std::fs::read_to_string(e.path())
                && let Ok(s) = serde_json::from_str::<Session>(&text)
            {
                out.push(s);
            }
        }
    }
    out.sort_by(|a, b| b.updated.cmp(&a.updated));
    out
}

pub fn save_session(s: &Session) {
    if s.messages.is_empty() {
        return;
    }
    let path = data_dir().join("sessions").join(format!("{}.json", s.id));
    write_atomic(&path, &serde_json::to_string(s).unwrap_or_default());
}

pub fn delete_session(id: &str) {
    let _ = std::fs::remove_file(data_dir().join("sessions").join(format!("{id}.json")));
}

/// Önce geçici dosyaya yazar, sonra yerine taşır: yarım yazılmış dosya kalmaz.
pub fn write_atomic(path: &Path, text: &str) {
    let tmp = path.with_extension("tmp");
    if std::fs::write(&tmp, text).is_ok() {
        let _ = std::fs::rename(&tmp, path);
    }
}
