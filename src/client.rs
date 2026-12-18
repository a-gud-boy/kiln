use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock, mpsc};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tokio::sync::Notify;

use crate::gguf::{
    estimate_vram_gb, family_from_arch, find_sibling_mmproj, parse_gguf_header,
    total_gguf_size_bytes,
};
use crate::types::{
    BackendConfig, ChatMessage, ConnectionTestResult, GenerationStats, KvCacheQuant, LocalModel,
    MessageRole, ModelStatus, SamplingParams, StreamEvent,
};

static PROBE_CLIENT: OnceLock<reqwest::blocking::Client> = OnceLock::new();
static ASYNC_STREAM_CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
static ASYNC_RUNTIME: OnceLock<tokio::runtime::Runtime> = OnceLock::new();
#[cfg(not(target_os = "macos"))]
static NVIDIA_SMI_AVAILABLE: AtomicBool = AtomicBool::new(true);

#[derive(Clone)]
pub struct StreamCancelHandle {
    flag: Arc<AtomicBool>,
    notify: Arc<Notify>,
}

impl StreamCancelHandle {
    pub fn new() -> Self {
        Self {
            flag: Arc::new(AtomicBool::new(false)),
            notify: Arc::new(Notify::new()),
        }
    }

    pub fn cancel(&self) {
        self.flag.store(true, Ordering::SeqCst);
        self.notify.notify_waiters();
    }

    pub fn is_cancelled(&self) -> bool {
        self.flag.load(Ordering::SeqCst)
    }

    async fn cancelled(&self) {
        if self.is_cancelled() {
            return;
        }
        self.notify.notified().await;
    }
}

fn async_runtime() -> Result<&'static tokio::runtime::Runtime, String> {
    if let Some(rt) = ASYNC_RUNTIME.get() {
        return Ok(rt);
    }
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .thread_name("kiln-http")
        .build()
        .map_err(|e| format!("Failed to start async HTTP runtime: {e}"))?;
    let _ = ASYNC_RUNTIME.set(rt);
    Ok(ASYNC_RUNTIME.get().expect("async runtime initialized"))
}

fn probe_client() -> Result<&'static reqwest::blocking::Client, String> {
    if let Some(c) = PROBE_CLIENT.get() {
        return Ok(c);
    }
    let built = reqwest::blocking::Client::builder()
        .no_proxy()
        .connect_timeout(Duration::from_secs(5))
        .timeout(Duration::from_secs(8))
        .build()
        .map_err(|e| format!("HTTP client init failed: {e}"))?;
    let _ = PROBE_CLIENT.set(built);
    Ok(PROBE_CLIENT.get().expect("client initialized"))
}

fn async_stream_client() -> Result<&'static reqwest::Client, String> {
    if let Some(c) = ASYNC_STREAM_CLIENT.get() {
        return Ok(c);
    }
    let built = reqwest::Client::builder()
        .no_proxy()
        .connect_timeout(Duration::from_secs(10))
        .tcp_keepalive(Duration::from_secs(30))
        .build()
        .map_err(|e| format!("HTTP streaming client init failed: {e}"))?;
    let _ = ASYNC_STREAM_CLIENT.set(built);
    Ok(ASYNC_STREAM_CLIENT
        .get()
        .expect("async stream client initialized"))
}

pub fn is_live_gpu_telemetry_available() -> bool {
    #[cfg(target_os = "macos")]
    {
        true
    }
    #[cfg(not(target_os = "macos"))]
    {
        NVIDIA_SMI_AVAILABLE.load(Ordering::Relaxed)
    }
}

pub fn gpu_telemetry_badge_label() -> &'static str {
    if cfg!(target_os = "macos") {
        "Metal unified live"
    } else {
        "nvidia-smi live"
    }
}

pub fn gpu_telemetry_description() -> &'static str {
    if cfg!(target_os = "macos") {
        "Live Apple Silicon / Metal memory pressure is polled via vm_stat while focused and falls back to these ceilings."
    } else {
        "Live NVIDIA GPU memory is polled via nvidia-smi while focused and falls back to these ceilings."
    }
}

#[cfg(any(target_os = "macos", test))]
fn parse_macos_vram_string(raw: &str) -> Option<f32> {
    let trimmed = raw.trim();
    let mut parts = trimmed.split_whitespace();
    let num: f32 = parts.next()?.parse().ok()?;
    let unit = parts.next().unwrap_or("").to_ascii_lowercase();
    let gb = match unit.as_str() {
        "gb" | "gib" => num,
        "mb" | "mib" => num / 1024.0,
        _ => return None,
    };
    Some(gb.round().max(1.0))
}

#[cfg(any(target_os = "macos", test))]
fn parse_macos_display_json(json_str: &str, total_ram_gb: f32) -> Option<(String, f32)> {
    let parsed: Value = serde_json::from_str(json_str).ok()?;
    let entries = parsed.get("SPDisplaysDataType")?.as_array()?;
    let mut best: Option<(String, f32, bool)> = None;
    for entry in entries {
        let Some(model) = entry
            .get("sppci_model")
            .or_else(|| entry.get("_name"))
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        let discrete_vram = entry
            .get("spdisplays_vram")
            .or_else(|| entry.get("_spdisplays_vram"))
            .or_else(|| entry.get("spdisplays_vram_shared"))
            .and_then(|v| v.as_str())
            .and_then(parse_macos_vram_string);
        let is_apple_silicon = model.starts_with("Apple ") || entry.get("sppci_cores").is_some();
        let metal_budget = (total_ram_gb * 0.75).round().max(4.0);
        let vram_gb = discrete_vram.unwrap_or(metal_budget);
        let display_name = if let Some(cores) = entry
            .get("sppci_cores")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            format!("{model} ({cores}-core)")
        } else {
            model.to_owned()
        };
        let prefer = is_apple_silicon || discrete_vram.is_some();
        if best.is_none() || (prefer && !best.as_ref().is_some_and(|b| b.2)) {
            best = Some((display_name, vram_gb, prefer));
        }
    }
    best.map(|(name, vram, _)| (name, vram))
}

#[cfg(any(target_os = "macos", test))]
fn parse_macos_vm_stat(raw: &str, total_ram_bytes: u64) -> Option<(f32, f32)> {
    let mut page_size: u64 = 16_384;
    let mut active: u64 = 0;
    let mut wired: u64 = 0;
    let mut compressed: u64 = 0;
    let mut saw_any = false;

    for line in raw.lines() {
        let trimmed = line.trim();
        if let Some(idx) = trimmed.find("page size of ") {
            let rest = &trimmed[idx + "page size of ".len()..];
            if let Some(num_str) = rest.split_whitespace().next()
                && let Ok(ps) = num_str.parse::<u64>()
                && ps > 0
            {
                page_size = ps;
            }
            continue;
        }
        let Some((key, val)) = trimmed.split_once(':') else {
            continue;
        };
        let count_str = val.trim().trim_end_matches('.');
        let Ok(count) = count_str.parse::<u64>() else {
            continue;
        };
        match key.trim() {
            "Pages active" => {
                active = count;
                saw_any = true;
            }
            "Pages wired down" => {
                wired = count;
                saw_any = true;
            }
            "Pages occupied by compressor" => {
                compressed = count;
                saw_any = true;
            }
            _ => {}
        }
    }

    if !saw_any || total_ram_bytes == 0 {
        return None;
    }

    let used_bytes = (active + wired + compressed).saturating_mul(page_size);
    let used_gb = used_bytes as f64 / 1_073_741_824.0;
    let total_ram_gb = total_ram_bytes as f64 / 1_073_741_824.0;
    let metal_budget_gb = (total_ram_gb * 0.75).round().max(4.0);
    Some((
        ((used_gb * 10.0).round() / 10.0) as f32,
        ((metal_budget_gb * 10.0).round() / 10.0) as f32,
    ))
}

#[cfg(target_os = "macos")]
fn query_macos_memsize_bytes() -> Option<u64> {
    let output = Command::new("sysctl")
        .args(["-n", "hw.memsize"])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    String::from_utf8_lossy(&output.stdout).trim().parse().ok()
}

#[cfg(target_os = "macos")]
pub fn query_live_gpu_info() -> Option<(String, f32)> {
    let total_ram_gb = query_macos_memsize_bytes()
        .map(|b| (b as f64 / 1_073_741_824.0).round().max(4.0) as f32)
        .unwrap_or(16.0);
    if let Ok(output) = Command::new("system_profiler")
        .args(["SPDisplaysDataType", "-json"])
        .output()
        && output.status.success()
    {
        let raw = String::from_utf8_lossy(&output.stdout);
        if let Some(info) = parse_macos_display_json(&raw, total_ram_gb) {
            return Some(info);
        }
    }
    let output = Command::new("sysctl")
        .args(["-n", "machdep.cpu.brand_string"])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let brand = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    if brand.is_empty() {
        return None;
    }
    Some((brand, (total_ram_gb * 0.75).round().max(4.0)))
}

#[cfg(not(target_os = "macos"))]
pub fn query_live_gpu_info() -> Option<(String, f32)> {
    if !NVIDIA_SMI_AVAILABLE.load(Ordering::Relaxed) {
        return None;
    }
    let output = match Command::new("nvidia-smi")
        .args([
            "--query-gpu=name,memory.total",
            "--format=csv,noheader,nounits",
        ])
        .output()
    {
        Ok(o) => o,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            NVIDIA_SMI_AVAILABLE.store(false, Ordering::Relaxed);
            return None;
        }
        Err(_) => return None,
    };
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let mut first_name: Option<String> = None;
    let mut total_mib = 0.0f32;
    let mut gpu_count = 0usize;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some((name, mem_str)) = trimmed.rsplit_once(',')
            && let Ok(mib) = mem_str.trim().parse::<f32>()
        {
            if first_name.is_none() {
                first_name = Some(name.trim().to_owned());
            }
            total_mib += mib;
            gpu_count += 1;
        }
    }
    let base_name = first_name?;
    let display_name = if gpu_count > 1 {
        format!("{gpu_count}x {base_name}")
    } else {
        base_name
    };
    Some((display_name, (total_mib / 1024.0).round().max(1.0)))
}

#[cfg(target_os = "macos")]
pub fn query_live_vram_gb() -> Option<(f32, f32)> {
    let total_bytes = query_macos_memsize_bytes()?;
    let output = Command::new("vm_stat").output().ok()?;
    if !output.status.success() {
        return None;
    }
    let raw = String::from_utf8_lossy(&output.stdout);
    parse_macos_vm_stat(&raw, total_bytes)
}

#[cfg(not(target_os = "macos"))]
pub fn query_live_vram_gb() -> Option<(f32, f32)> {
    if !NVIDIA_SMI_AVAILABLE.load(Ordering::Relaxed) {
        return None;
    }
    let output = match Command::new("nvidia-smi")
        .args([
            "--query-gpu=memory.used,memory.total",
            "--format=csv,noheader,nounits",
        ])
        .output()
    {
        Ok(o) => o,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            NVIDIA_SMI_AVAILABLE.store(false, Ordering::Relaxed);
            return None;
        }
        Err(_) => return None,
    };
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let mut used_mib = 0.0f32;
    let mut total_mib = 0.0f32;
    let mut count = 0usize;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let mut parts = trimmed.split(',');
        if let (Some(u_s), Some(t_s)) = (parts.next(), parts.next())
            && let (Ok(u), Ok(t)) = (u_s.trim().parse::<f32>(), t_s.trim().parse::<f32>())
        {
            used_mib += u;
            total_mib += t;
            count += 1;
        }
    }
    if count == 0 {
        return None;
    }
    Some((
        (used_mib / 1024.0 * 10.0).round() / 10.0,
        (total_mib / 1024.0 * 10.0).round() / 10.0,
    ))
}

#[allow(dead_code)]
pub fn scan_local_gguf_models() -> Vec<LocalModel> {
    scan_local_gguf_models_in(&["~/models".to_owned()])
}

pub fn scan_local_gguf_models_in(dirs_to_scan: &[String]) -> Vec<LocalModel> {
    let home = dirs::home_dir();
    let mut found = Vec::new();
    let mut seen_ids = HashSet::new();
    let mut seen_paths = HashSet::new();

    for raw_dir in dirs_to_scan {
        let trimmed = raw_dir.trim();
        if trimmed.is_empty() {
            continue;
        }
        let root = expand_tilde(trimmed);
        collect_gguf_recursive(
            &root,
            home.as_deref(),
            &mut found,
            &mut seen_ids,
            &mut seen_paths,
            0,
        );
    }
    found
}

fn collect_gguf_recursive(
    dir: &Path,
    home: Option<&Path>,
    out: &mut Vec<LocalModel>,
    seen_ids: &mut HashSet<String>,
    seen_paths: &mut HashSet<PathBuf>,
    depth: usize,
) {
    if depth > 4 || !dir.is_dir() {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if path
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with('.'))
            {
                continue;
            }
            collect_gguf_recursive(&path, home, out, seen_ids, seen_paths, depth + 1);
            continue;
        }
        let is_gguf = path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("gguf"));
        if !is_gguf {
            continue;
        }
        let file_name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("model.gguf");
        let lower = file_name.to_lowercase();
        if lower.contains("mmproj") || (lower.contains("-of-") && !lower.contains("-00001-of-")) {
            continue;
        }
        let canonical = fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
        if !seen_paths.insert(canonical) {
            continue;
        }

        let size_bytes = total_gguf_size_bytes(&path);
        let size_gb = ((size_bytes as f64 / 1_073_741_824.0) * 10.0).round() as f32 / 10.0;
        if size_gb < 0.1 {
            continue;
        }

        let model = build_local_model_from_path(&path, home, size_gb, Some(seen_ids));
        out.push(model);
    }
}

pub fn build_local_model_from_path(
    path: &Path,
    home: Option<&Path>,
    size_gb: f32,
    seen_ids: Option<&mut HashSet<String>>,
) -> LocalModel {
    let display_path = home
        .and_then(|h| {
            path.strip_prefix(h)
                .ok()
                .map(|r| format!("~/{}", r.display()))
        })
        .unwrap_or_else(|| path.display().to_string());
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("local-model");
    let lower = stem.to_lowercase();

    let meta = parse_gguf_header(path);

    let mut base_id = stem.to_lowercase().replace([' ', '_'], "-");
    if let Some(seen) = seen_ids
        && !seen.insert(base_id.clone())
    {
        let parent_tag = path
            .parent()
            .and_then(|p| p.file_name())
            .and_then(|n| n.to_str())
            .unwrap_or("dir")
            .to_lowercase()
            .replace([' ', '_'], "-");
        base_id = format!("{parent_tag}-{base_id}");
        let mut n = 2usize;
        let orig = base_id.clone();
        while !seen.insert(base_id.clone()) {
            base_id = format!("{orig}-{n}");
            n += 1;
        }
    }

    let name = meta
        .as_ref()
        .and_then(|m| m.name.clone())
        .unwrap_or_else(|| stem.replace('-', " "));

    let family = meta
        .as_ref()
        .and_then(|m| m.architecture.as_deref())
        .map(family_from_arch)
        .unwrap_or_else(|| {
            if lower.contains("qwen4") || lower.contains("qwen-4") {
                "Qwen 4".to_owned()
            } else if lower.contains("qwen3") || lower.contains("qwen-3") {
                "Qwen 3".to_owned()
            } else if lower.contains("qwen") {
                "Qwen".to_owned()
            } else if lower.contains("deepseek") {
                "DeepSeek".to_owned()
            } else if lower.contains("gemma") {
                "Gemma".to_owned()
            } else if lower.contains("llama") {
                "Llama".to_owned()
            } else if lower.contains("mistral") {
                "Mistral".to_owned()
            } else {
                "Local GGUF".to_owned()
            }
        });

    let quant_from_name = infer_quant_from_name(stem);
    let quantization = if quant_from_name != "GGUF" {
        quant_from_name
    } else {
        meta.as_ref()
            .and_then(|m| m.quantization.clone())
            .unwrap_or(quant_from_name)
    };

    let parameters = meta
        .as_ref()
        .and_then(|m| m.size_label.clone())
        .unwrap_or_default();
    let layers = meta
        .as_ref()
        .and_then(|m| m.block_count)
        .filter(|&l| l > 0)
        .unwrap_or(40);
    let max_context = meta
        .as_ref()
        .and_then(|m| m.context_length)
        .filter(|&c| c >= 1024)
        .unwrap_or(131_072);
    let default_context = 16_384.min(max_context);
    let vram_estimate_gb = estimate_vram_gb(size_gb, default_context, KvCacheQuant::Q8_0);

    let mmproj_path = find_sibling_mmproj(path).map(|p| {
        home.and_then(|h| p.strip_prefix(h).ok().map(|r| format!("~/{}", r.display())))
            .unwrap_or_else(|| p.display().to_string())
    });

    let mut notes = format!("Local GGUF file on disk ({size_gb:.1} GB");
    if !parameters.is_empty() {
        notes.push_str(&format!(", {parameters}"));
    }
    notes.push_str(&format!(", {layers} layers"));
    if mmproj_path.is_some() {
        notes.push_str(", vision mmproj paired");
    }
    notes.push_str(").");

    LocalModel {
        id: base_id,
        name,
        family,
        format: "GGUF".to_owned(),
        quantization,
        parameters,
        size_gb,
        vram_estimate_gb,
        max_context,
        default_context,
        status: ModelStatus::Idle,
        file_path: display_path,
        mmproj_path,
        layers,
        notes,
        last_used: "On disk".to_owned(),
    }
}

pub fn infer_quant_from_name(stem: &str) -> String {
    let upper = stem.to_uppercase();
    for tag in [
        "Q8_0", "Q6_K", "Q5_K_M", "Q5_K_S", "Q4_K_M", "Q4_K_S", "Q3_K_M", "Q3_K_S", "Q2_K",
        "IQ4_XS", "IQ4_NL", "IQ3_S", "IQ2_S", "MXFP4", "BF16", "F16", "4BIT", "3BIT", "2BIT",
        "8BIT",
    ] {
        if upper.contains(tag) {
            return tag.to_owned();
        }
    }
    "GGUF".to_owned()
}

pub fn expand_tilde(path: &str) -> PathBuf {
    if let Some(rest) = path.strip_prefix("~/")
        && let Some(home) = dirs::home_dir()
    {
        return home.join(rest);
    }
    PathBuf::from(path)
}

pub fn test_backend_connection(config: &BackendConfig) -> ConnectionTestResult {
    let started = Instant::now();
    let url = format!("{}/v1/models", config.base_url.trim_end_matches('/'));
    let client = match probe_client() {
        Ok(c) => c,
        Err(e) => {
            return ConnectionTestResult {
                ok: false,
                latency_ms: started.elapsed().as_millis() as u64,
                message: e,
                discovered_models: Vec::new(),
            };
        }
    };

    let probe_ms = config.probe_timeout_ms.clamp(1_000, 30_000);
    let mut req = client
        .get(&url)
        .header("Accept", "application/json")
        .timeout(Duration::from_millis(probe_ms));
    if !config.api_key.trim().is_empty() {
        req = req.bearer_auth(config.api_key.trim());
    }

    match req.send() {
        Ok(resp) => {
            let latency_ms = started.elapsed().as_millis() as u64;
            let status = resp.status();
            if !status.is_success() {
                let body = resp.text().unwrap_or_default();
                let snippet: String = body.trim().chars().take(240).collect();
                let detail = if snippet.is_empty() {
                    String::new()
                } else {
                    format!(" Details: {snippet}")
                };
                return ConnectionTestResult {
                    ok: false,
                    latency_ms,
                    message: format!(
                        "Endpoint returned HTTP {} from {url}.{detail}",
                        status.as_u16()
                    ),
                    discovered_models: Vec::new(),
                };
            }
            let discovered: Vec<String> = resp
                .json::<Value>()
                .ok()
                .and_then(|v| v.get("data").and_then(|d| d.as_array()).cloned())
                .unwrap_or_default()
                .into_iter()
                .filter_map(|item| item.get("id").and_then(|id| id.as_str()).map(String::from))
                .collect();

            let plural = if discovered.len() == 1 { "" } else { "s" };
            ConnectionTestResult {
                ok: true,
                latency_ms,
                message: format!(
                    "Connected to {url} ({} model{plural} reported).",
                    discovered.len()
                ),
                discovered_models: discovered,
            }
        }
        Err(err) => ConnectionTestResult {
            ok: false,
            latency_ms: started.elapsed().as_millis() as u64,
            message: format!(
                "Could not reach {url} ({err}). Confirm llama-server or your external backend is running."
            ),
            discovered_models: Vec::new(),
        },
    }
}

#[allow(clippy::too_many_arguments)]
pub fn spawn_completion_stream(
    backend: BackendConfig,
    model: LocalModel,
    messages: Vec<ChatMessage>,
    params: SamplingParams,
    system_prompt_override: Option<String>,
    cancel: StreamCancelHandle,
    tx: mpsc::Sender<StreamEvent>,
    repaint_ctx: eframe::egui::Context,
) {
    let rt = match async_runtime() {
        Ok(rt) => rt,
        Err(e) => {
            let _ = tx.send(StreamEvent::Error(e));
            repaint_ctx.request_repaint();
            return;
        }
    };

    rt.spawn(async move {
        let result = run_live_stream_async(
            &backend,
            &model,
            &messages,
            &params,
            system_prompt_override.as_deref(),
            &cancel,
            &tx,
            &repaint_ctx,
        )
        .await;
        if let Err(err) = result {
            let _ = tx.send(StreamEvent::Error(err));
            repaint_ctx.request_repaint();
        }
    });
}

fn maybe_repaint(ctx: &eframe::egui::Context, last_repaint: &mut Option<Instant>) {
    let should_paint = match *last_repaint {
        Some(prev) => prev.elapsed() >= Duration::from_millis(20),
        None => true,
    };
    if should_paint {
        ctx.request_repaint();
        *last_repaint = Some(Instant::now());
    }
}

pub(crate) struct ThinkTagParser {
    in_think: bool,
    pending: String,
}

impl ThinkTagParser {
    pub(crate) fn new() -> Self {
        Self {
            in_think: false,
            pending: String::new(),
        }
    }

    pub(crate) fn feed(&mut self, chunk: &str) -> (String, String) {
        self.pending.push_str(chunk);
        let mut reasoning = String::new();
        let mut content = String::new();

        loop {
            if !self.in_think {
                if let Some(pos) = self.pending.find("<think>") {
                    content.push_str(&self.pending[..pos]);
                    self.pending.drain(..pos + "<think>".len());
                    self.in_think = true;
                } else {
                    let keep = partial_tag_suffix(&self.pending, "<think>");
                    let flush_len = self.pending.len().saturating_sub(keep);
                    if flush_len > 0 {
                        content.push_str(&self.pending[..flush_len]);
                        self.pending.drain(..flush_len);
                    }
                    break;
                }
            } else if let Some(pos) = self.pending.find("</think>") {
                reasoning.push_str(&self.pending[..pos]);
                self.pending.drain(..pos + "</think>".len());
                self.in_think = false;
            } else {
                let keep = partial_tag_suffix(&self.pending, "</think>");
                let flush_len = self.pending.len().saturating_sub(keep);
                if flush_len > 0 {
                    reasoning.push_str(&self.pending[..flush_len]);
                    self.pending.drain(..flush_len);
                }
                break;
            }
        }

        (reasoning, content)
    }

    pub(crate) fn flush(&mut self) -> (String, String) {
        let rest = std::mem::take(&mut self.pending);
        if self.in_think {
            (rest, String::new())
        } else {
            (String::new(), rest)
        }
    }
}

fn partial_tag_suffix(haystack: &str, tag: &str) -> usize {
    let max_check = (tag.len() - 1).min(haystack.len());
    for len in (1..=max_check).rev() {
        if haystack.is_char_boundary(haystack.len() - len) && haystack.ends_with(&tag[..len]) {
            return len;
        }
    }
    0
}

pub(crate) fn build_request_payload(
    backend: &BackendConfig,
    model: &LocalModel,
    messages: &[ChatMessage],
    params: &SamplingParams,
    system_prompt_override: Option<&str>,
) -> (Value, usize) {
    let mut formatted = Vec::new();
    let mut prompt_chars = 0usize;

    let effective_system = system_prompt_override
        .unwrap_or(params.system_prompt.as_str())
        .trim();
    if !effective_system.is_empty() {
        prompt_chars += effective_system.len();
        formatted.push(json!({ "role": "system", "content": effective_system }));
    }

    for msg in messages {
        if msg.role == MessageRole::System {
            continue;
        }
        if msg.role == MessageRole::Assistant
            && msg.content.trim().is_empty()
            && msg.attachments.is_empty()
        {
            continue;
        }
        let role = match msg.role {
            MessageRole::User => "user",
            MessageRole::Assistant => "assistant",
            MessageRole::System => "system",
        };

        let has_images = msg.attachments.iter().any(|a| a.is_image());
        let mut body = msg.content.clone();
        for att in &msg.attachments {
            if !att.is_image() {
                body.push_str(&format!("\n\n--- File: {} ---\n{}", att.name, att.content));
            }
        }
        prompt_chars += body.len();

        if has_images && msg.role == MessageRole::User {
            let mut parts = Vec::new();
            if !body.is_empty() {
                parts.push(json!({ "type": "text", "text": body }));
            }
            for att in &msg.attachments {
                if let Some(url) = &att.image_data_url {
                    parts.push(json!({
                        "type": "image_url",
                        "image_url": { "url": url }
                    }));
                    prompt_chars += 256; // rough token weight estimate for an image
                }
            }
            formatted.push(json!({ "role": role, "content": parts }));
        } else {
            formatted.push(json!({ "role": role, "content": body }));
        }
    }

    let stops: Vec<String> = params
        .stop_sequences
        .split(',')
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .collect();

    let mut payload = json!({
        "model": model.id,
        "messages": formatted,
        "stream": true,
        "stream_options": { "include_usage": true },
        "temperature": params.temperature,
        "top_p": params.top_p,
        "max_tokens": params.max_tokens,
    });

    if backend.is_bundled() || backend.llama_extensions {
        payload["top_k"] = json!(params.top_k);
        payload["repeat_penalty"] = json!(params.repeat_penalty);
        payload["chat_template_kwargs"] = json!({
            "enable_thinking": params.enable_reasoning,
        });
    }

    if !stops.is_empty() {
        payload["stop"] = json!(stops);
    }
    if let Ok(seed) = params.seed.trim().parse::<i64>() {
        payload["seed"] = json!(seed);
    }

    (payload, prompt_chars)
}

pub(crate) fn extract_sse_error(json_val: &Value) -> Option<String> {
    let err = json_val.get("error")?;
    if let Some(msg) = err.get("message").and_then(|m| m.as_str()) {
        return Some(format!("Backend stream error: {msg}"));
    }
    if let Some(s) = err.as_str() {
        return Some(format!("Backend stream error: {s}"));
    }
    Some(format!("Backend stream error: {err}"))
}

#[allow(clippy::too_many_arguments)]
async fn run_live_stream_async(
    backend: &BackendConfig,
    model: &LocalModel,
    messages: &[ChatMessage],
    params: &SamplingParams,
    system_prompt_override: Option<&str>,
    cancel: &StreamCancelHandle,
    tx: &mpsc::Sender<StreamEvent>,
    ctx: &eframe::egui::Context,
) -> Result<(), String> {
    let url = format!(
        "{}/v1/chat/completions",
        backend.base_url.trim_end_matches('/')
    );
    let client = async_stream_client()?;

    let (payload, prompt_chars) =
        build_request_payload(backend, model, messages, params, system_prompt_override);

    let started = Instant::now();
    let mut last_repaint: Option<Instant> = None;
    let req_timeout = Duration::from_millis(backend.timeout_ms.max(5_000));

    let mut req = client
        .post(&url)
        .header("Content-Type", "application/json")
        .header("Accept", "text/event-stream")
        .json(&payload);
    if !backend.api_key.trim().is_empty() {
        req = req.bearer_auth(backend.api_key.trim());
    }

    let resp = tokio::select! {
        biased;
        () = cancel.cancelled() => {
            let _ = tx.send(StreamEvent::Stopped);
            ctx.request_repaint();
            return Ok(());
        }
        res = tokio::time::timeout(req_timeout, req.send()) => {
            match res {
                Ok(Ok(r)) => r,
                Ok(Err(e)) => {
                    return Err(format!(
                        "Could not connect to {url} ({e}). Confirm llama-server is running."
                    ));
                }
                Err(_) => {
                    return Err(format!(
                        "Timed out after {}s waiting for response headers from {url}.",
                        req_timeout.as_secs()
                    ));
                }
            }
        }
    };

    let http_status = resp.status();
    if !http_status.is_success() {
        let body = resp.text().await.unwrap_or_default();
        let snippet: String = body.trim().chars().take(400).collect();
        let detail = if snippet.is_empty() {
            String::new()
        } else {
            format!(" Response: {snippet}")
        };
        return Err(format!(
            "Backend returned HTTP {} at {url}.{detail}",
            http_status.as_u16()
        ));
    }

    let mut resp = resp;
    let mut ttft_ms: Option<u64> = None;
    let mut streamed_chunks = 0u32;
    let mut final_prompt_tokens = (prompt_chars / 4).max(1) as u32;
    let mut final_completion_tokens: Option<u32> = None;
    let mut server_tps: Option<f32> = None;
    let mut finish_reason: Option<String> = None;
    let mut tag_parser = ThinkTagParser::new();
    let mut line_buf: Vec<u8> = Vec::with_capacity(4096);
    let mut done_received = false;

    while !done_received {
        let chunk_opt = tokio::select! {
            biased;
            () = cancel.cancelled() => {
                let _ = tx.send(StreamEvent::Stopped);
                ctx.request_repaint();
                return Ok(());
            }
            next = tokio::time::timeout(req_timeout, resp.chunk()) => {
                match next {
                    Ok(Ok(opt)) => opt,
                    Ok(Err(e)) => return Err(format!("Stream read interrupted: {e}")),
                    Err(_) => {
                        return Err(format!(
                            "Stream stalled for {}s with no tokens received from {url}.",
                            req_timeout.as_secs()
                        ));
                    }
                }
            }
        };

        let Some(bytes) = chunk_opt else {
            break;
        };
        line_buf.extend_from_slice(&bytes);

        while let Some(nl_pos) = line_buf.iter().position(|&b| b == b'\n') {
            let raw_line: Vec<u8> = line_buf.drain(..=nl_pos).collect();
            let line = String::from_utf8_lossy(&raw_line);
            if process_sse_line(
                &line,
                started,
                &mut ttft_ms,
                &mut streamed_chunks,
                &mut final_prompt_tokens,
                &mut final_completion_tokens,
                &mut server_tps,
                &mut finish_reason,
                &mut tag_parser,
                tx,
                ctx,
                &mut last_repaint,
            )? {
                done_received = true;
                break;
            }
        }
    }

    if !done_received && !line_buf.is_empty() {
        let line = String::from_utf8_lossy(&line_buf);
        let _ = process_sse_line(
            &line,
            started,
            &mut ttft_ms,
            &mut streamed_chunks,
            &mut final_prompt_tokens,
            &mut final_completion_tokens,
            &mut server_tps,
            &mut finish_reason,
            &mut tag_parser,
            tx,
            ctx,
            &mut last_repaint,
        )?;
    }

    let (r_tail, c_tail) = tag_parser.flush();
    if !r_tail.is_empty() {
        let _ = tx.send(StreamEvent::ReasoningDelta(r_tail));
    }
    if !c_tail.is_empty() {
        let _ = tx.send(StreamEvent::ContentDelta(c_tail));
    }

    let duration_sec = started.elapsed().as_secs_f32().max(0.1);
    let completion_tokens = final_completion_tokens.unwrap_or(streamed_chunks);
    let resolved_ttft_ms = ttft_ms.unwrap_or((duration_sec * 1000.0) as u64);
    let decode_sec = (duration_sec - (resolved_ttft_ms as f32 / 1000.0)).max(0.1);
    let tps = server_tps.unwrap_or_else(|| completion_tokens as f32 / decode_sec);

    let gen_stats = GenerationStats {
        tokens_per_sec: (tps * 10.0).round() / 10.0,
        completion_tokens,
        prompt_tokens: final_prompt_tokens,
        duration_sec: (duration_sec * 10.0).round() / 10.0,
        time_to_first_token_ms: resolved_ttft_ms,
        finish_reason,
    };
    let _ = tx.send(StreamEvent::Done(gen_stats));
    ctx.request_repaint();
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn process_sse_line(
    line: &str,
    started: Instant,
    ttft_ms: &mut Option<u64>,
    streamed_chunks: &mut u32,
    final_prompt_tokens: &mut u32,
    final_completion_tokens: &mut Option<u32>,
    server_tps: &mut Option<f32>,
    finish_reason: &mut Option<String>,
    tag_parser: &mut ThinkTagParser,
    tx: &mpsc::Sender<StreamEvent>,
    ctx: &eframe::egui::Context,
    last_repaint: &mut Option<Instant>,
) -> Result<bool, String> {
    let trimmed = line.trim();
    if !trimmed.starts_with("data:") {
        return Ok(false);
    }
    let data_str = trimmed[5..].trim();
    if data_str == "[DONE]" {
        return Ok(true);
    }

    let Ok(json_val) = serde_json::from_str::<Value>(data_str) else {
        return Ok(false);
    };

    if let Some(err_msg) = extract_sse_error(&json_val) {
        return Err(err_msg);
    }

    if let Some(timings) = json_val.get("timings") {
        if let Some(tps) = timings.get("predicted_per_second").and_then(|v| v.as_f64()) {
            *server_tps = Some(tps as f32);
        }
        if let Some(pn) = timings.get("prompt_n").and_then(|v| v.as_u64()) {
            *final_prompt_tokens = pn as u32;
        }
        if let Some(cn) = timings.get("predicted_n").and_then(|v| v.as_u64())
            && cn > 0
        {
            *final_completion_tokens = Some(cn as u32);
        }
    }

    if let Some(usage) = json_val.get("usage") {
        if let Some(pt) = usage.get("prompt_tokens").and_then(|v| v.as_u64()) {
            *final_prompt_tokens = pt as u32;
        }
        if let Some(ct) = usage.get("completion_tokens").and_then(|v| v.as_u64())
            && ct > 0
        {
            *final_completion_tokens = Some(ct as u32);
        }
    }

    let Some(choice0) = json_val.get("choices").and_then(|c| c.get(0)) else {
        return Ok(false);
    };
    if let Some(reason) = choice0.get("finish_reason").and_then(|v| v.as_str())
        && !reason.is_empty()
    {
        *finish_reason = Some(reason.to_owned());
    }
    let Some(delta) = choice0.get("delta") else {
        return Ok(false);
    };

    let mut emitted_any = false;

    let reasoning_field = delta
        .get("reasoning_content")
        .or_else(|| delta.get("reasoning"))
        .and_then(|v| v.as_str());
    if let Some(r) = reasoning_field
        && !r.is_empty()
    {
        if ttft_ms.is_none() {
            *ttft_ms = Some(started.elapsed().as_millis() as u64);
        }
        emitted_any = true;
        let _ = tx.send(StreamEvent::ReasoningDelta(r.to_owned()));
    }

    if let Some(c) = delta.get("content").and_then(|v| v.as_str())
        && !c.is_empty()
    {
        if ttft_ms.is_none() {
            *ttft_ms = Some(started.elapsed().as_millis() as u64);
        }
        emitted_any = true;
        let (r_part, c_part) = tag_parser.feed(c);
        if !r_part.is_empty() {
            let _ = tx.send(StreamEvent::ReasoningDelta(r_part));
        }
        if !c_part.is_empty() {
            let _ = tx.send(StreamEvent::ContentDelta(c_part));
        }
    }

    if emitted_any {
        *streamed_chunks += 1;
        maybe_repaint(ctx, last_repaint);
    }

    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::{default_sampling_params, initial_backend_config};
    use crate::types::AttachedFile;

    #[test]
    fn think_tag_parser_splits_across_chunk_and_utf8_boundaries() {
        let mut p = ThinkTagParser::new();
        let mut r_all = String::new();
        let mut c_all = String::new();

        for chunk in [
            "Intro ",
            "café <thi",
            "nk>step 1 ",
            "αβγ</th",
            "ink>Final ",
            "answer!",
        ] {
            let (r, c) = p.feed(chunk);
            r_all.push_str(&r);
            c_all.push_str(&c);
        }
        let (rt, ct) = p.flush();
        r_all.push_str(&rt);
        c_all.push_str(&ct);

        assert_eq!(r_all, "step 1 αβγ");
        assert_eq!(c_all, "Intro café Final answer!");
    }

    #[test]
    fn think_tag_parser_handles_unclosed_think() {
        let mut p = ThinkTagParser::new();
        let (r1, c1) = p.feed("<think>still thinking");
        let (r2, c2) = p.flush();
        assert_eq!(format!("{r1}{r2}"), "still thinking");
        assert_eq!(format!("{c1}{c2}"), "");
    }

    #[test]
    fn extracts_sse_error_objects() {
        let v = json!({ "error": { "message": "context length exceeded" } });
        assert_eq!(
            extract_sse_error(&v).as_deref(),
            Some("Backend stream error: context length exceeded")
        );
        assert!(extract_sse_error(&json!({ "choices": [] })).is_none());
    }

    #[test]
    fn request_payload_respects_external_extensions_and_multimodal_images() {
        let mut backend = initial_backend_config();
        backend.managed_server = false;
        backend.llama_extensions = false;

        let model = LocalModel {
            id: "gpt-4o".to_owned(),
            name: "GPT-4o".to_owned(),
            family: "External".to_owned(),
            format: "HTTP".to_owned(),
            quantization: "Live".to_owned(),
            parameters: String::new(),
            size_gb: 0.0,
            vram_estimate_gb: 0.0,
            max_context: 128_000,
            default_context: 16_384,
            status: ModelStatus::Loaded,
            file_path: "https://api.example.com".to_owned(),
            mmproj_path: None,
            layers: 40,
            notes: String::new(),
            last_used: String::new(),
        };

        let messages = vec![ChatMessage {
            id: "m1".to_owned(),
            role: MessageRole::User,
            content: "What is in this photo?".to_owned(),
            reasoning: None,
            created_at_ms: 0,
            model_id: None,
            model_name: None,
            attachments: vec![AttachedFile {
                id: "a1".to_owned(),
                name: "cat.png".to_owned(),
                size_bytes: 12,
                content: String::new(),
                char_count: 0,
                mime_type: Some("image/png".to_owned()),
                image_data_url: Some("data:image/png;base64,AAAA".to_owned()),
            }],
            stats: None,
            is_streaming: false,
            reasoning_words: 0,
            error: None,
        }];

        let (payload, _) = build_request_payload(
            &backend,
            &model,
            &messages,
            &default_sampling_params(),
            None,
        );
        assert!(payload.get("top_k").is_none());
        assert!(payload.get("repeat_penalty").is_none());
        assert!(payload.get("chat_template_kwargs").is_none());

        let parts = payload["messages"][1]["content"].as_array().unwrap();
        assert_eq!(parts.len(), 2);
        assert_eq!(parts[0]["type"], "text");
        assert_eq!(parts[1]["type"], "image_url");
        assert_eq!(parts[1]["image_url"]["url"], "data:image/png;base64,AAAA");
    }

    #[test]
    fn parses_macos_apple_silicon_and_vm_stat() {
        let profiler_json = r#"{
            "SPDisplaysDataType": [
                {
                    "_name": "Apple M3 Max",
                    "sppci_model": "Apple M3 Max",
                    "sppci_cores": "30"
                }
            ]
        }"#;
        let (name, budget) = parse_macos_display_json(profiler_json, 36.0).unwrap();
        assert_eq!(name, "Apple M3 Max (30-core)");
        assert_eq!(budget, 27.0);

        let discrete_json = r#"{
            "SPDisplaysDataType": [
                {
                    "sppci_model": "AMD Radeon Pro 5500M",
                    "spdisplays_vram": "8 GB"
                }
            ]
        }"#;
        let (dname, dvram) = parse_macos_display_json(discrete_json, 32.0).unwrap();
        assert_eq!(dname, "AMD Radeon Pro 5500M");
        assert_eq!(dvram, 8.0);

        let vm_stat_sample = "\
Mach Virtual Memory Statistics: (page size of 16384 bytes)
Pages free:                                10000.
Pages active:                             327680.
Pages wired down:                         131072.
Pages occupied by compressor:              65536.
";
        // (327680 + 131072 + 65536) * 16384 = 524288 * 16384 = 8 GiB
        let (used, total_budget) =
            parse_macos_vm_stat(vm_stat_sample, 32 * 1024 * 1024 * 1024).unwrap();
        assert!((used - 8.0).abs() < 0.05, "expected ~8.0 GB, got {used}");
        assert_eq!(total_budget, 24.0);
    }
}
