use std::collections::{HashSet, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;
use std::time::Duration;

use chrono::Local;

use crate::client::{expand_tilde, query_live_gpu_info, scan_local_gguf_models_in};
use crate::gguf::{
    estimate_vram_gb, find_sibling_mmproj, parse_gguf_header, total_gguf_size_bytes,
};
use crate::types::{
    BackendConfig, Conversation, HardwareProfile, KvCacheQuant, LocalModel, LogLevel, ModelStatus,
    PersistedState, RuntimeLogEntry, SamplingParams, ServerConfig, TelemetryPoint, ThemeMode,
    default_model_dirs,
};

pub const APP_NAME: &str = "Kiln";
static NEXT_CONV_SEQ: AtomicU64 = AtomicU64::new(1);

pub struct PromptPreset {
    pub label: &'static str,
    pub prompt: &'static str,
}

pub const SYSTEM_PROMPT_PRESETS: &[PromptPreset] = &[
    PromptPreset {
        label: "Default assistant",
        prompt: "You are a concise, technically accurate local assistant running directly on the user machine. Give direct answers with minimal filler and concrete code examples when asked.",
    },
    PromptPreset {
        label: "Code architect",
        prompt: "You are a senior systems and full-stack engineer. Favor typed interfaces, explicit error handling, and clean idiomatic code. Explain trade-offs briefly before writing code.",
    },
    PromptPreset {
        label: "Concise technical",
        prompt: "Answer in brief, factual bullet points or minimal code snippets. Omit preamble and closing remarks.",
    },
    PromptPreset {
        label: "Reasoning verifier",
        prompt: "Check assumptions step by step, verify edge cases, and state clearly if any constraint or premise is ambiguous.",
    },
];

pub fn default_sampling_params() -> SamplingParams {
    SamplingParams {
        system_prompt: SYSTEM_PROMPT_PRESETS[0].prompt.to_owned(),
        temperature: 0.6,
        top_p: 0.95,
        top_k: 20,
        repeat_penalty: 1.05,
        max_tokens: 8192,
        context_length: 16_384,
        seed: String::new(),
        stop_sequences: String::new(),
        gpu_layers: 40,
        flash_attention: true,
        kv_cache_quant: KvCacheQuant::Q8_0,
        enable_reasoning: true,
        lazy_mmap: true,
    }
}

pub fn initial_server_config() -> ServerConfig {
    ServerConfig {
        host: "127.0.0.1".to_owned(),
        port: 8080,
        running: false,
        cors_enabled: true,
        parallel_slots: 1,
    }
}

#[cfg(target_os = "macos")]
fn detect_system_ram_gb() -> f32 {
    if let Ok(output) = std::process::Command::new("sysctl")
        .args(["-n", "hw.memsize"])
        .output()
        && output.status.success()
        && let Ok(bytes) = String::from_utf8_lossy(&output.stdout)
            .trim()
            .parse::<f64>()
    {
        return (bytes / 1_073_741_824.0).round().max(4.0) as f32;
    }
    16.0
}

#[cfg(not(target_os = "macos"))]
fn detect_system_ram_gb() -> f32 {
    if let Ok(raw) = fs::read_to_string("/proc/meminfo") {
        for line in raw.lines() {
            if let Some(rest) = line.strip_prefix("MemTotal:")
                && let Some(kb_str) = rest.split_whitespace().next()
                && let Ok(kb) = kb_str.parse::<f64>()
            {
                return (kb / 1_048_576.0).round().max(4.0) as f32;
            }
        }
    }
    16.0
}

#[cfg(target_os = "macos")]
fn detect_cpu_name() -> String {
    if let Ok(output) = std::process::Command::new("sysctl")
        .args(["-n", "machdep.cpu.brand_string"])
        .output()
        && output.status.success()
    {
        let brand = String::from_utf8_lossy(&output.stdout).trim().to_owned();
        if !brand.is_empty() {
            return brand;
        }
    }
    let threads = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(8);
    format!("{threads}-thread Apple CPU")
}

#[cfg(not(target_os = "macos"))]
fn detect_cpu_name() -> String {
    if let Ok(raw) = fs::read_to_string("/proc/cpuinfo") {
        for line in raw.lines() {
            if let Some(rest) = line.strip_prefix("model name")
                && let Some((_, val)) = rest.split_once(':')
            {
                let trimmed = val.trim();
                if !trimmed.is_empty() {
                    return trimmed.to_owned();
                }
            }
        }
    }
    let threads = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(8);
    format!("{threads}-thread CPU")
}

pub const DETECTING_GPU_PLACEHOLDER: &str = if cfg!(target_os = "macos") {
    "Detecting Apple GPU..."
} else {
    "Detecting NVIDIA GPU..."
};

pub fn initial_hardware_profile_fast() -> HardwareProfile {
    let system_ram_gb = detect_system_ram_gb();
    let vram_gb = if cfg!(target_os = "macos") {
        (system_ram_gb * 0.75).round().max(4.0)
    } else {
        8.0
    };
    HardwareProfile {
        gpu_name: DETECTING_GPU_PLACEHOLDER.to_owned(),
        vram_gb,
        system_ram_gb,
        cpu_name: detect_cpu_name(),
    }
}

#[allow(dead_code)]
pub fn initial_hardware_profile() -> HardwareProfile {
    let (gpu_name, vram_gb) =
        query_live_gpu_info().unwrap_or_else(|| ("Local GPU".to_owned(), 8.0));
    HardwareProfile {
        gpu_name,
        vram_gb,
        system_ram_gb: detect_system_ram_gb(),
        cpu_name: detect_cpu_name(),
    }
}

pub fn initial_backend_config() -> BackendConfig {
    BackendConfig {
        managed_server: true,
        binary_path: String::new(),
        base_url: "http://127.0.0.1:8080".to_owned(),
        api_key: String::new(),
        timeout_ms: 120_000,
        probe_timeout_ms: 8_000,
        llama_extensions: true,
    }
}

pub fn initial_logs() -> VecDeque<RuntimeLogEntry> {
    let mut logs = VecDeque::with_capacity(512);
    logs.push_back(RuntimeLogEntry {
        id: "log-boot-1".to_owned(),
        timestamp: now_time_string(),
        level: LogLevel::Info,
        source: "runtime".to_owned(),
        message: "Kiln initialized.".to_owned(),
    });
    logs
}

pub fn initial_telemetry() -> VecDeque<TelemetryPoint> {
    let mut pts = VecDeque::with_capacity(24);
    pts.push_back(TelemetryPoint {
        time: short_time_string(),
        tokens_per_sec: 0.0,
        vram_gb: 0.0,
    });
    pts
}

pub fn now_time_string() -> String {
    Local::now().format("%H:%M:%S").to_string()
}

pub fn short_time_string() -> String {
    Local::now().format("%H:%M").to_string()
}

fn config_dir_path() -> Option<PathBuf> {
    dirs::config_dir().map(|d| d.join("kiln"))
}

fn state_file_path() -> Option<PathBuf> {
    config_dir_path().map(|d| d.join("state.json"))
}

fn chats_dir_path() -> Option<PathBuf> {
    config_dir_path().map(|d| d.join("chats"))
}

#[cfg(unix)]
fn set_dir_permissions_private(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o700));
}

#[cfg(not(unix))]
fn set_dir_permissions_private(_path: &Path) {}

#[cfg(unix)]
fn set_file_permissions_private(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o600));
}

#[cfg(not(unix))]
fn set_file_permissions_private(_path: &Path) {}

fn atomic_write_private(path: &Path, content: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create directory {}: {e}", parent.display()))?;
        set_dir_permissions_private(parent);
    }
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, content).map_err(|e| format!("Failed to write {}: {e}", tmp.display()))?;
    set_file_permissions_private(&tmp);
    fs::rename(&tmp, path).map_err(|e| format!("Failed to replace {}: {e}", path.display()))?;
    Ok(())
}

fn chat_file_stem(id: &str) -> String {
    let cleaned: String = id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if cleaned.is_empty() {
        "chat".to_owned()
    } else {
        cleaned
    }
}

fn load_chats_from_dir(dir: &Path) -> Vec<Conversation> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut chats = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        let Ok(raw) = fs::read_to_string(&path) else {
            continue;
        };
        if let Ok(mut conv) = serde_json::from_str::<Conversation>(&raw) {
            for msg in &mut conv.messages {
                msg.is_streaming = false;
                msg.refresh_cached_metrics();
            }
            chats.push(conv);
        }
    }
    chats.sort_by(|a, b| {
        b.updated_at_ms
            .cmp(&a.updated_at_ms)
            .then_with(|| b.created_at_ms.cmp(&a.created_at_ms))
            .then_with(|| a.id.cmp(&b.id))
    });
    chats
}

fn save_dirty_chats_to_dir(
    dir: &Path,
    dirty_conversations: &[Conversation],
    deleted_ids: &[String],
    all_active_ids: Option<&HashSet<String>>,
) -> Result<(), String> {
    fs::create_dir_all(dir)
        .map_err(|e| format!("Failed to create chats dir {}: {e}", dir.display()))?;
    set_dir_permissions_private(dir);

    for conv in dirty_conversations {
        let file_name = format!("{}.json", chat_file_stem(&conv.id));
        let path = dir.join(&file_name);
        let json = serde_json::to_string_pretty(conv)
            .map_err(|e| format!("Failed to serialize conversation {}: {e}", conv.id))?;
        atomic_write_private(&path, json.as_bytes())?;
    }

    for del_id in deleted_ids {
        let file_name = format!("{}.json", chat_file_stem(del_id));
        let path = dir.join(&file_name);
        if path.exists() {
            let _ = fs::remove_file(&path);
        }
    }

    if let Some(active_ids) = all_active_ids
        && let Ok(entries) = fs::read_dir(dir)
    {
        let active_files: HashSet<String> = active_ids
            .iter()
            .map(|id| format!("{}.json", chat_file_stem(id)))
            .collect();
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            if path.extension().and_then(|e| e.to_str()) != Some("json") {
                continue;
            }
            if let Some(name) = path.file_name().and_then(|n| n.to_str())
                && !active_files.contains(name)
            {
                let _ = fs::remove_file(&path);
            }
        }
    }
    Ok(())
}

pub fn blank_conversation(models: &[LocalModel]) -> Conversation {
    let now = Local::now().timestamp_millis();
    let seq = NEXT_CONV_SEQ.fetch_add(1, Ordering::Relaxed);
    let model_id = models
        .iter()
        .find(|m| m.status == ModelStatus::Loaded)
        .or_else(|| models.first())
        .map(|m| m.id.clone())
        .unwrap_or_default();
    Conversation {
        id: format!("conv-{now}-{seq}"),
        title: "New conversation".to_owned(),
        model_id,
        created_at_ms: now,
        updated_at_ms: now,
        messages: Vec::new(),
        system_prompt_override: None,
    }
}

/// Removes local model entries whose `.gguf` files do not exist on disk and refreshes
/// disk sizes (including multi-shard GGUFs), GGUF header metadata, and sibling mmproj links.
pub fn prune_missing_local_models(models: &mut Vec<LocalModel>, keep_remote: bool) -> bool {
    let before = models.len();
    models.retain(|m| {
        if m.file_path.starts_with("http://") || m.file_path.starts_with("https://") {
            return keep_remote;
        }
        expand_tilde(&m.file_path).is_file()
    });
    let mut changed = models.len() != before;
    let home = dirs::home_dir();

    for m in models.iter_mut() {
        if !m.file_path.starts_with("http://") && !m.file_path.starts_with("https://") {
            let abs = expand_tilde(&m.file_path);
            let total_bytes = total_gguf_size_bytes(&abs);
            let real_gb = ((total_bytes as f64 / 1_073_741_824.0) * 10.0).round() as f32 / 10.0;
            if (m.size_gb - real_gb).abs() > 0.05 {
                m.size_gb = real_gb;
                changed = true;
            }
            // Refresh GGUF header metadata if missing (e.g. upgraded from older state.json)
            if (m.parameters.is_empty() || m.vram_estimate_gb <= 0.05)
                && let Some(meta) = parse_gguf_header(&abs)
            {
                if let Some(layers) = meta.block_count
                    && layers > 0
                    && m.layers != layers
                {
                    m.layers = layers;
                    changed = true;
                }
                if let Some(ctx) = meta.context_length
                    && ctx >= 1024
                    && m.max_context != ctx
                {
                    m.max_context = ctx;
                    changed = true;
                }
                if let Some(sz) = meta.size_label
                    && m.parameters.is_empty()
                {
                    m.parameters = sz;
                    changed = true;
                }
                if let Some(q) = meta.quantization
                    && m.quantization == "GGUF"
                {
                    m.quantization = q;
                    changed = true;
                }
            }
            if m.vram_estimate_gb <= 0.05 && m.size_gb > 0.05 {
                m.vram_estimate_gb =
                    estimate_vram_gb(m.size_gb, m.default_context, KvCacheQuant::Q8_0);
                changed = true;
            }
            let mmproj_display = find_sibling_mmproj(&abs).map(|p| {
                home.as_ref()
                    .and_then(|h| p.strip_prefix(h).ok().map(|r| format!("~/{}", r.display())))
                    .unwrap_or_else(|| p.display().to_string())
            });
            if m.mmproj_path != mmproj_display {
                m.mmproj_path = mmproj_display;
                changed = true;
            }
        }
        if m.status != ModelStatus::Idle {
            m.status = ModelStatus::Idle;
        }
    }
    changed
}

/// Merges newly discovered GGUF files without duplicating existing paths or re-adding dismissed paths.
pub fn merge_scanned_models(
    models: &mut Vec<LocalModel>,
    scanned: Vec<LocalModel>,
    dismissed_paths: &[String],
) -> usize {
    let mut added = 0usize;
    for item in scanned {
        let item_abs = expand_tilde(&item.file_path);
        let is_dismissed = dismissed_paths
            .iter()
            .any(|d| d == &item.file_path || expand_tilde(d) == item_abs);
        if is_dismissed {
            continue;
        }
        let exists = models.iter().any(|m| {
            m.file_path == item.file_path
                || m.id == item.id
                || expand_tilde(&m.file_path) == item_abs
        });
        if !exists {
            models.push(item);
            added += 1;
        }
    }
    added
}

/// Loads persisted state quickly without running slow filesystem scans or `nvidia-smi` synchronously.
/// Model reconciliation against disk runs asynchronously right after startup.
pub fn load_persisted_state_fast() -> Option<PersistedState> {
    let state_path = state_file_path()?;
    let chats_dir = chats_dir_path()?;
    let mut state = load_persisted_state_from(&state_path, &chats_dir)?;
    if state.model_dirs.is_empty() {
        state.model_dirs = default_model_dirs();
    }
    Some(state)
}

#[allow(dead_code)]
pub fn load_persisted_state() -> Option<PersistedState> {
    let state_path = state_file_path()?;
    let chats_dir = chats_dir_path()?;
    let mut state = load_persisted_state_from(&state_path, &chats_dir)?;
    if state.model_dirs.is_empty() {
        state.model_dirs = default_model_dirs();
    }

    let mut changed =
        prune_missing_local_models(&mut state.models, !state.backend_config.is_bundled());
    let added = merge_scanned_models(
        &mut state.models,
        scan_local_gguf_models_in(&state.model_dirs),
        &state.dismissed_model_paths,
    );
    if added > 0 {
        changed = true;
    }
    if changed {
        let _ = save_persisted_state_to(&state_path, &chats_dir, &state);
    }
    Some(state)
}

fn load_persisted_state_from(state_path: &Path, chats_dir: &Path) -> Option<PersistedState> {
    let raw = fs::read_to_string(state_path).ok()?;
    let mut state: PersistedState = serde_json::from_str(&raw).ok()?;

    let mut legacy_conversations = std::mem::take(&mut state.conversations);
    for conv in &mut legacy_conversations {
        for msg in &mut conv.messages {
            msg.is_streaming = false;
            msg.refresh_cached_metrics();
        }
    }

    for m in &mut state.models {
        if m.status != ModelStatus::Idle {
            m.status = ModelStatus::Idle;
        }
    }

    let disk_chats = load_chats_from_dir(chats_dir);
    let mut needs_migration_save = false;

    if !disk_chats.is_empty() {
        state.conversations = disk_chats;
        if !legacy_conversations.is_empty() {
            needs_migration_save = true;
        }
    } else if !legacy_conversations.is_empty() {
        state.conversations = legacy_conversations;
        needs_migration_save = true;
    } else {
        state.conversations = vec![blank_conversation(&state.models)];
        needs_migration_save = !chats_dir.exists();
    }

    if !state
        .conversations
        .iter()
        .any(|c| c.id == state.active_conversation_id)
    {
        state.active_conversation_id = state.conversations[0].id.clone();
    }

    if needs_migration_save {
        let _ = save_persisted_state_to(state_path, chats_dir, &state);
    }

    Some(state)
}

pub fn save_persisted_state(state: &PersistedState) -> Result<(), String> {
    if let (Some(state_path), Some(chats_dir)) = (state_file_path(), chats_dir_path()) {
        save_persisted_state_to(&state_path, &chats_dir, state)?;
    }
    Ok(())
}

fn save_persisted_state_to(
    state_path: &Path,
    chats_dir: &Path,
    state: &PersistedState,
) -> Result<(), String> {
    let json = serde_json::to_string_pretty(state)
        .map_err(|e| format!("Failed to serialize state.json: {e}"))?;
    atomic_write_private(state_path, json.as_bytes())?;
    let active_ids: HashSet<String> = state.conversations.iter().map(|c| c.id.clone()).collect();
    save_dirty_chats_to_dir(chats_dir, &state.conversations, &[], Some(&active_ids))
}

pub fn default_state_fast() -> PersistedState {
    let models = Vec::new();
    let conversations = vec![blank_conversation(&models)];
    let active_conversation_id = conversations[0].id.clone();
    PersistedState {
        theme: ThemeMode::Dark,
        conversations,
        active_conversation_id,
        models,
        params: default_sampling_params(),
        server_config: initial_server_config(),
        hardware: initial_hardware_profile_fast(),
        backend_config: initial_backend_config(),
        skip_startup_intro: false,
        model_dirs: default_model_dirs(),
        dismissed_model_paths: Vec::new(),
    }
}

#[allow(dead_code)]
pub fn default_state() -> PersistedState {
    let model_dirs = default_model_dirs();
    let models = scan_local_gguf_models_in(&model_dirs);
    let conversations = vec![blank_conversation(&models)];
    let active_conversation_id = conversations[0].id.clone();
    PersistedState {
        theme: ThemeMode::Dark,
        conversations,
        active_conversation_id,
        models,
        params: default_sampling_params(),
        server_config: initial_server_config(),
        hardware: initial_hardware_profile(),
        backend_config: initial_backend_config(),
        skip_startup_intro: false,
        model_dirs,
        dismissed_model_paths: Vec::new(),
    }
}

enum PersistCmd {
    Save {
        state_json: String,
        dirty_convs: Vec<Conversation>,
        deleted_ids: Vec<String>,
        ack: Option<mpsc::Sender<()>>,
    },
    Shutdown(mpsc::Sender<()>),
}

/// Non-blocking background persistence worker so disk writes never stall the egui UI thread.
pub struct PersistenceWorker {
    tx: Option<mpsc::Sender<PersistCmd>>,
    err_rx: mpsc::Receiver<String>,
    handle: Option<std::thread::JoinHandle<()>>,
}

impl PersistenceWorker {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::channel::<PersistCmd>();
        let (err_tx, err_rx) = mpsc::channel::<String>();
        let state_path = state_file_path();
        let chats_dir = chats_dir_path();

        let handle = std::thread::Builder::new()
            .name("kiln-persistence".to_owned())
            .spawn(move || {
                while let Ok(cmd) = rx.recv() {
                    match cmd {
                        PersistCmd::Save {
                            state_json,
                            dirty_convs,
                            deleted_ids,
                            ack,
                        } => {
                            if let (Some(sp), Some(cd)) = (&state_path, &chats_dir) {
                                if let Err(e) = atomic_write_private(sp, state_json.as_bytes()) {
                                    let _ = err_tx.send(e);
                                }
                                if (!dirty_convs.is_empty() || !deleted_ids.is_empty())
                                    && let Err(e) = save_dirty_chats_to_dir(
                                        cd,
                                        &dirty_convs,
                                        &deleted_ids,
                                        None,
                                    )
                                {
                                    let _ = err_tx.send(e);
                                }
                            }
                            if let Some(a) = ack {
                                let _ = a.send(());
                            }
                        }
                        PersistCmd::Shutdown(ack) => {
                            let _ = ack.send(());
                            break;
                        }
                    }
                }
            })
            .ok();

        Self {
            tx: Some(tx),
            err_rx,
            handle,
        }
    }

    pub fn enqueue_save(
        &self,
        state: &PersistedState,
        dirty_conv_ids: &HashSet<String>,
        deleted_conv_ids: &HashSet<String>,
        blocking: bool,
    ) {
        let Ok(state_json) = serde_json::to_string_pretty(state) else {
            return;
        };
        let dirty_convs: Vec<Conversation> = state
            .conversations
            .iter()
            .filter(|c| dirty_conv_ids.contains(&c.id))
            .cloned()
            .collect();
        let deleted_ids: Vec<String> = deleted_conv_ids.iter().cloned().collect();

        if let Some(tx) = &self.tx {
            if blocking {
                let (ack_tx, ack_rx) = mpsc::channel();
                if tx
                    .send(PersistCmd::Save {
                        state_json,
                        dirty_convs,
                        deleted_ids,
                        ack: Some(ack_tx),
                    })
                    .is_ok()
                {
                    let _ = ack_rx.recv_timeout(Duration::from_secs(3));
                }
            } else {
                let _ = tx.send(PersistCmd::Save {
                    state_json,
                    dirty_convs,
                    deleted_ids,
                    ack: None,
                });
            }
        }
    }

    pub fn drain_errors(&self) -> Vec<String> {
        let mut errs = Vec::new();
        while let Ok(e) = self.err_rx.try_recv() {
            errs.push(e);
        }
        errs
    }

    pub fn shutdown(&mut self) {
        if let Some(tx) = self.tx.take() {
            let (ack_tx, ack_rx) = mpsc::channel();
            if tx.send(PersistCmd::Shutdown(ack_tx)).is_ok() {
                let _ = ack_rx.recv_timeout(Duration::from_secs(3));
            }
        }
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

impl Drop for PersistenceWorker {
    fn drop(&mut self) {
        self.shutdown();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_root(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "kiln-test-{tag}-{}-{}",
            std::process::id(),
            Local::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

    #[test]
    fn blank_conversations_have_unique_ids() {
        let a = blank_conversation(&[]);
        let b = blank_conversation(&[]);
        assert_ne!(a.id, b.id);
    }

    #[test]
    fn saves_loads_and_reconciles_per_chat_files_with_private_perms() {
        let root = temp_root("chats");
        let state_path = root.join("state.json");
        let chats_dir = root.join("chats");

        let mut state = default_state_fast();
        let second = Conversation {
            id: "conv-second".to_owned(),
            title: "Second chat".to_owned(),
            model_id: String::new(),
            created_at_ms: 1000,
            updated_at_ms: 1000,
            messages: Vec::new(),
            system_prompt_override: None,
        };
        state.conversations.push(second);
        let initial_count = state.conversations.len();
        save_persisted_state_to(&state_path, &chats_dir, &state).expect("save");

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&state_path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }

        let raw_state = fs::read_to_string(&state_path).expect("read state.json");
        assert!(!raw_state.contains("\"conversations\""));

        for conv in &state.conversations {
            let p = chats_dir.join(format!("{}.json", chat_file_stem(&conv.id)));
            assert!(p.is_file(), "expected chat file {}", p.display());
        }

        let reloaded = load_persisted_state_from(&state_path, &chats_dir).expect("reload");
        assert_eq!(reloaded.conversations.len(), initial_count);
        assert!(reloaded.conversations[0].updated_at_ms >= reloaded.conversations[1].updated_at_ms);

        let removed_id = state.conversations.pop().expect("pop chat").id;
        save_persisted_state_to(&state_path, &chats_dir, &state).expect("save after delete");
        assert!(
            !chats_dir
                .join(format!("{}.json", chat_file_stem(&removed_id)))
                .exists()
        );

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn prunes_nonexistent_local_models() {
        let root = temp_root("prune");
        let real_file = root.join("real.gguf");
        fs::write(&real_file, b"GGUF").expect("write dummy gguf");

        let mut models = vec![
            LocalModel {
                id: "real".to_owned(),
                name: "Real".to_owned(),
                family: "Local".to_owned(),
                format: "GGUF".to_owned(),
                quantization: "Q4_K_M".to_owned(),
                parameters: String::new(),
                size_gb: 1.0,
                vram_estimate_gb: 1.0,
                max_context: 16_384,
                default_context: 16_384,
                status: ModelStatus::Loaded,
                file_path: real_file.display().to_string(),
                mmproj_path: None,
                layers: 32,
                notes: String::new(),
                last_used: String::new(),
            },
            LocalModel {
                id: "fake".to_owned(),
                name: "Fake".to_owned(),
                family: "Fake".to_owned(),
                format: "GGUF".to_owned(),
                quantization: "Q4_K_M".to_owned(),
                parameters: String::new(),
                size_gb: 5.0,
                vram_estimate_gb: 5.0,
                max_context: 16_384,
                default_context: 16_384,
                status: ModelStatus::Idle,
                file_path: root.join("missing.gguf").display().to_string(),
                mmproj_path: None,
                layers: 32,
                notes: String::new(),
                last_used: String::new(),
            },
        ];

        assert!(prune_missing_local_models(&mut models, false));
        assert_eq!(models.len(), 1);
        assert_eq!(models[0].id, "real");

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn migrates_legacy_inline_conversations_to_chats_dir() {
        let root = temp_root("migrate");
        let state_path = root.join("state.json");
        let chats_dir = root.join("chats");

        let state = default_state_fast();
        let mut val = serde_json::to_value(&state).expect("to value");
        val["conversations"] = serde_json::to_value(&state.conversations).expect("convs value");
        fs::write(&state_path, serde_json::to_string_pretty(&val).unwrap()).expect("write legacy");
        assert!(!chats_dir.exists());

        let migrated = load_persisted_state_from(&state_path, &chats_dir).expect("migrate");
        assert_eq!(migrated.conversations.len(), state.conversations.len());
        assert!(chats_dir.is_dir());
        for conv in &state.conversations {
            assert!(
                chats_dir
                    .join(format!("{}.json", chat_file_stem(&conv.id)))
                    .is_file()
            );
        }
        let raw_after = fs::read_to_string(&state_path).expect("read migrated state");
        assert!(!raw_after.contains("\"conversations\""));

        let _ = fs::remove_dir_all(&root);
    }
}
