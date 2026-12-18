use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AppView {
    Chat,
    Models,
    Server,
    Backend,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ThemeMode {
    Light,
    Dark,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ModelStatus {
    Loaded,
    Idle,
    Loading,
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum KvCacheQuant {
    Fp16,
    Q8_0,
    Q4_0,
}

impl KvCacheQuant {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Fp16 => "FP16",
            Self::Q8_0 => "Q8_0",
            Self::Q4_0 => "Q4_0",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LocalModel {
    pub id: String,
    pub name: String,
    pub family: String,
    pub format: String,
    pub quantization: String,
    #[serde(default)]
    pub parameters: String,
    pub size_gb: f32,
    #[serde(default)]
    pub vram_estimate_gb: f32,
    #[serde(default = "default_max_context")]
    pub max_context: u32,
    #[serde(default = "default_context_len")]
    pub default_context: u32,
    pub status: ModelStatus,
    pub file_path: String,
    #[serde(default)]
    pub mmproj_path: Option<String>,
    #[serde(default = "default_layers")]
    pub layers: u32,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub last_used: String,
}

impl LocalModel {
    pub fn supports_vision(&self) -> bool {
        self.mmproj_path
            .as_deref()
            .is_some_and(|p| !p.trim().is_empty())
    }
}

fn default_max_context() -> u32 {
    131_072
}

fn default_context_len() -> u32 {
    16_384
}

fn default_layers() -> u32 {
    40
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AttachedFile {
    pub id: String,
    pub name: String,
    pub size_bytes: usize,
    pub content: String,
    #[serde(default)]
    pub char_count: usize,
    #[serde(default)]
    pub mime_type: Option<String>,
    #[serde(default)]
    pub image_data_url: Option<String>,
}

impl AttachedFile {
    pub fn is_image(&self) -> bool {
        self.image_data_url
            .as_deref()
            .is_some_and(|u| !u.is_empty())
    }

    pub fn display_char_count(&self) -> usize {
        if self.char_count > 0 {
            self.char_count
        } else {
            self.content.len()
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GenerationStats {
    pub tokens_per_sec: f32,
    pub completion_tokens: u32,
    pub prompt_tokens: u32,
    pub duration_sec: f32,
    pub time_to_first_token_ms: u64,
    #[serde(default)]
    pub finish_reason: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MessageRole {
    User,
    Assistant,
    System,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatMessage {
    pub id: String,
    pub role: MessageRole,
    pub content: String,
    pub reasoning: Option<String>,
    pub created_at_ms: i64,
    pub model_id: Option<String>,
    pub model_name: Option<String>,
    pub attachments: Vec<AttachedFile>,
    pub stats: Option<GenerationStats>,
    #[serde(skip)]
    pub is_streaming: bool,
    #[serde(skip)]
    pub reasoning_words: usize,
    pub error: Option<String>,
}

impl ChatMessage {
    pub fn refresh_cached_metrics(&mut self) {
        self.reasoning_words = self
            .reasoning
            .as_deref()
            .map(|r| r.split_whitespace().count())
            .unwrap_or(0);
        for att in &mut self.attachments {
            if att.char_count == 0 && !att.content.is_empty() {
                att.char_count = att.content.chars().count();
            }
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SamplingParams {
    pub system_prompt: String,
    pub temperature: f32,
    pub top_p: f32,
    pub top_k: u32,
    pub repeat_penalty: f32,
    pub max_tokens: u32,
    pub context_length: u32,
    pub seed: String,
    pub stop_sequences: String,
    pub gpu_layers: u32,
    pub flash_attention: bool,
    pub kv_cache_quant: KvCacheQuant,
    pub enable_reasoning: bool,
    pub lazy_mmap: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Conversation {
    pub id: String,
    pub title: String,
    pub model_id: String,
    pub created_at_ms: i64,
    pub updated_at_ms: i64,
    pub messages: Vec<ChatMessage>,
    #[serde(default)]
    pub system_prompt_override: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServerConfig {
    pub host: String,
    pub port: u16,
    #[serde(default)]
    pub running: bool,
    pub cors_enabled: bool,
    pub parallel_slots: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HardwareProfile {
    pub gpu_name: String,
    pub vram_gb: f32,
    pub system_ram_gb: f32,
    pub cpu_name: String,
}

fn default_true() -> bool {
    true
}

fn default_probe_timeout_ms() -> u64 {
    8_000
}

pub fn default_model_dirs() -> Vec<String> {
    vec!["~/models".to_owned()]
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuntimeModeSelection {
    Bundled,
    External,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackendConfig {
    #[serde(default = "default_true")]
    pub managed_server: bool,
    #[serde(default)]
    pub binary_path: String,
    pub base_url: String,
    pub api_key: String,
    pub timeout_ms: u64,
    #[serde(default = "default_probe_timeout_ms")]
    pub probe_timeout_ms: u64,
    #[serde(default = "default_true")]
    pub llama_extensions: bool,
}

impl BackendConfig {
    pub fn is_bundled(&self) -> bool {
        self.managed_server
    }

    pub fn runtime_selection(&self) -> RuntimeModeSelection {
        if self.managed_server {
            RuntimeModeSelection::Bundled
        } else {
            RuntimeModeSelection::External
        }
    }

    pub fn set_runtime_selection(&mut self, sel: RuntimeModeSelection) {
        self.managed_server = matches!(sel, RuntimeModeSelection::Bundled);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LogLevel {
    Info,
    Inference,
    Warn,
    Error,
}

impl LogLevel {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Info => "info",
            Self::Inference => "inference",
            Self::Warn => "warn",
            Self::Error => "error",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RuntimeLogEntry {
    pub id: String,
    pub timestamp: String,
    pub level: LogLevel,
    pub source: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TelemetryPoint {
    pub time: String,
    pub tokens_per_sec: f32,
    pub vram_gb: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PersistedState {
    pub theme: ThemeMode,
    #[serde(default, skip_serializing)]
    pub conversations: Vec<Conversation>,
    pub active_conversation_id: String,
    pub models: Vec<LocalModel>,
    pub params: SamplingParams,
    pub server_config: ServerConfig,
    pub hardware: HardwareProfile,
    pub backend_config: BackendConfig,
    #[serde(default)]
    pub skip_startup_intro: bool,
    #[serde(default = "default_model_dirs")]
    pub model_dirs: Vec<String>,
    #[serde(default)]
    pub dismissed_model_paths: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct ConnectionTestResult {
    pub ok: bool,
    pub latency_ms: u64,
    pub message: String,
    pub discovered_models: Vec<String>,
}

#[derive(Debug, Clone)]
pub enum StreamEvent {
    ReasoningDelta(String),
    ContentDelta(String),
    Done(GenerationStats),
    Stopped,
    Error(String),
}
