use std::collections::{HashMap, HashSet, VecDeque};
use std::fs;
use std::path::PathBuf;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use chrono::Local;
use eframe::egui::{
    self, Align, CornerRadius, Frame, Key, Layout, Margin, Modifiers, RichText, Sense, Vec2,
};

use crate::attachments::{load_attachment_from_bytes, load_attachment_from_path};
use crate::backend::{
    BackendEvent, BackendServerManager, LaunchSpec, ServerLifecycleState, format_host_port,
    model_exists_on_disk, probe_host_for_bind, resolved_binary_display,
};
use crate::client::{
    StreamCancelHandle, build_local_model_from_path, expand_tilde, infer_quant_from_name,
    is_live_gpu_telemetry_available, query_live_gpu_info, query_live_vram_gb,
    scan_local_gguf_models_in, spawn_completion_stream, test_backend_connection,
};
use crate::data::{
    APP_NAME, DETECTING_GPU_PLACEHOLDER, PersistenceWorker, default_sampling_params,
    default_state_fast, initial_logs, initial_telemetry, load_persisted_state_fast,
    merge_scanned_models, now_time_string, prune_missing_local_models, save_persisted_state,
    short_time_string,
};
use crate::gguf::total_gguf_size_bytes;
use crate::intro::StartupIntro;
use crate::markdown::MarkdownCache;
use crate::theme::{Palette, apply_theme, font_mono, install_fonts};
use crate::types::{
    AppView, AttachedFile, ChatMessage, ConnectionTestResult, Conversation, LocalModel, LogLevel,
    MessageRole, ModelStatus, PersistedState, RuntimeLogEntry, RuntimeModeSelection, StreamEvent,
    TelemetryPoint, ThemeMode,
};
use crate::views::{backend, chat, models, server};
use crate::widgets::{Icon, draw_kiln_glyph, icon_button, paint_icon, vertical_vram_gauge};

pub const CMD_KEY_PREFIX: &str = if cfg!(target_os = "macos") {
    "⌘"
} else {
    "Ctrl+"
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModelFilter {
    All,
    Loaded,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModelSort {
    Name,
    Size,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SnippetLang {
    Llama,
    Curl,
    Python,
    TypeScript,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogFilter {
    All,
    Inference,
    Info,
    Error,
}

pub struct KilnApp {
    pub view: AppView,
    pub state: PersistedState,
    pub logs: VecDeque<RuntimeLogEntry>,
    pub telemetry: VecDeque<TelemetryPoint>,

    // Theme & Markdown caches
    applied_theme: Option<ThemeMode>,
    palette: Palette,
    pub markdown_cache: MarkdownCache,
    pub copied_key: Option<(String, Instant)>,

    // Debounced non-blocking background persistence with per-conversation dirty tracking
    persistence: PersistenceWorker,
    state_dirty_since: Option<Instant>,
    dirty_conv_ids: HashSet<String>,
    deleted_conv_ids: HashSet<String>,
    id_counter: u64,

    // Cached filesystem/UI lookups (avoid per-frame syscalls)
    cached_binary_display: (String, String),
    cached_model_exists: HashMap<String, bool>,
    cached_add_path: (String, Option<f32>),
    cached_ctx_estimate: Option<(String, usize, usize, usize, usize, usize)>,

    // Chat UI state
    pub sidebar_open: bool,
    pub inspector_open: bool,
    pub chat_search: String,
    pub chat_draft: String,
    pub pending_attachments: Vec<AttachedFile>,
    pub attachment_notice: Option<(String, Instant)>,
    pub renaming_conv_id: Option<String>,
    pub rename_needs_focus: bool,
    pub rename_buffer: String,
    pub confirm_delete_conv_id: Option<String>,
    pub editing_msg_id: Option<String>,
    pub edit_msg_buffer: String,
    pub expanded_reasoning: HashMap<String, bool>,
    pub scroll_to_bottom_once: bool,

    // Models UI state
    pub model_filter: ModelFilter,
    pub model_search: String,
    pub model_sort: ModelSort,
    pub selected_model_id: String,
    pub scanning_models: bool,
    pub add_model_open: bool,
    pub add_name: String,
    pub add_quant: String,
    pub add_path: String,
    pub new_model_dir_input: String,

    // Server & Backend UI inputs
    pub snippet_lang: SnippetLang,
    pub log_filter: LogFilter,
    pub log_search: String,
    pub server_port_input: String,
    pub timeout_input: String,
    pub probe_timeout_input: String,
    pub show_api_key: bool,
    pub hw_vram_input: String,
    pub hw_ram_input: String,
    pub vram_input_focused: bool,
    pub server_online: Option<bool>,
    pub testing_connection: bool,
    pub connection_result: Option<ConnectionTestResult>,

    // Async receivers (keep UI thread 100% non-blocking)
    conn_rx: Option<mpsc::Receiver<ConnectionTestResult>>,
    attach_rx: Option<mpsc::Receiver<(Vec<AttachedFile>, Vec<String>)>>,
    browse_model_rx: Option<mpsc::Receiver<Option<(String, String, f32)>>>,
    browse_binary_rx: Option<mpsc::Receiver<Option<String>>>,
    browse_dir_rx: Option<mpsc::Receiver<Option<String>>>,
    scan_models_rx: Option<mpsc::Receiver<(Vec<LocalModel>, bool)>>,
    export_logs_rx: Option<mpsc::Receiver<Option<String>>>,
    export_chat_rx: Option<mpsc::Receiver<Option<String>>>,
    gpu_info_rx: Option<mpsc::Receiver<Option<(String, f32)>>>,

    // Streaming inference state + live telemetry
    pub is_generating: bool,
    pub stream_started: Option<Instant>,
    pub stream_first_token: Option<Instant>,
    pub stream_chunks: u32,
    streaming_conv_id: Option<String>,
    streaming_msg_id: Option<String>,
    stream_rx: Option<mpsc::Receiver<StreamEvent>>,
    stream_cancel: Option<StreamCancelHandle>,

    // Live nvidia-smi VRAM polling
    live_vram_gb: Option<f32>,
    last_vram_poll: Option<Instant>,
    vram_rx: Option<mpsc::Receiver<Option<(f32, f32)>>>,

    // Bundled llama-server lifecycle manager
    pub backend_server: BackendServerManager,

    // Startup logo intro animation
    startup_intro: StartupIntro,
}

impl KilnApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        install_fonts(&cc.egui_ctx);
        let loaded_from_disk = load_persisted_state_fast();
        let state = loaded_from_disk.unwrap_or_else(|| {
            let fresh = default_state_fast();
            let _ = save_persisted_state(&fresh);
            fresh
        });
        let palette = apply_theme(&cc.egui_ctx, state.theme);
        let applied_theme = Some(state.theme);

        let selected_model_id = state
            .models
            .first()
            .map(|m| m.id.clone())
            .unwrap_or_default();

        let server_port_input = state.server_config.port.to_string();
        let timeout_input = state.backend_config.timeout_ms.to_string();
        let probe_timeout_input = state.backend_config.probe_timeout_ms.to_string();
        let hw_vram_input = format!("{:.0}", state.hardware.vram_gb);
        let hw_ram_input = format!("{:.0}", state.hardware.system_ram_gb);
        let start_bundled = state.backend_config.is_bundled();
        let start_external = !start_bundled;
        let skip_intro = state.skip_startup_intro;
        let initial_binary_override = state.backend_config.binary_path.clone();
        let initial_binary_display = resolved_binary_display(&initial_binary_override);
        let backend_server = BackendServerManager::new(Some(cc.egui_ctx.clone()));

        let mut app = Self {
            view: AppView::Chat,
            state,
            logs: initial_logs(),
            telemetry: initial_telemetry(),

            applied_theme,
            palette,
            markdown_cache: MarkdownCache::new(),
            copied_key: None,

            persistence: PersistenceWorker::new(),
            state_dirty_since: None,
            dirty_conv_ids: HashSet::new(),
            deleted_conv_ids: HashSet::new(),
            id_counter: 1,

            cached_binary_display: (initial_binary_override, initial_binary_display),
            cached_model_exists: HashMap::new(),
            cached_add_path: (String::new(), None),
            cached_ctx_estimate: None,

            sidebar_open: true,
            inspector_open: true,
            chat_search: String::new(),
            chat_draft: String::new(),
            pending_attachments: Vec::new(),
            attachment_notice: None,
            renaming_conv_id: None,
            rename_needs_focus: false,
            rename_buffer: String::new(),
            confirm_delete_conv_id: None,
            editing_msg_id: None,
            edit_msg_buffer: String::new(),
            expanded_reasoning: HashMap::new(),
            scroll_to_bottom_once: false,

            model_filter: ModelFilter::All,
            model_search: String::new(),
            model_sort: ModelSort::Name,
            selected_model_id,
            scanning_models: false,
            add_model_open: false,
            add_name: String::new(),
            add_quant: String::new(),
            add_path: String::new(),
            new_model_dir_input: String::new(),

            snippet_lang: SnippetLang::Llama,
            log_filter: LogFilter::All,
            log_search: String::new(),
            server_port_input,
            timeout_input,
            probe_timeout_input,
            show_api_key: false,
            hw_vram_input,
            hw_ram_input,
            vram_input_focused: false,
            server_online: None,
            testing_connection: false,
            connection_result: None,

            conn_rx: None,
            attach_rx: None,
            browse_model_rx: None,
            browse_binary_rx: None,
            browse_dir_rx: None,
            scan_models_rx: None,
            export_logs_rx: None,
            export_chat_rx: None,
            gpu_info_rx: None,

            is_generating: false,
            stream_started: None,
            stream_first_token: None,
            stream_chunks: 0,
            streaming_conv_id: None,
            streaming_msg_id: None,
            stream_rx: None,
            stream_cancel: None,

            live_vram_gb: None,
            last_vram_poll: None,
            vram_rx: None,

            backend_server,

            startup_intro: StartupIntro::new(skip_intro),
        };

        app.refresh_model_exists_cache();
        app.detect_gpu_info_async(&cc.egui_ctx);
        app.poll_vram_async(&cc.egui_ctx);
        app.scan_local_models_async_inner(
            &cc.egui_ctx,
            start_bundled && app.state.models.is_empty(),
        );

        if start_bundled && !app.state.models.is_empty() {
            app.start_bundled_server(None);
        } else if start_external {
            app.start_connection_test(&cc.egui_ctx);
        }
        app
    }

    pub fn next_id(&mut self, prefix: &str) -> String {
        self.id_counter += 1;
        format!(
            "{prefix}-{}-{}",
            Local::now().timestamp_millis(),
            self.id_counter
        )
    }

    /// Marks global state dirty for debounced background persistence.
    pub fn mark_dirty(&mut self) {
        self.state_dirty_since = Some(Instant::now());
    }

    /// Marks a specific conversation dirty so only modified chats are written to disk.
    pub fn mark_conv_dirty(&mut self, conv_id: &str) {
        self.dirty_conv_ids.insert(conv_id.to_owned());
        self.cached_ctx_estimate = None;
        self.mark_dirty();
    }

    pub fn flush_save_if_dirty(&mut self, blocking: bool) {
        let should_flush = match self.state_dirty_since {
            Some(since) => blocking || since.elapsed() >= Duration::from_millis(600),
            None => false,
        };
        if should_flush {
            self.persistence.enqueue_save(
                &self.state,
                &self.dirty_conv_ids,
                &self.deleted_conv_ids,
                blocking,
            );
            self.dirty_conv_ids.clear();
            self.deleted_conv_ids.clear();
            self.state_dirty_since = None;
        }
    }

    pub fn cached_resolved_binary_display(&mut self) -> &str {
        if self.cached_binary_display.0 != self.state.backend_config.binary_path {
            let next = resolved_binary_display(&self.state.backend_config.binary_path);
            self.cached_binary_display = (self.state.backend_config.binary_path.clone(), next);
        }
        &self.cached_binary_display.1
    }

    pub fn refresh_model_exists_cache(&mut self) {
        self.cached_model_exists.clear();
        for m in &self.state.models {
            let exists = model_exists_on_disk(&m.file_path);
            self.cached_model_exists.insert(m.id.clone(), exists);
        }
    }

    pub fn is_model_on_disk_cached(&self, model: &LocalModel) -> bool {
        self.cached_model_exists
            .get(&model.id)
            .copied()
            .unwrap_or(false)
    }

    pub fn cached_add_path_size_gb(&mut self) -> Option<f32> {
        let trimmed = self.add_path.trim().to_owned();
        if self.cached_add_path.0 != trimmed {
            let size = if trimmed.is_empty() {
                None
            } else {
                let abs = expand_tilde(&trimmed);
                if abs.is_file() {
                    let bytes = total_gguf_size_bytes(&abs);
                    Some(((bytes as f64 / 1_073_741_824.0) * 10.0).round() as f32 / 10.0)
                } else {
                    None
                }
            };
            self.cached_add_path = (trimmed, size);
        }
        self.cached_add_path.1
    }

    pub fn active_conversation_idx(&self) -> Option<usize> {
        self.state
            .conversations
            .iter()
            .position(|c| c.id == self.state.active_conversation_id)
            .or_else(|| (!self.state.conversations.is_empty()).then_some(0))
    }

    pub fn active_conversation(&self) -> Option<&Conversation> {
        self.active_conversation_idx()
            .map(|idx| &self.state.conversations[idx])
    }

    pub fn active_model(&self) -> Option<&LocalModel> {
        if let Some(conv) = self.active_conversation()
            && let Some(m) = self.state.models.iter().find(|m| m.id == conv.model_id)
        {
            return Some(m);
        }
        self.state
            .models
            .iter()
            .find(|m| m.status == ModelStatus::Loaded)
            .or_else(|| self.state.models.first())
    }

    /// Returns `Some((chat_model_name, loaded_model_name))` when the active chat's model
    /// differs from the currently running bundled server model.
    pub fn bundled_model_mismatch(&self) -> Option<(String, String, String)> {
        if !self.state.backend_config.is_bundled() {
            return None;
        }
        let loaded_id = self.backend_server.state.loaded_model_id()?;
        let active_model = self.active_model()?;
        if active_model.id == loaded_id || !self.is_model_on_disk_cached(active_model) {
            return None;
        }
        let loaded_name = self
            .state
            .models
            .iter()
            .find(|m| m.id == loaded_id)
            .map(|m| m.name.clone())
            .unwrap_or_else(|| loaded_id.to_owned());
        Some((
            active_model.id.clone(),
            active_model.name.clone(),
            loaded_name,
        ))
    }

    pub fn displayed_vram_gb(&self) -> f32 {
        self.live_vram_gb.unwrap_or(0.0)
    }

    pub fn estimated_context_tokens(&mut self) -> usize {
        let conv_id = self.state.active_conversation_id.clone();
        let (msg_count, last_msg_len, sys_override_len) = self
            .active_conversation()
            .map(|c| {
                let last_len = c.messages.last().map(|m| m.content.len()).unwrap_or(0);
                let ov_len = c
                    .system_prompt_override
                    .as_deref()
                    .map(str::len)
                    .unwrap_or(0);
                (c.messages.len(), last_len, ov_len)
            })
            .unwrap_or((0, 0, 0));
        let draft_len = self.chat_draft.len();
        let att_count = self.pending_attachments.len();
        let sys_len = self.state.params.system_prompt.len() + sys_override_len;

        if let Some((ref cid, mc, lml, dl, ac, est)) = self.cached_ctx_estimate
            && cid == &conv_id
            && mc == msg_count
            && lml == last_msg_len + sys_len
            && dl == draft_len
            && ac == att_count
        {
            return est;
        }

        let msgs_chars: usize = self
            .active_conversation()
            .map(|c| {
                c.messages
                    .iter()
                    .filter(|m| m.role != MessageRole::System)
                    .filter(|m| {
                        !(m.role == MessageRole::Assistant
                            && m.content.trim().is_empty()
                            && m.attachments.is_empty())
                    })
                    .map(|m| {
                        let att_len: usize = m
                            .attachments
                            .iter()
                            .map(|a| {
                                if a.is_image() {
                                    1024
                                } else {
                                    a.content.len() + a.name.len() + 20
                                }
                            })
                            .sum();
                        m.content.len() + att_len
                    })
                    .sum()
            })
            .unwrap_or(0);
        let att_chars: usize = self
            .pending_attachments
            .iter()
            .map(|a| {
                if a.is_image() {
                    1024
                } else {
                    a.content.len() + a.name.len() + 20
                }
            })
            .sum();
        let effective_sys_len = self
            .active_conversation()
            .and_then(|c| c.system_prompt_override.as_deref())
            .unwrap_or(&self.state.params.system_prompt)
            .len();

        let total = effective_sys_len + draft_len + msgs_chars + att_chars;
        let est = (total as f32 / 3.8).round() as usize;
        self.cached_ctx_estimate = Some((
            conv_id,
            msg_count,
            last_msg_len + sys_len,
            draft_len,
            att_count,
            est,
        ));
        est
    }

    pub fn live_stream_summary(&self) -> String {
        let Some(started) = self.stream_started else {
            return "Generating locally...".to_owned();
        };
        if let Some(first) = self.stream_first_token {
            let ttft_ms = first.saturating_duration_since(started).as_millis();
            let decode_sec = first.elapsed().as_secs_f32().max(0.1);
            let tps = self.stream_chunks as f32 / decode_sec;
            format!(
                "Streaming   {tps:.1} tok/s   {} chunks   {} ms TTFT",
                self.stream_chunks, ttft_ms
            )
        } else {
            let elapsed = started.elapsed().as_secs_f32();
            format!("Evaluating prompt... ({elapsed:.1} s)")
        }
    }

    pub fn is_recently_copied(&self, key: &str) -> bool {
        self.copied_key
            .as_ref()
            .is_some_and(|(k, t)| k == key && t.elapsed() < Duration::from_millis(1500))
    }

    pub fn mark_copied(&mut self, key: String) {
        self.copied_key = Some((key, Instant::now()));
    }

    pub fn append_log(&mut self, level: LogLevel, source: &str, message: &str) {
        while self.logs.len() >= 500 {
            self.logs.pop_front();
        }
        let id = self.next_id("log");
        self.logs.push_back(RuntimeLogEntry {
            id,
            timestamp: now_time_string(),
            level,
            source: source.to_owned(),
            message: message.to_owned(),
        });
    }

    fn record_vram_telemetry(&mut self, vram_gb: f32) {
        let last_tps = self
            .telemetry
            .back()
            .map(|t| t.tokens_per_sec)
            .unwrap_or(0.0);
        let should_push = self
            .telemetry
            .back()
            .is_none_or(|prev| (prev.vram_gb - vram_gb).abs() >= 0.3);
        if should_push {
            while self.telemetry.len() >= 20 {
                self.telemetry.pop_front();
            }
            self.telemetry.push_back(TelemetryPoint {
                time: short_time_string(),
                tokens_per_sec: last_tps,
                vram_gb,
            });
        }
    }

    pub fn create_conversation(&mut self, model_id: Option<&str>) {
        let target_model = model_id
            .map(String::from)
            .or_else(|| {
                self.state
                    .models
                    .iter()
                    .find(|m| m.status == ModelStatus::Loaded)
                    .map(|m| m.id.clone())
            })
            .or_else(|| self.state.models.first().map(|m| m.id.clone()))
            .unwrap_or_default();

        let now = Local::now().timestamp_millis();
        let id = self.next_id("conv");
        self.state.conversations.insert(
            0,
            Conversation {
                id: id.clone(),
                title: "New conversation".to_owned(),
                model_id: target_model,
                created_at_ms: now,
                updated_at_ms: now,
                messages: Vec::new(),
                system_prompt_override: None,
            },
        );
        self.state.active_conversation_id = id.clone();
        self.editing_msg_id = None;
        self.confirm_delete_conv_id = None;
        self.view = AppView::Chat;
        if let Some(requested_id) = model_id
            && self.state.backend_config.is_bundled()
            && self.backend_server.state.loaded_model_id() != Some(requested_id)
            && self
                .state
                .models
                .iter()
                .find(|m| m.id == requested_id)
                .is_some_and(|m| model_exists_on_disk(&m.file_path))
        {
            self.start_bundled_server(Some(requested_id));
        }
        self.mark_conv_dirty(&id);
    }

    pub fn delete_conversation(&mut self, id: &str) {
        if self.is_generating && self.streaming_conv_id.as_deref() == Some(id) {
            self.stop_generation(false);
        }
        if let Some(conv) = self.state.conversations.iter().find(|c| c.id == id) {
            for msg in &conv.messages {
                self.markdown_cache.invalidate(&msg.id);
                self.expanded_reasoning.remove(&msg.id);
            }
        }
        self.state.conversations.retain(|c| c.id != id);
        self.dirty_conv_ids.remove(id);
        self.deleted_conv_ids.insert(id.to_owned());
        self.confirm_delete_conv_id = None;
        self.editing_msg_id = None;
        self.cached_ctx_estimate = None;

        if self.state.conversations.is_empty() {
            self.create_conversation(None);
            return;
        }
        if self.state.active_conversation_id == id {
            self.state.active_conversation_id = self.state.conversations[0].id.clone();
        }
        self.mark_dirty();
    }

    pub fn rename_conversation(&mut self, id: &str, title: &str) {
        let trimmed = title.trim();
        if trimmed.is_empty() {
            return;
        }
        if let Some(conv) = self.state.conversations.iter_mut().find(|c| c.id == id) {
            conv.title = trimmed.to_owned();
            conv.updated_at_ms = Local::now().timestamp_millis();
            let cid = conv.id.clone();
            self.mark_conv_dirty(&cid);
        }
    }

    pub fn sync_bundled_base_url(&mut self) {
        if self.state.backend_config.is_bundled() {
            let probe_host = probe_host_for_bind(&self.state.server_config.host);
            let expected = format!(
                "http://{}",
                format_host_port(probe_host, self.state.server_config.port)
            );
            if self.state.backend_config.base_url != expected {
                self.state.backend_config.base_url = expected;
            }
        }
    }

    pub fn build_launch_spec(&self, model: &LocalModel) -> LaunchSpec {
        LaunchSpec {
            binary_override: self.state.backend_config.binary_path.trim().to_owned(),
            model_id: model.id.clone(),
            model_name: model.name.clone(),
            model_path: expand_tilde(&model.file_path),
            mmproj_path: model.mmproj_path.as_deref().map(expand_tilde),
            model_layers: model.layers,
            host: self.state.server_config.host.trim().to_owned(),
            port: self.state.server_config.port,
            parallel_slots: self.state.server_config.parallel_slots,
            cors_enabled: self.state.server_config.cors_enabled,
            api_key: self.state.backend_config.api_key.clone(),
            context_length: self.state.params.context_length,
            gpu_layers: self.state.params.gpu_layers,
            flash_attention: self.state.params.flash_attention,
            kv_cache_quant: self.state.params.kv_cache_quant,
            lazy_mmap: self.state.params.lazy_mmap,
        }
    }

    pub fn bundled_server_needs_restart(&self) -> bool {
        if !self.state.backend_config.is_bundled() || !self.backend_server.state.is_managed_active()
        {
            return false;
        }
        let Some(active_spec) = &self.backend_server.active_spec else {
            return false;
        };
        let Some(model) = self
            .state
            .models
            .iter()
            .find(|m| m.id == active_spec.model_id)
        else {
            return false;
        };
        let desired = self.build_launch_spec(model);
        desired != *active_spec
    }

    fn find_bootable_model(&mut self, preferred_id: Option<&str>) -> Result<LocalModel, String> {
        if let Some(pref) = preferred_id {
            if let Some(m) = self.state.models.iter().find(|m| m.id == pref).cloned() {
                if model_exists_on_disk(&m.file_path) {
                    return Ok(m);
                }
                return Err(format!(
                    "Cannot load {}: local GGUF file not found at {}.",
                    m.name, m.file_path
                ));
            }
            return Err(format!("Model '{pref}' was not found in local registry."));
        }

        if let Some(m) = self.active_model().cloned()
            && model_exists_on_disk(&m.file_path)
        {
            return Ok(m);
        }

        if let Some(m) = self
            .state
            .models
            .iter()
            .find(|m| model_exists_on_disk(&m.file_path))
            .cloned()
        {
            return Ok(m);
        }

        Err("No local .gguf model files found on disk. Place a GGUF in ~/models or add one in the Models tab.".to_owned())
    }

    pub fn start_bundled_server(&mut self, preferred_model_id: Option<&str>) {
        if !self.state.backend_config.is_bundled() {
            self.state
                .backend_config
                .set_runtime_selection(RuntimeModeSelection::Bundled);
        }
        if self.is_generating {
            self.stop_generation(false);
        }

        let model = match self.find_bootable_model(preferred_model_id) {
            Ok(m) => m,
            Err(err) => {
                self.append_log(LogLevel::Warn, "backend", &err);
                if preferred_model_id.is_none() || !self.backend_server.state.is_running() {
                    self.server_online = Some(false);
                    self.state.server_config.running = false;
                    self.backend_server.state = ServerLifecycleState::Failed(err);
                }
                return;
            }
        };

        self.sync_bundled_base_url();
        let spec = self.build_launch_spec(&model);

        for m in &mut self.state.models {
            if m.id == model.id {
                m.status = ModelStatus::Loading;
            } else if m.status == ModelStatus::Loaded || m.status == ModelStatus::Loading {
                m.status = ModelStatus::Idle;
            }
        }
        self.server_online = Some(false);
        self.state.server_config.running = false;
        self.backend_server.start(spec);
        self.mark_dirty();
    }

    pub fn stop_bundled_server(&mut self) {
        if self.is_generating {
            self.stop_generation(false);
        }
        self.backend_server.stop();
        self.server_online = Some(false);
        self.state.server_config.running = false;
        for m in &mut self.state.models {
            if m.status == ModelStatus::Loaded || m.status == ModelStatus::Loading {
                m.status = ModelStatus::Idle;
                m.last_used = "Just now".to_owned();
            }
        }
        self.mark_dirty();
    }

    pub fn restart_bundled_server(&mut self) {
        let target_id = self
            .backend_server
            .state
            .loaded_model_id()
            .map(String::from);
        self.start_bundled_server(target_id.as_deref());
    }

    pub fn set_runtime_mode(&mut self, mode: RuntimeModeSelection, ctx: &egui::Context) {
        self.state.backend_config.set_runtime_selection(mode);
        self.connection_result = None;
        self.server_online = None;
        match mode {
            RuntimeModeSelection::Bundled => {
                self.start_bundled_server(None);
            }
            RuntimeModeSelection::External => {
                self.stop_bundled_server();
                self.start_connection_test(ctx);
            }
        }
        self.mark_dirty();
    }

    pub fn select_conversation_model(&mut self, model_id: &str) {
        let conv_id = self.state.active_conversation_id.clone();
        if let Some(conv) = self
            .state
            .conversations
            .iter_mut()
            .find(|c| c.id == conv_id)
        {
            conv.model_id = model_id.to_owned();
        }
        if self.state.backend_config.is_bundled() {
            let already_loaded = self.backend_server.state.loaded_model_id() == Some(model_id);
            if !already_loaded {
                let can_load = self
                    .state
                    .models
                    .iter()
                    .find(|m| m.id == model_id)
                    .is_some_and(|m| model_exists_on_disk(&m.file_path));
                if can_load {
                    self.start_bundled_server(Some(model_id));
                } else {
                    self.append_log(
                        LogLevel::Warn,
                        "loader",
                        &format!(
                            "Selected {model_id}, but its GGUF file is not on disk; keeping current bundled model active."
                        ),
                    );
                }
            }
        }
        self.mark_conv_dirty(&conv_id);
    }

    pub fn toggle_model_load(&mut self, model_id: &str) {
        if !self.state.backend_config.is_bundled() {
            return;
        }
        let is_active = self.backend_server.state.loaded_model_id() == Some(model_id)
            && self.backend_server.state.is_managed_active();
        if is_active {
            self.stop_bundled_server();
        } else {
            self.start_bundled_server(Some(model_id));
        }
    }

    pub fn submit_add_model(&mut self) {
        let raw_path = self.add_path.trim().to_owned();
        let abs_path = expand_tilde(&raw_path);
        if !abs_path.is_file() {
            return;
        }

        // Prevent duplicate registration of the same file path
        if let Some(existing) = self
            .state
            .models
            .iter()
            .find(|m| m.file_path == raw_path || expand_tilde(&m.file_path) == abs_path)
            .cloned()
        {
            self.selected_model_id = existing.id;
            self.append_log(
                LogLevel::Info,
                "registry",
                &format!("{} is already registered.", existing.name),
            );
            self.add_name.clear();
            self.add_quant.clear();
            self.add_path.clear();
            return;
        }

        let total_bytes = total_gguf_size_bytes(&abs_path);
        let size_gb = ((total_bytes as f64 / 1_073_741_824.0) * 10.0).round() as f32 / 10.0;
        let home = dirs::home_dir();
        let mut model = build_local_model_from_path(&abs_path, home.as_deref(), size_gb, None);

        if !self.add_name.trim().is_empty() {
            model.name = self.add_name.trim().to_owned();
        }
        if !self.add_quant.trim().is_empty() {
            model.quantization = self.add_quant.trim().to_owned();
        }
        model.file_path = raw_path.clone();

        if self.state.models.iter().any(|m| m.id == model.id) {
            let slug = model.id.clone();
            model.id = self.next_id(&slug);
        }

        // Un-dismiss if the user previously removed this path
        self.state
            .dismissed_model_paths
            .retain(|d| d != &raw_path && expand_tilde(d) != abs_path);

        let name = model.name.clone();
        let id = model.id.clone();
        self.state.models.insert(0, model);
        self.selected_model_id = id;
        self.add_name.clear();
        self.add_quant.clear();
        self.add_path.clear();
        self.cached_add_path = (String::new(), None);
        self.refresh_model_exists_cache();
        self.append_log(
            LogLevel::Info,
            "registry",
            &format!("Registered {name} ({raw_path})."),
        );
        self.mark_dirty();
    }

    pub fn remove_model(&mut self, model_id: &str) {
        if self.state.backend_config.is_bundled()
            && self.backend_server.state.loaded_model_id() == Some(model_id)
            && self.backend_server.state.is_managed_active()
        {
            self.stop_bundled_server();
        }
        if let Some(pos) = self.state.models.iter().position(|m| m.id == model_id) {
            let removed = self.state.models.remove(pos);
            if !removed.file_path.starts_with("http")
                && !self
                    .state
                    .dismissed_model_paths
                    .contains(&removed.file_path)
            {
                self.state
                    .dismissed_model_paths
                    .push(removed.file_path.clone());
            }
            self.cached_model_exists.remove(model_id);
            self.append_log(
                LogLevel::Warn,
                "registry",
                &format!("Removed {} from local registry list.", removed.name),
            );
            if self.selected_model_id == model_id {
                self.selected_model_id = self
                    .state
                    .models
                    .first()
                    .map(|m| m.id.clone())
                    .unwrap_or_default();
            }
            self.mark_dirty();
        }
    }

    pub fn add_model_dir(&mut self, dir: String, ctx: &egui::Context) {
        let trimmed = dir.trim().to_owned();
        if trimmed.is_empty() {
            return;
        }
        if !self.state.model_dirs.iter().any(|d| d == &trimmed) {
            self.state.model_dirs.push(trimmed);
            self.mark_dirty();
            self.scan_local_models_async(ctx);
        }
    }

    pub fn remove_model_dir(&mut self, idx: usize) {
        if idx < self.state.model_dirs.len() && self.state.model_dirs.len() > 1 {
            self.state.model_dirs.remove(idx);
            self.mark_dirty();
        }
    }

    pub fn reset_params(&mut self) {
        self.state.params = default_sampling_params();
        self.cached_ctx_estimate = None;
        self.mark_dirty();
    }

    pub fn picking_attachments(&self) -> bool {
        self.attach_rx.is_some()
    }

    pub fn pick_attachments_async(&mut self, ctx: &egui::Context) {
        if self.attach_rx.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.attach_rx = Some(rx);
        let repaint = ctx.clone();
        std::thread::spawn(move || {
            let mut loaded = Vec::new();
            let mut warnings = Vec::new();
            if let Some(paths) = rfd::FileDialog::new()
                .set_title("Attach text, code, PDF, or image files")
                .add_filter(
                    "Text, Code, PDF & Images",
                    &[
                        "txt", "md", "markdown", "pdf", "png", "jpg", "jpeg", "webp", "gif", "rs",
                        "py", "ts", "tsx", "js", "jsx", "json", "jsonl", "toml", "yaml", "yml",
                        "xml", "html", "htm", "css", "scss", "sql", "sh", "bash", "zsh", "c", "cc",
                        "cpp", "h", "hpp", "go", "java", "kt", "swift", "rb", "php", "lua", "zig",
                        "tex", "log", "csv", "tsv", "ini", "cfg", "conf", "env",
                    ],
                )
                .add_filter("All Files", &["*"])
                .pick_files()
            {
                let total = paths.len();
                if total > 6 {
                    warnings.push(format!("Attached first 6 of {total} selected files."));
                }
                for (i, path) in paths.into_iter().take(6).enumerate() {
                    match load_attachment_from_path(&path, i) {
                        Ok(att) => loaded.push(att),
                        Err(err) => warnings.push(err),
                    }
                }
            }
            let _ = tx.send((loaded, warnings));
            repaint.request_repaint();
        });
    }

    /// Loads dropped files asynchronously on a background thread so large files or PDFs
    /// never freeze the UI thread.
    pub fn attach_dropped_files(&mut self, dropped: Vec<egui::DroppedFile>, ctx: &egui::Context) {
        if dropped.is_empty() || self.attach_rx.is_some() {
            return;
        }
        let items: Vec<(Option<PathBuf>, String, Option<Vec<u8>>)> = dropped
            .into_iter()
            .map(|f| (f.path, f.name, f.bytes.map(|b| b.to_vec())))
            .collect();
        let (tx, rx) = mpsc::channel();
        self.attach_rx = Some(rx);
        let repaint = ctx.clone();

        std::thread::spawn(move || {
            let mut loaded = Vec::new();
            let mut warnings = Vec::new();
            let total = items.len();
            if total > 6 {
                warnings.push(format!("Attached first 6 of {total} dropped files."));
            }
            for (i, (path_opt, name, bytes_opt)) in items.into_iter().take(6).enumerate() {
                let res = if let Some(path) = path_opt {
                    load_attachment_from_path(&path, i)
                } else if let Some(bytes) = bytes_opt {
                    let clean_name = if name.trim().is_empty() {
                        "dropped-file.txt"
                    } else {
                        name.as_str()
                    };
                    load_attachment_from_bytes(clean_name, &bytes, i)
                } else {
                    Err("Dropped item had no readable file path or data.".to_owned())
                };
                match res {
                    Ok(att) => loaded.push(att),
                    Err(err) => warnings.push(err),
                }
            }
            let _ = tx.send((loaded, warnings));
            repaint.request_repaint();
        });
    }

    pub fn browse_local_gguf_async(&mut self, ctx: &egui::Context) {
        if self.browse_model_rx.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.browse_model_rx = Some(rx);
        let repaint = ctx.clone();
        std::thread::spawn(move || {
            let picked = rfd::FileDialog::new()
                .add_filter("GGUF Weights", &["gguf"])
                .pick_file()
                .map(|path| {
                    let bytes = total_gguf_size_bytes(&path);
                    let size_gb = ((bytes as f64 / 1_073_741_824.0) * 10.0).round() as f32 / 10.0;
                    let stem = path
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .unwrap_or("Local GGUF")
                        .replace('-', " ");
                    let display_path = dirs::home_dir()
                        .and_then(|h| {
                            path.strip_prefix(&h)
                                .ok()
                                .map(|r| format!("~/{}", r.display()))
                        })
                        .unwrap_or_else(|| path.display().to_string());
                    (stem, display_path, size_gb)
                });
            let _ = tx.send(picked);
            repaint.request_repaint();
        });
    }

    pub fn browse_binary_async(&mut self, ctx: &egui::Context) {
        if self.browse_binary_rx.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.browse_binary_rx = Some(rx);
        let repaint = ctx.clone();
        std::thread::spawn(move || {
            let picked = rfd::FileDialog::new()
                .set_title("Select llama-server binary")
                .pick_file()
                .map(|path| {
                    dirs::home_dir()
                        .and_then(|h| {
                            path.strip_prefix(&h)
                                .ok()
                                .map(|r| format!("~/{}", r.display()))
                        })
                        .unwrap_or_else(|| path.display().to_string())
                });
            let _ = tx.send(picked);
            repaint.request_repaint();
        });
    }

    pub fn browse_model_dir_async(&mut self, ctx: &egui::Context) {
        if self.browse_dir_rx.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.browse_dir_rx = Some(rx);
        let repaint = ctx.clone();
        std::thread::spawn(move || {
            let picked = rfd::FileDialog::new()
                .set_title("Select folder containing GGUF models")
                .pick_folder()
                .map(|path| {
                    dirs::home_dir()
                        .and_then(|h| {
                            path.strip_prefix(&h)
                                .ok()
                                .map(|r| format!("~/{}", r.display()))
                        })
                        .unwrap_or_else(|| path.display().to_string())
                });
            let _ = tx.send(picked);
            repaint.request_repaint();
        });
    }

    pub fn scan_local_models_async(&mut self, ctx: &egui::Context) {
        self.scan_local_models_async_inner(ctx, false);
    }

    fn scan_local_models_async_inner(&mut self, ctx: &egui::Context, auto_boot_after: bool) {
        if self.scanning_models {
            return;
        }
        self.scanning_models = true;
        let dirs_to_scan = self.state.model_dirs.clone();
        let (tx, rx) = mpsc::channel();
        self.scan_models_rx = Some(rx);
        let repaint = ctx.clone();
        std::thread::spawn(move || {
            let found = scan_local_gguf_models_in(&dirs_to_scan);
            let _ = tx.send((found, auto_boot_after));
            repaint.request_repaint();
        });
    }

    pub fn export_logs_async(&mut self, ctx: &egui::Context) {
        if self.export_logs_rx.is_some() {
            return;
        }
        let content: String = self
            .logs
            .iter()
            .map(|l| {
                format!(
                    "{} [{}] ({}) {}",
                    l.timestamp,
                    l.level.as_str().to_uppercase(),
                    l.source,
                    l.message
                )
            })
            .collect::<Vec<_>>()
            .join("\n");
        let (tx, rx) = mpsc::channel();
        self.export_logs_rx = Some(rx);
        let repaint = ctx.clone();
        std::thread::spawn(move || {
            let saved = rfd::FileDialog::new()
                .set_file_name("kiln-runtime.log")
                .save_file()
                .and_then(|path| {
                    fs::write(&path, content)
                        .ok()
                        .map(|_| path.display().to_string())
                });
            let _ = tx.send(saved);
            repaint.request_repaint();
        });
    }

    pub fn export_active_conversation_async(&mut self, ctx: &egui::Context) {
        if self.export_chat_rx.is_some() {
            return;
        }
        let Some(conv) = self.active_conversation().cloned() else {
            return;
        };
        let mut md = format!("# {}\n\n", conv.title);
        for msg in &conv.messages {
            let role_hdr = match msg.role {
                MessageRole::User => "## User".to_owned(),
                MessageRole::Assistant => {
                    format!("## {}", msg.model_name.as_deref().unwrap_or("Assistant"))
                }
                MessageRole::System => "## System".to_owned(),
            };
            md.push_str(&role_hdr);
            md.push_str("\n\n");
            if let Some(r) = &msg.reasoning
                && !r.trim().is_empty()
            {
                md.push_str("<details><summary>Reasoning trace</summary>\n\n");
                md.push_str(r);
                md.push_str("\n\n</details>\n\n");
            }
            md.push_str(&msg.content);
            md.push_str("\n\n---\n\n");
        }
        let default_name: String = conv
            .title
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '-' {
                    c
                } else {
                    '-'
                }
            })
            .take(48)
            .collect();
        let file_name = format!("{}.md", default_name.trim_matches('-').max("conversation"));

        let (tx, rx) = mpsc::channel();
        self.export_chat_rx = Some(rx);
        let repaint = ctx.clone();
        std::thread::spawn(move || {
            let saved = rfd::FileDialog::new()
                .set_file_name(&file_name)
                .add_filter("Markdown", &["md"])
                .save_file()
                .and_then(|path| {
                    fs::write(&path, md)
                        .ok()
                        .map(|_| path.display().to_string())
                });
            let _ = tx.send(saved);
            repaint.request_repaint();
        });
    }

    /// Validates preconditions BEFORE consuming `chat_draft` and `pending_attachments`,
    /// guaranteeing user input is never silently lost.
    pub fn submit_chat_composer(&mut self, ctx: &egui::Context) {
        if self.is_generating {
            return;
        }
        if self.chat_draft.trim().is_empty() && self.pending_attachments.is_empty() {
            return;
        }
        let Some(model) = self.active_model().cloned() else {
            self.attachment_notice = Some((
                "No model available. Add a local .gguf model or configure an external backend first."
                    .to_owned(),
                Instant::now(),
            ));
            return;
        };

        if self.state.backend_config.is_bundled() {
            match &self.backend_server.state {
                ServerLifecycleState::Starting { .. } | ServerLifecycleState::Stopping => {
                    self.attachment_notice = Some((
                        "Wait for bundled llama-server to finish loading before sending."
                            .to_owned(),
                        Instant::now(),
                    ));
                    return;
                }
                ServerLifecycleState::Stopped | ServerLifecycleState::Failed(_) => {
                    self.attachment_notice = Some((
                        "Bundled llama-server is stopped. Starting server now — retry once online."
                            .to_owned(),
                        Instant::now(),
                    ));
                    self.start_bundled_server(Some(&model.id));
                    return;
                }
                ServerLifecycleState::Running { .. }
                | ServerLifecycleState::ExternalRunning { .. } => {}
            }
        }

        // Warn (non-blocking) if images are attached to a local model without an mmproj projector.
        if self.state.backend_config.is_bundled()
            && self.pending_attachments.iter().any(|a| a.is_image())
            && !model.supports_vision()
        {
            self.attachment_notice = Some((
                format!(
                    "{} has no paired mmproj vision projector; image attachments may be ignored.",
                    model.name
                ),
                Instant::now(),
            ));
        }

        let text = std::mem::take(&mut self.chat_draft);
        let atts = std::mem::take(&mut self.pending_attachments);
        self.send_message(text, atts, ctx);
    }

    pub fn send_message(
        &mut self,
        text: String,
        attachments: Vec<AttachedFile>,
        ctx: &egui::Context,
    ) {
        let trimmed = text.trim().to_owned();
        if trimmed.is_empty() && attachments.is_empty() {
            return;
        }
        let Some(model) = self.active_model().cloned() else {
            return;
        };
        let conv_id = self.state.active_conversation_id.clone();
        let now = Local::now().timestamp_millis();
        let user_id = self.next_id("msg-user");

        let user_msg = ChatMessage {
            id: user_id,
            role: MessageRole::User,
            content: if trimmed.is_empty() {
                if attachments.iter().any(|a| a.is_image()) {
                    "Describe and analyze the attached image.".to_owned()
                } else {
                    "Analyze the attached file context.".to_owned()
                }
            } else {
                trimmed.clone()
            },
            reasoning: None,
            created_at_ms: now,
            model_id: None,
            model_name: None,
            attachments,
            stats: None,
            is_streaming: false,
            reasoning_words: 0,
            error: None,
        };

        let (history_for_req, sys_override) = {
            let Some(conv) = self
                .state
                .conversations
                .iter_mut()
                .find(|c| c.id == conv_id)
            else {
                return;
            };
            if conv.messages.is_empty() {
                if !trimmed.is_empty() {
                    let title: String = trimmed.chars().take(54).collect();
                    conv.title = if trimmed.chars().count() > 54 {
                        format!("{title}...")
                    } else {
                        title
                    };
                } else if let Some(first_att) = user_msg.attachments.first() {
                    let title = format!("Analyze {}", first_att.name);
                    conv.title = title.chars().take(54).collect();
                }
            }
            conv.messages.push(user_msg);
            conv.updated_at_ms = now;
            (conv.messages.clone(), conv.system_prompt_override.clone())
        };

        self.scroll_to_bottom_once = true;
        self.mark_conv_dirty(&conv_id);
        self.start_assistant_stream(conv_id, history_for_req, model, sys_override, ctx);
    }

    pub fn edit_and_resend_message(
        &mut self,
        msg_id: &str,
        new_content: String,
        ctx: &egui::Context,
    ) {
        if self.is_generating {
            return;
        }
        let trimmed = new_content.trim().to_owned();
        if trimmed.is_empty() {
            return;
        }
        let Some(model) = self.active_model().cloned() else {
            return;
        };
        let conv_id = self.state.active_conversation_id.clone();
        let (history, sys_override) = {
            let Some(conv) = self
                .state
                .conversations
                .iter_mut()
                .find(|c| c.id == conv_id)
            else {
                return;
            };
            let Some(pos) = conv.messages.iter().position(|m| m.id == msg_id) else {
                return;
            };
            for removed in &conv.messages[pos + 1..] {
                self.markdown_cache.invalidate(&removed.id);
                self.expanded_reasoning.remove(&removed.id);
            }
            self.markdown_cache.invalidate(msg_id);
            conv.messages[pos].content = trimmed;
            conv.messages.truncate(pos + 1);
            conv.updated_at_ms = Local::now().timestamp_millis();
            (conv.messages.clone(), conv.system_prompt_override.clone())
        };
        self.editing_msg_id = None;
        self.edit_msg_buffer.clear();
        self.scroll_to_bottom_once = true;
        self.mark_conv_dirty(&conv_id);
        self.start_assistant_stream(conv_id, history, model, sys_override, ctx);
    }

    pub fn regenerate_message(&mut self, msg_id: &str, ctx: &egui::Context) {
        if self.is_generating {
            return;
        }
        let Some(model) = self.active_model().cloned() else {
            return;
        };
        let conv_id = self.state.active_conversation_id.clone();
        let (truncated, sys_override) = {
            let Some(conv) = self
                .state
                .conversations
                .iter_mut()
                .find(|c| c.id == conv_id)
            else {
                return;
            };
            let Some(pos) = conv.messages.iter().position(|m| m.id == msg_id) else {
                return;
            };
            if pos == 0 {
                return;
            }
            for removed in &conv.messages[pos..] {
                self.markdown_cache.invalidate(&removed.id);
                self.expanded_reasoning.remove(&removed.id);
            }
            conv.messages.truncate(pos);
            (conv.messages.clone(), conv.system_prompt_override.clone())
        };
        self.scroll_to_bottom_once = true;
        self.mark_conv_dirty(&conv_id);
        self.start_assistant_stream(conv_id, truncated, model, sys_override, ctx);
    }

    pub fn delete_message(&mut self, msg_id: &str) {
        if self.is_generating {
            return;
        }
        self.markdown_cache.invalidate(msg_id);
        self.expanded_reasoning.remove(msg_id);
        let conv_id = self.state.active_conversation_id.clone();
        if let Some(conv) = self
            .state
            .conversations
            .iter_mut()
            .find(|c| c.id == conv_id)
        {
            conv.messages.retain(|m| m.id != msg_id);
            self.mark_conv_dirty(&conv_id);
        }
    }

    pub fn stop_generation(&mut self, by_user: bool) {
        let was_active = self.is_generating;
        if let Some(handle) = &self.stream_cancel {
            handle.cancel();
        }
        let mut dirty_cid: Option<String> = None;
        if let (Some(cid), Some(mid)) = (
            self.streaming_conv_id.as_deref(),
            self.streaming_msg_id.as_deref(),
        ) && let Some(conv) = self.state.conversations.iter_mut().find(|c| c.id == cid)
            && let Some(msg) = conv.messages.iter_mut().find(|m| m.id == mid)
        {
            msg.is_streaming = false;
            if msg.content.is_empty() && msg.reasoning.as_deref().unwrap_or("").is_empty() {
                msg.content = "(Generation stopped)".to_owned();
            }
            dirty_cid = Some(cid.to_owned());
        }
        self.is_generating = false;
        self.stream_started = None;
        self.stream_first_token = None;
        self.stream_chunks = 0;
        self.stream_rx = None;
        self.stream_cancel = None;
        self.streaming_conv_id = None;
        self.streaming_msg_id = None;
        if was_active {
            if by_user {
                self.append_log(LogLevel::Warn, "slot-0", "Generation stopped by user.");
            }
            if let Some(cid) = dirty_cid {
                self.mark_conv_dirty(&cid);
            } else {
                self.mark_dirty();
            }
        }
    }

    fn start_assistant_stream(
        &mut self,
        conv_id: String,
        history: Vec<ChatMessage>,
        model: LocalModel,
        system_prompt_override: Option<String>,
        ctx: &egui::Context,
    ) {
        if self.is_generating {
            self.stop_generation(false);
        }

        // Stamp with the actual running bundled model if one is active so metadata stays truthful
        let effective_model = if self.state.backend_config.is_bundled()
            && let Some(loaded_id) = self.backend_server.state.loaded_model_id()
            && let Some(loaded_m) = self.state.models.iter().find(|m| m.id == loaded_id)
        {
            loaded_m.clone()
        } else {
            model
        };

        let now = Local::now().timestamp_millis();
        let asst_id = self.next_id("msg-asst");
        let placeholder = ChatMessage {
            id: asst_id.clone(),
            role: MessageRole::Assistant,
            content: String::new(),
            reasoning: None,
            created_at_ms: now,
            model_id: Some(effective_model.id.clone()),
            model_name: Some(effective_model.name.clone()),
            attachments: Vec::new(),
            stats: None,
            is_streaming: true,
            reasoning_words: 0,
            error: None,
        };

        if let Some(conv) = self
            .state
            .conversations
            .iter_mut()
            .find(|c| c.id == conv_id)
        {
            conv.messages.push(placeholder);
            conv.updated_at_ms = now;
        }

        let (tx, rx) = mpsc::channel();
        let cancel = StreamCancelHandle::new();
        self.is_generating = true;
        self.stream_started = Some(Instant::now());
        self.stream_first_token = None;
        self.stream_chunks = 0;
        self.streaming_conv_id = Some(conv_id.clone());
        self.streaming_msg_id = Some(asst_id);
        self.stream_rx = Some(rx);
        self.stream_cancel = Some(cancel.clone());
        self.mark_conv_dirty(&conv_id);

        spawn_completion_stream(
            self.state.backend_config.clone(),
            effective_model,
            history,
            self.state.params.clone(),
            system_prompt_override,
            cancel,
            tx,
            ctx.clone(),
        );
    }

    pub fn start_connection_test(&mut self, ctx: &egui::Context) {
        if self.testing_connection {
            return;
        }
        self.testing_connection = true;
        let cfg = self.state.backend_config.clone();
        let (tx, rx) = mpsc::channel();
        self.conn_rx = Some(rx);
        let repaint = ctx.clone();
        std::thread::spawn(move || {
            let res = test_backend_connection(&cfg);
            let _ = tx.send(res);
            repaint.request_repaint();
        });
    }

    fn sync_discovered_models(&mut self, discovered: &[String]) {
        if discovered.is_empty() {
            return;
        }
        for m in &mut self.state.models {
            if discovered.iter().any(|d| d == &m.id) {
                m.status = ModelStatus::Loaded;
                m.last_used = "Live on server".to_owned();
            } else if m.status == ModelStatus::Loaded {
                m.status = ModelStatus::Idle;
            }
        }
        for id in discovered.iter().take(40) {
            if !self.state.models.iter().any(|m| &m.id == id) {
                self.state.models.insert(
                    0,
                    LocalModel {
                        id: id.clone(),
                        name: id.clone(),
                        family: "External".to_owned(),
                        format: "HTTP".to_owned(),
                        quantization: "Live".to_owned(),
                        parameters: String::new(),
                        size_gb: 0.0,
                        vram_estimate_gb: 0.0,
                        max_context: self.state.params.context_length,
                        default_context: self.state.params.context_length,
                        status: ModelStatus::Loaded,
                        file_path: format!("{}/v1/models", self.state.backend_config.base_url),
                        mmproj_path: None,
                        layers: 40,
                        notes: "Discovered live from GET /v1/models.".to_owned(),
                        last_used: "Live on server".to_owned(),
                    },
                );
            }
        }
        self.refresh_model_exists_cache();
        self.mark_dirty();
    }

    fn detect_gpu_info_async(&mut self, ctx: &egui::Context) {
        let (tx, rx) = mpsc::channel();
        self.gpu_info_rx = Some(rx);
        let repaint = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(query_live_gpu_info());
            repaint.request_repaint();
        });
    }

    fn poll_vram_async(&mut self, ctx: &egui::Context) {
        if !is_live_gpu_telemetry_available() {
            return;
        }
        self.last_vram_poll = Some(Instant::now());
        let (tx, rx) = mpsc::channel();
        self.vram_rx = Some(rx);
        let repaint = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(query_live_vram_gb());
            repaint.request_repaint();
        });
    }

    fn drain_background_events(&mut self, ctx: &egui::Context) {
        // Persistence write errors (never silently swallow disk errors)
        for err in self.persistence.drain_errors() {
            self.append_log(LogLevel::Error, "storage", &err);
        }

        // Async GPU identity detection
        if let Some(rx) = &self.gpu_info_rx {
            match rx.try_recv() {
                Ok(info) => {
                    if let Some((gpu_name, total_gb)) = info {
                        let placeholder = self.state.hardware.gpu_name.is_empty()
                            || self.state.hardware.gpu_name == DETECTING_GPU_PLACEHOLDER
                            || self.state.hardware.gpu_name == "Detecting NVIDIA GPU..."
                            || self.state.hardware.gpu_name == "Detecting Apple GPU..."
                            || self.state.hardware.gpu_name == "Local GPU";
                        if placeholder || self.state.hardware.gpu_name != gpu_name {
                            self.state.hardware.gpu_name = gpu_name;
                            self.state.hardware.vram_gb = total_gb;
                            self.hw_vram_input = format!("{:.0}", self.state.hardware.vram_gb);
                            self.mark_dirty();
                        }
                    } else if self.state.hardware.gpu_name == DETECTING_GPU_PLACEHOLDER
                        || self.state.hardware.gpu_name == "Detecting NVIDIA GPU..."
                        || self.state.hardware.gpu_name == "Detecting Apple GPU..."
                    {
                        self.state.hardware.gpu_name = "Local GPU".to_owned();
                    }
                    self.gpu_info_rx = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => self.gpu_info_rx = None,
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }

        // 0. Bundled llama-server supervisor events
        let backend_events = self.backend_server.drain_events();
        for ev in backend_events {
            match ev {
                BackendEvent::Log {
                    level,
                    source,
                    message,
                } => {
                    self.append_log(level, &source, &message);
                }
                BackendEvent::StateChanged {
                    state: next_state, ..
                } => match next_state {
                    ServerLifecycleState::Starting { ref model_id, .. } => {
                        self.server_online = Some(false);
                        self.state.server_config.running = false;
                        for m in &mut self.state.models {
                            if &m.id == model_id {
                                m.status = ModelStatus::Loading;
                            } else if m.status == ModelStatus::Loaded
                                || m.status == ModelStatus::Loading
                            {
                                m.status = ModelStatus::Idle;
                            }
                        }
                    }
                    ServerLifecycleState::Running { ref model_id, .. } => {
                        self.server_online = Some(true);
                        self.state.server_config.running = true;
                        for m in &mut self.state.models {
                            if &m.id == model_id {
                                m.status = ModelStatus::Loaded;
                                m.last_used = "Live on bundled server".to_owned();
                            } else if m.status == ModelStatus::Loaded
                                || m.status == ModelStatus::Loading
                            {
                                m.status = ModelStatus::Idle;
                            }
                        }
                        self.poll_vram_async(ctx);
                        self.mark_dirty();
                    }
                    ServerLifecycleState::ExternalRunning {
                        ref discovered_models,
                    } => {
                        self.server_online = Some(true);
                        self.state.server_config.running = true;
                        self.sync_discovered_models(discovered_models);
                        self.poll_vram_async(ctx);
                    }
                    ServerLifecycleState::Stopping
                    | ServerLifecycleState::Stopped
                    | ServerLifecycleState::Failed(_) => {
                        if self.state.backend_config.is_bundled() {
                            self.server_online = Some(false);
                            self.state.server_config.running = false;
                            for m in &mut self.state.models {
                                if m.status == ModelStatus::Loaded
                                    || m.status == ModelStatus::Loading
                                {
                                    m.status = ModelStatus::Idle;
                                }
                            }
                            self.poll_vram_async(ctx);
                        }
                    }
                },
            }
        }

        // 1. Live VRAM reading
        if let Some(rx) = &self.vram_rx {
            match rx.try_recv() {
                Ok(reading) => {
                    if let Some((used, total)) = reading {
                        self.live_vram_gb = Some(used);
                        if !self.vram_input_focused
                            && (self.state.hardware.vram_gb - total).abs() > 0.5
                            && total >= 4.0
                        {
                            self.state.hardware.vram_gb = total.round();
                            self.hw_vram_input = format!("{:.0}", self.state.hardware.vram_gb);
                        }
                        if self.telemetry.len() == 1
                            && self.telemetry.front().is_some_and(|t| t.vram_gb == 0.0)
                        {
                            if let Some(front) = self.telemetry.front_mut() {
                                front.vram_gb = used;
                            }
                        } else {
                            self.record_vram_telemetry(used);
                        }
                    }
                    self.vram_rx = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.vram_rx = None;
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        let is_focused = ctx.input(|i| i.viewport().focused != Some(false));
        let vram_due = self
            .last_vram_poll
            .is_none_or(|t| t.elapsed() >= Duration::from_secs(6));
        if is_focused && is_live_gpu_telemetry_available() && self.vram_rx.is_none() && vram_due {
            self.poll_vram_async(ctx);
        }

        // 2. Backend connection test result
        if let Some(rx) = &self.conn_rx {
            match rx.try_recv() {
                Ok(res) => {
                    self.testing_connection = false;
                    self.server_online = Some(res.ok);
                    self.state.server_config.running = res.ok;
                    if res.ok {
                        self.sync_discovered_models(&res.discovered_models);
                    }
                    let lvl = if res.ok {
                        LogLevel::Info
                    } else {
                        LogLevel::Error
                    };
                    self.append_log(lvl, "backend", &res.message);
                    self.connection_result = Some(res);
                    self.conn_rx = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.testing_connection = false;
                    self.conn_rx = None;
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }

        // 3. Async file picker / dropped file attachments
        let mut attach_outcome: Option<(Vec<AttachedFile>, Vec<String>)> = None;
        if let Some(rx) = &self.attach_rx {
            match rx.try_recv() {
                Ok(res) => {
                    attach_outcome = Some(res);
                    self.attach_rx = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.attach_rx = None;
                    let msg = "File picker closed unexpectedly.".to_owned();
                    self.append_log(LogLevel::Warn, "attach", &msg);
                    self.attachment_notice = Some((msg, Instant::now()));
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if let Some((files, warnings)) = attach_outcome {
            if !files.is_empty() {
                self.pending_attachments.extend(files);
                self.cached_ctx_estimate = None;
            }
            if !warnings.is_empty() {
                let summary = warnings.join(" ");
                self.append_log(LogLevel::Warn, "attach", &summary);
                self.attachment_notice = Some((summary, Instant::now()));
            }
        }

        // 4. Async Browse GGUF / Binary / Model Dir results
        if let Some(rx) = &self.browse_model_rx {
            match rx.try_recv() {
                Ok(picked) => {
                    if let Some((name, path, _size_gb)) = picked {
                        self.add_quant = infer_quant_from_name(&name);
                        self.add_name = name;
                        self.add_path = path;
                    }
                    self.browse_model_rx = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => self.browse_model_rx = None,
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if let Some(rx) = &self.browse_binary_rx {
            match rx.try_recv() {
                Ok(picked) => {
                    if let Some(path) = picked {
                        self.state.backend_config.binary_path = path;
                        self.mark_dirty();
                    }
                    self.browse_binary_rx = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => self.browse_binary_rx = None,
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        let mut picked_model_dir: Option<String> = None;
        if let Some(rx) = &self.browse_dir_rx {
            match rx.try_recv() {
                Ok(picked) => {
                    picked_model_dir = picked;
                    self.browse_dir_rx = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => self.browse_dir_rx = None,
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if let Some(dir) = picked_model_dir {
            self.add_model_dir(dir, ctx);
        }

        // 5. Async model scan
        let mut boot_after_scan = false;
        if let Some(rx) = &self.scan_models_rx {
            match rx.try_recv() {
                Ok((found, auto_boot)) => {
                    self.scanning_models = false;
                    let loaded_id = self
                        .backend_server
                        .state
                        .loaded_model_id()
                        .map(String::from);
                    let pruned = prune_missing_local_models(
                        &mut self.state.models,
                        !self.state.backend_config.is_bundled(),
                    );
                    let added = merge_scanned_models(
                        &mut self.state.models,
                        found,
                        &self.state.dismissed_model_paths,
                    );
                    if let Some(lid) = loaded_id {
                        for m in &mut self.state.models {
                            if m.id == lid && self.backend_server.state.is_running() {
                                m.status = ModelStatus::Loaded;
                            } else if m.id == lid && self.backend_server.state.is_starting() {
                                m.status = ModelStatus::Loading;
                            }
                        }
                    }
                    if !self
                        .state
                        .models
                        .iter()
                        .any(|m| m.id == self.selected_model_id)
                    {
                        self.selected_model_id = self
                            .state
                            .models
                            .first()
                            .map(|m| m.id.clone())
                            .unwrap_or_default();
                    }
                    self.refresh_model_exists_cache();
                    self.append_log(
                        LogLevel::Info,
                        "registry",
                        &format!(
                            "Scanned model directories: {} model(s) ready ({added} newly registered).",
                            self.state.models.len()
                        ),
                    );
                    if added > 0 || pruned {
                        self.mark_dirty();
                    }
                    boot_after_scan = auto_boot && !self.state.models.is_empty();
                    self.scan_models_rx = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.scanning_models = false;
                    self.scan_models_rx = None;
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if boot_after_scan && self.state.backend_config.is_bundled() {
            self.start_bundled_server(None);
        }

        // 6. Async export results
        if let Some(rx) = &self.export_logs_rx {
            match rx.try_recv() {
                Ok(saved) => {
                    if let Some(path) = saved {
                        self.append_log(
                            LogLevel::Info,
                            "server",
                            &format!("Exported logs to {path}."),
                        );
                    }
                    self.export_logs_rx = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => self.export_logs_rx = None,
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if let Some(rx) = &self.export_chat_rx {
            match rx.try_recv() {
                Ok(saved) => {
                    if let Some(path) = saved {
                        self.append_log(
                            LogLevel::Info,
                            "chat",
                            &format!("Exported conversation to {path}."),
                        );
                    }
                    self.export_chat_rx = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => self.export_chat_rx = None,
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }

        // 7. Streaming chat deltas
        let mut events = Vec::new();
        let mut stream_disconnected = false;
        if let Some(rx) = &self.stream_rx {
            loop {
                match rx.try_recv() {
                    Ok(ev) => events.push(ev),
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        stream_disconnected = true;
                        break;
                    }
                }
            }
        }

        if !events.is_empty() || stream_disconnected {
            let mut finished = stream_disconnected;
            let mut done_stats: Option<crate::types::GenerationStats> = None;
            let mut stream_model_id: Option<String> = None;
            let mut stream_err: Option<String> = None;
            let mut finished_conv_id: Option<String> = None;

            if let (Some(cid), Some(mid)) = (
                self.streaming_conv_id.as_deref(),
                self.streaming_msg_id.as_deref(),
            ) && let Some(conv) = self.state.conversations.iter_mut().find(|c| c.id == cid)
                && let Some(msg) = conv.messages.iter_mut().find(|m| m.id == mid)
            {
                stream_model_id = msg.model_id.clone();
                finished_conv_id = Some(cid.to_owned());
                let mut reasoning_changed = false;
                for ev in events {
                    match ev {
                        StreamEvent::ReasoningDelta(delta) => {
                            if self.stream_first_token.is_none() {
                                self.stream_first_token = Some(Instant::now());
                            }
                            self.stream_chunks += 1;
                            msg.reasoning
                                .get_or_insert_with(String::new)
                                .push_str(&delta);
                            reasoning_changed = true;
                        }
                        StreamEvent::ContentDelta(delta) => {
                            if self.stream_first_token.is_none() {
                                self.stream_first_token = Some(Instant::now());
                            }
                            self.stream_chunks += 1;
                            msg.content.push_str(&delta);
                        }
                        StreamEvent::Done(stats) => {
                            msg.is_streaming = false;
                            msg.stats = Some(stats.clone());
                            done_stats = Some(stats);
                            finished = true;
                        }
                        StreamEvent::Stopped => {
                            msg.is_streaming = false;
                            if msg.content.is_empty()
                                && msg.reasoning.as_deref().unwrap_or("").is_empty()
                            {
                                msg.content = "(Generation stopped)".to_owned();
                            }
                            finished = true;
                        }
                        StreamEvent::Error(err) => {
                            msg.is_streaming = false;
                            msg.error = Some(err.clone());
                            stream_err = Some(err);
                            finished = true;
                        }
                    }
                }
                if reasoning_changed {
                    msg.reasoning_words = msg
                        .reasoning
                        .as_deref()
                        .map(|r| r.split_whitespace().count())
                        .unwrap_or(0);
                }
                if stream_disconnected && msg.is_streaming {
                    msg.is_streaming = false;
                }
            }

            if let Some(stats) = done_stats {
                let model_id = stream_model_id.unwrap_or_else(|| "local-model".to_owned());
                let reason_note = stats
                    .finish_reason
                    .as_deref()
                    .map(|r| format!(" finish={r}"))
                    .unwrap_or_default();
                let lvl = if stats.finish_reason.as_deref() == Some("length") {
                    LogLevel::Warn
                } else {
                    LogLevel::Inference
                };
                self.append_log(
                    lvl,
                    "slot-0",
                    &format!(
                        "POST /v1/chat/completions model={} prompt={}t eval={}t speed={:.1} tok/s ttft={}ms{reason_note}",
                        model_id,
                        stats.prompt_tokens,
                        stats.completion_tokens,
                        stats.tokens_per_sec,
                        stats.time_to_first_token_ms
                    ),
                );
                while self.telemetry.len() >= 20 {
                    self.telemetry.pop_front();
                }
                self.telemetry.push_back(TelemetryPoint {
                    time: short_time_string(),
                    tokens_per_sec: stats.tokens_per_sec,
                    vram_gb: self.displayed_vram_gb(),
                });
            }

            if let Some(err) = stream_err {
                self.append_log(LogLevel::Error, "slot-0", &err);
            }

            if finished {
                self.is_generating = false;
                self.stream_started = None;
                self.stream_first_token = None;
                self.stream_chunks = 0;
                self.stream_rx = None;
                self.stream_cancel = None;
                self.streaming_conv_id = None;
                self.streaming_msg_id = None;
                if let Some(cid) = finished_conv_id {
                    self.mark_conv_dirty(&cid);
                } else {
                    self.mark_dirty();
                }
            }
        }

        // 8. Clear expired "Copied" badge & attachment notice
        if self
            .copied_key
            .as_ref()
            .is_some_and(|(_, t)| t.elapsed() >= Duration::from_millis(1600))
        {
            self.copied_key = None;
        }
        if self
            .attachment_notice
            .as_ref()
            .is_some_and(|(_, t)| t.elapsed() >= Duration::from_secs(5))
        {
            self.attachment_notice = None;
        }
    }

    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        let narrow = ctx.screen_rect().width() < 1060.0;
        if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::N)) {
            self.create_conversation(None);
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::B)) {
            self.sidebar_open = !self.sidebar_open;
            if self.sidebar_open && narrow {
                self.inspector_open = false;
            }
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::I)) {
            self.inspector_open = !self.inspector_open;
            if self.inspector_open && narrow {
                self.sidebar_open = false;
            }
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Num1)) {
            self.view = AppView::Chat;
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Num2)) {
            self.view = AppView::Models;
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Num3)) {
            self.view = AppView::Server;
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Num4)) {
            self.view = AppView::Backend;
        }
        let modal_or_inline_edit = self.renaming_conv_id.is_some()
            || self.editing_msg_id.is_some()
            || self.add_model_open
            || self.confirm_delete_conv_id.is_some();
        if self.is_generating
            && !modal_or_inline_edit
            && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape))
        {
            self.stop_generation(true);
        }
    }

    fn render_nav_rail(&mut self, ctx: &egui::Context, p: Palette) {
        egui::SidePanel::left("kiln_nav_rail")
            .exact_width(56.0)
            .resizable(false)
            .frame(Frame::new().fill(p.bg_rail).inner_margin(Margin {
                left: 0,
                right: 0,
                top: 10,
                bottom: 12,
            }))
            .show_separator_line(true)
            .show(ctx, |ui| {
                ui.vertical_centered(|ui| {
                    let brand_resp = draw_kiln_glyph(ui, 34.0, p, self.state.theme).on_hover_text(
                        format!("{APP_NAME} — Local Model Studio\nRight-click to replay intro"),
                    );
                    if brand_resp.clicked() {
                        self.view = AppView::Chat;
                    } else if brand_resp.secondary_clicked() {
                        self.startup_intro.restart();
                    }

                    ui.add_space(16.0);

                    let nav_items = [
                        (
                            AppView::Chat,
                            Icon::Chat,
                            format!("Chat ({CMD_KEY_PREFIX}1)"),
                        ),
                        (
                            AppView::Models,
                            Icon::Models,
                            format!("Models ({CMD_KEY_PREFIX}2)"),
                        ),
                        (
                            AppView::Server,
                            Icon::Server,
                            format!("Server ({CMD_KEY_PREFIX}3)"),
                        ),
                        (
                            AppView::Backend,
                            Icon::Backend,
                            format!("Backend ({CMD_KEY_PREFIX}4)"),
                        ),
                    ];

                    for (tab_view, icon, tooltip) in nav_items {
                        let active = self.view == tab_view;
                        let (row_rect, resp) =
                            ui.allocate_exact_size(Vec2::new(56.0, 42.0), Sense::click());
                        let resp = resp
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .on_hover_text(tooltip);

                        let btn_rect =
                            egui::Rect::from_center_size(row_rect.center(), Vec2::splat(36.0));
                        if active {
                            ui.painter().rect_filled(
                                btn_rect,
                                CornerRadius::same(9),
                                p.accent_tint,
                            );
                            let indicator = egui::Rect::from_min_max(
                                egui::pos2(row_rect.left(), row_rect.center().y - 10.0),
                                egui::pos2(row_rect.left() + 3.0, row_rect.center().y + 10.0),
                            );
                            ui.painter().rect_filled(
                                indicator,
                                CornerRadius {
                                    nw: 0,
                                    sw: 0,
                                    ne: 2,
                                    se: 2,
                                },
                                p.accent,
                            );
                        } else if resp.hovered() {
                            ui.painter()
                                .rect_filled(btn_rect, CornerRadius::same(9), p.bg_subtle);
                        }

                        let icon_col = if active {
                            p.accent
                        } else if resp.hovered() {
                            p.text_primary
                        } else {
                            p.text_muted
                        };
                        let icon_rect =
                            egui::Rect::from_center_size(row_rect.center(), Vec2::splat(19.0));
                        paint_icon(ui.painter(), icon_rect, icon, icon_col);

                        if resp.clicked() {
                            self.view = tab_view;
                        }
                        ui.add_space(2.0);
                    }
                });

                ui.with_layout(Layout::bottom_up(Align::Center), |ui| {
                    let (theme_icon, theme_tip) = match self.state.theme {
                        ThemeMode::Dark => (Icon::Sun, "Switch to Light theme"),
                        ThemeMode::Light => (Icon::Moon, "Switch to Dark theme"),
                    };
                    if icon_button(ui, theme_icon, 34.0, false, p.text_muted, p)
                        .on_hover_text(theme_tip)
                        .clicked()
                    {
                        self.state.theme = match self.state.theme {
                            ThemeMode::Light => ThemeMode::Dark,
                            ThemeMode::Dark => ThemeMode::Light,
                        };
                        self.mark_dirty();
                    }

                    ui.add_space(10.0);

                    let vram_used = self.displayed_vram_gb();
                    let vram_total = self.state.hardware.vram_gb.max(1.0);
                    let vram_tip = format!(
                        "{}\n{:.1} / {:.0} GB VRAM — click to inspect models",
                        self.state.hardware.gpu_name, vram_used, vram_total
                    );
                    let lbl_resp = ui
                        .add(
                            egui::Label::new(
                                RichText::new(format!("{vram_used:.1}/{vram_total:.0}G"))
                                    .font(font_mono(10.0))
                                    .color(p.text_muted),
                            )
                            .sense(Sense::click()),
                        )
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text(&vram_tip);
                    if lbl_resp.clicked() {
                        self.view = AppView::Models;
                    }

                    ui.add_space(2.0);
                    if vertical_vram_gauge(ui, vram_used / vram_total, p)
                        .on_hover_text(&vram_tip)
                        .clicked()
                    {
                        self.view = AppView::Models;
                    }

                    ui.add_space(10.0);

                    let (status_tip, status_col, status_dest) =
                        if self.state.backend_config.is_bundled() {
                            match &self.backend_server.state {
                                ServerLifecycleState::Starting { .. } => {
                                    ("Bundled server starting...", p.status_warn, AppView::Server)
                                }
                                ServerLifecycleState::Running { .. } => {
                                    ("Bundled llama-server online", p.status_ok, AppView::Server)
                                }
                                ServerLifecycleState::ExternalRunning { .. } => {
                                    ("Attached to running server", p.status_ok, AppView::Server)
                                }
                                ServerLifecycleState::Stopping => (
                                    "Stopping bundled server...",
                                    p.text_secondary,
                                    AppView::Server,
                                ),
                                ServerLifecycleState::Failed(_) => (
                                    "Bundled server error — click for details",
                                    p.status_err,
                                    AppView::Server,
                                ),
                                ServerLifecycleState::Stopped => {
                                    ("Bundled server stopped", p.text_muted, AppView::Server)
                                }
                            }
                        } else {
                            match self.server_online {
                                Some(true) => {
                                    ("External backend online", p.status_ok, AppView::Backend)
                                }
                                Some(false) => {
                                    ("External backend offline", p.status_err, AppView::Backend)
                                }
                                None => (
                                    "External backend not checked",
                                    p.text_muted,
                                    AppView::Backend,
                                ),
                            }
                        };

                    let (dot_rect, dot_resp) =
                        ui.allocate_exact_size(Vec2::splat(24.0), Sense::click());
                    let dot_resp = dot_resp
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text(status_tip);
                    if dot_resp.hovered() {
                        ui.painter()
                            .circle_filled(dot_rect.center(), 10.0, p.bg_subtle);
                    }
                    ui.painter().circle_filled(
                        dot_rect.center(),
                        6.5,
                        status_col.gamma_multiply(0.24),
                    );
                    ui.painter()
                        .circle_filled(dot_rect.center(), 3.6, status_col);
                    if dot_resp.clicked() {
                        self.view = status_dest;
                    }
                });
            });
    }

    fn intro_status_line(&self) -> String {
        let gpu = self.state.hardware.gpu_name.trim();
        let engine = if self.state.backend_config.is_bundled() {
            match &self.backend_server.state {
                ServerLifecycleState::Starting { .. } => "IGNITING LOCAL ENGINE",
                ServerLifecycleState::Running { .. }
                | ServerLifecycleState::ExternalRunning { .. } => "LOCAL ENGINE ONLINE",
                ServerLifecycleState::Failed(_) => "AWAITING MODEL",
                ServerLifecycleState::Stopping => "STOPPING ENGINE",
                ServerLifecycleState::Stopped => "STANDBY",
            }
        } else {
            match self.server_online {
                Some(true) => "EXTERNAL BACKEND ONLINE",
                Some(false) => "EXTERNAL BACKEND OFFLINE",
                None => "CONNECTING TO BACKEND",
            }
        };
        if gpu.is_empty() {
            engine.to_owned()
        } else {
            format!("{}  ·  {}", gpu.to_uppercase(), engine)
        }
    }
}

impl eframe::App for KilnApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.drain_background_events(ctx);
        if !self.startup_intro.is_active() {
            self.handle_shortcuts(ctx);
        }
        self.flush_save_if_dirty(false);

        if self.applied_theme != Some(self.state.theme) {
            self.palette = apply_theme(ctx, self.state.theme);
            self.applied_theme = Some(self.state.theme);
        }
        let palette = self.palette;

        self.render_nav_rail(ctx, palette);

        match self.view {
            AppView::Chat => chat::render_chat_view(ctx, self, palette),
            AppView::Models => models::render_models_view(ctx, self, palette),
            AppView::Server => server::render_server_view(ctx, self, palette),
            AppView::Backend => backend::render_backend_view(ctx, self, palette),
        }

        if self.startup_intro.is_active() {
            let status_line = self.intro_status_line();
            self.startup_intro
                .render(ctx, palette, self.state.theme, &status_line);
        }

        if self.is_generating
            || self.testing_connection
            || self.scanning_models
            || self.backend_server.state.is_starting()
            || matches!(self.backend_server.state, ServerLifecycleState::Stopping)
        {
            ctx.request_repaint_after(Duration::from_millis(80));
        } else if self.copied_key.is_some()
            || self.attachment_notice.is_some()
            || self.state_dirty_since.is_some()
        {
            ctx.request_repaint_after(Duration::from_millis(250));
        } else if is_live_gpu_telemetry_available()
            && ctx.input(|i| i.viewport().focused != Some(false))
        {
            ctx.request_repaint_after(Duration::from_secs(6));
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.stop_generation(false);
        self.backend_server.shutdown_blocking();
        self.flush_save_if_dirty(true);
        self.persistence.shutdown();
    }
}
