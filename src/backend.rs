use std::collections::HashMap;
use std::io::{BufRead, BufReader};
use std::net::{TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, OnceLock, mpsc};
use std::time::{Duration, Instant};

use eframe::egui;
use serde_json::Value;

use crate::client::expand_tilde;
use crate::types::{KvCacheQuant, LogLevel};

const STARTUP_WARN_TIMEOUT: Duration = Duration::from_secs(90);

#[derive(Debug, Clone, Copy)]
pub struct BinaryCapabilities {
    pub has_load_mode: bool,
    pub has_lazy_mode: bool,
    pub has_fit: bool,
    pub has_cors_origins: bool,
}

impl Default for BinaryCapabilities {
    fn default() -> Self {
        Self {
            has_load_mode: true,
            has_lazy_mode: true,
            has_fit: true,
            has_cors_origins: true,
        }
    }
}

static BINARY_CAPS_CACHE: OnceLock<Mutex<HashMap<PathBuf, BinaryCapabilities>>> = OnceLock::new();

fn apply_runtime_library_env(cmd: &mut Command, bin_dir: &Path) {
    #[cfg(target_os = "macos")]
    {
        let mut paths = vec![bin_dir.to_path_buf()];
        if let Some(parent) = bin_dir.parent() {
            let frameworks = parent.join("Frameworks");
            if frameworks.is_dir() {
                paths.push(frameworks);
            }
        }
        if let Ok(existing) = std::env::var("DYLD_LIBRARY_PATH") {
            paths.extend(std::env::split_paths(&existing));
        }
        if let Ok(joined) = std::env::join_paths(paths) {
            cmd.env("DYLD_LIBRARY_PATH", joined);
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        let mut paths = vec![bin_dir.to_path_buf()];
        if let Ok(existing) = std::env::var("LD_LIBRARY_PATH") {
            paths.extend(std::env::split_paths(&existing));
        }
        if let Ok(joined) = std::env::join_paths(paths) {
            cmd.env("LD_LIBRARY_PATH", joined);
        }
    }
}

pub fn probe_binary_capabilities(binary: &Path) -> BinaryCapabilities {
    let cache = BINARY_CAPS_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(guard) = cache.lock()
        && let Some(&caps) = guard.get(binary)
    {
        return caps;
    }

    let mut cmd = Command::new(binary);
    cmd.arg("--help")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(bin_dir) = binary.parent() {
        apply_runtime_library_env(&mut cmd, bin_dir);
    }

    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(_) => return BinaryCapabilities::default(),
    };

    let deadline = Instant::now() + Duration::from_millis(1500);
    let mut exited = false;
    while Instant::now() < deadline {
        match child.try_wait() {
            Ok(Some(_)) => {
                exited = true;
                break;
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(20)),
            Err(_) => break,
        }
    }
    if !exited {
        let _ = child.kill();
        let _ = child.wait();
        return BinaryCapabilities::default();
    }

    let caps = match child.wait_with_output() {
        Ok(out) => {
            let mut text = String::from_utf8_lossy(&out.stdout).into_owned();
            text.push_str(&String::from_utf8_lossy(&out.stderr));
            if text.contains("--host") || text.contains("--port") {
                BinaryCapabilities {
                    has_load_mode: text.contains("--load-mode"),
                    has_lazy_mode: text.contains("--lazy-mode"),
                    has_fit: text.contains("--fit"),
                    has_cors_origins: text.contains("--cors-origins"),
                }
            } else {
                BinaryCapabilities::default()
            }
        }
        Err(_) => BinaryCapabilities::default(),
    };

    if let Ok(mut guard) = cache.lock() {
        guard.insert(binary.to_path_buf(), caps);
    }
    caps
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ServerLifecycleState {
    Stopped,
    Starting {
        model_id: String,
        model_name: String,
        pid: Option<u32>,
    },
    Running {
        model_id: String,
        model_name: String,
        pid: u32,
    },
    ExternalRunning {
        discovered_models: Vec<String>,
    },
    Stopping,
    Failed(String),
}

impl ServerLifecycleState {
    pub fn is_starting(&self) -> bool {
        matches!(self, Self::Starting { .. })
    }

    pub fn is_running(&self) -> bool {
        matches!(self, Self::Running { .. } | Self::ExternalRunning { .. })
    }

    pub fn is_managed_active(&self) -> bool {
        matches!(self, Self::Starting { .. } | Self::Running { .. })
    }

    pub fn loaded_model_id(&self) -> Option<&str> {
        match self {
            Self::Starting { model_id, .. } | Self::Running { model_id, .. } => {
                Some(model_id.as_str())
            }
            _ => None,
        }
    }

    #[cfg(test)]
    pub fn pid(&self) -> Option<u32> {
        match self {
            Self::Starting { pid, .. } => *pid,
            Self::Running { pid, .. } => Some(*pid),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaunchSpec {
    pub binary_override: String,
    pub model_id: String,
    pub model_name: String,
    pub model_path: PathBuf,
    pub mmproj_path: Option<PathBuf>,
    pub model_layers: u32,
    pub host: String,
    pub port: u16,
    pub parallel_slots: u32,
    pub cors_enabled: bool,
    pub api_key: String,
    pub context_length: u32,
    pub gpu_layers: u32,
    pub flash_attention: bool,
    pub kv_cache_quant: KvCacheQuant,
    pub lazy_mmap: bool,
}

impl LaunchSpec {
    pub fn probe_host(&self) -> &str {
        probe_host_for_bind(&self.host)
    }

    pub fn base_url(&self) -> String {
        format!("http://{}", format_host_port(self.probe_host(), self.port))
    }
}

pub fn probe_host_for_bind(host: &str) -> &str {
    let trimmed = host.trim();
    if trimmed.is_empty() || trimmed == "0.0.0.0" || trimmed == "::" || trimmed == "[::]" {
        "127.0.0.1"
    } else {
        trimmed
    }
}

/// Formats `host:port` safely for both IPv4/hostnames and bare IPv6 literals (wrapping IPv6 in `[...]`).
pub fn format_host_port(host: &str, port: u16) -> String {
    let trimmed = host.trim();
    if trimmed.contains(':') && !(trimmed.starts_with('[') && trimmed.ends_with(']')) {
        format!("[{trimmed}]:{port}")
    } else {
        format!("{trimmed}:{port}")
    }
}

pub fn recommended_cpu_threads() -> usize {
    std::thread::available_parallelism()
        .map(|n| (n.get() / 2).clamp(4, 16))
        .unwrap_or(8)
}

fn exe_relative_server_candidates(exe_dir: &Path) -> Vec<PathBuf> {
    let mut candidates = vec![
        exe_dir.join("runtime").join("llama-server"),
        exe_dir.join("llama-server"),
    ];
    if let Some(p1) = exe_dir.parent() {
        // macOS .app bundle layout: Kiln.app/Contents/MacOS/kiln -> Contents/Resources/runtime/llama-server
        candidates.push(p1.join("Resources").join("runtime").join("llama-server"));
        candidates.push(p1.join("Resources").join("llama-server"));
        candidates.push(p1.join("runtime").join("llama-server"));
        if let Some(p2) = p1.parent() {
            candidates.push(p2.join("runtime").join("llama-server"));
        }
    }
    candidates
}

pub fn resolve_server_binary(override_path: &str) -> Option<PathBuf> {
    let trimmed = override_path.trim();
    if !trimmed.is_empty() {
        let p = expand_tilde(trimmed);
        if p.is_file() {
            return Some(p);
        }
        return None;
    }

    let mut candidates: Vec<PathBuf> = Vec::new();

    if let Ok(exe) = std::env::current_exe()
        && let Some(exe_dir) = exe.parent()
    {
        candidates.extend(exe_relative_server_candidates(exe_dir));
    }

    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(cwd.join("runtime").join("llama-server"));
    }

    if let Some(manifest_dir) = option_env!("CARGO_MANIFEST_DIR") {
        candidates.push(
            PathBuf::from(manifest_dir)
                .join("runtime")
                .join("llama-server"),
        );
    }

    if let Some(data_dir) = dirs::data_local_dir() {
        candidates.push(data_dir.join("kiln").join("runtime").join("llama-server"));
    }

    if let Some(home) = dirs::home_dir() {
        candidates.push(home.join(".local").join("bin").join("llama-server"));
    }

    // macOS GUI .app bundles launched from Finder do not inherit Homebrew PATH entries.
    #[cfg(target_os = "macos")]
    {
        candidates.push(PathBuf::from("/opt/homebrew/bin/llama-server"));
        candidates.push(PathBuf::from("/usr/local/bin/llama-server"));
    }

    for candidate in candidates {
        if candidate.is_file() {
            return Some(candidate);
        }
    }

    if let Ok(path_var) = std::env::var("PATH") {
        for dir in std::env::split_paths(&path_var) {
            let p = dir.join("llama-server");
            if p.is_file() {
                return Some(p);
            }
        }
    }

    None
}

pub fn resolved_binary_display(override_path: &str) -> String {
    match resolve_server_binary(override_path) {
        Some(path) => {
            if let Some(home) = dirs::home_dir()
                && let Ok(rel) = path.strip_prefix(&home)
            {
                return format!("~/{}", rel.display());
            }
            path.display().to_string()
        }
        None => "Not found (expected runtime/llama-server)".to_owned(),
    }
}

pub fn build_launch_args(spec: &LaunchSpec) -> Vec<String> {
    build_launch_args_with_caps(spec, BinaryCapabilities::default())
}

pub fn build_launch_args_with_caps(spec: &LaunchSpec, caps: BinaryCapabilities) -> Vec<String> {
    let kv = match spec.kv_cache_quant {
        KvCacheQuant::Fp16 => "f16",
        KvCacheQuant::Q8_0 => "q8_0",
        KvCacheQuant::Q4_0 => "q4_0",
    };
    let fa = if spec.flash_attention { "on" } else { "off" };
    let cors = if spec.cors_enabled { "*" } else { "localhost" };
    let threads = recommended_cpu_threads();

    let mut args = vec![
        "-m".to_owned(),
        spec.model_path.to_string_lossy().into_owned(),
        "--alias".to_owned(),
        spec.model_id.clone(),
    ];

    if let Some(mmproj) = &spec.mmproj_path
        && mmproj.is_file()
    {
        args.extend(["-mm".to_owned(), mmproj.to_string_lossy().into_owned()]);
    }

    if caps.has_load_mode {
        args.extend([
            "--load-mode".to_owned(),
            if spec.lazy_mmap { "mmap" } else { "auto" }.to_owned(),
        ]);
    }
    if caps.has_lazy_mode {
        args.extend([
            "--lazy-mode".to_owned(),
            if spec.lazy_mmap { "on" } else { "off" }.to_owned(),
        ]);
    }

    if spec.gpu_layers == 0 {
        if caps.has_fit {
            args.extend(["--fit".to_owned(), "off".to_owned()]);
        }
        args.extend(["-ngl".to_owned(), "0".to_owned()]);
    } else {
        if caps.has_fit {
            args.extend([
                "--fit".to_owned(),
                "on".to_owned(),
                "--fit-target".to_owned(),
                "768".to_owned(),
            ]);
        }
        if (spec.model_layers > 0 && spec.gpu_layers < spec.model_layers) || !caps.has_fit {
            args.extend(["-ngl".to_owned(), spec.gpu_layers.to_string()]);
        }
    }

    args.extend([
        "-fa".to_owned(),
        fa.to_owned(),
        "-c".to_owned(),
        spec.context_length.to_string(),
        "-ctk".to_owned(),
        kv.to_owned(),
        "-ctv".to_owned(),
        kv.to_owned(),
        "-np".to_owned(),
        spec.parallel_slots.max(1).to_string(),
        "-t".to_owned(),
        threads.to_string(),
        "--host".to_owned(),
        spec.host.clone(),
        "--port".to_owned(),
        spec.port.to_string(),
    ]);

    if caps.has_cors_origins {
        args.extend(["--cors-origins".to_owned(), cors.to_owned()]);
    }

    // Note: API key is intentionally passed via `LLAMA_API_KEY` env var (never argv)
    // so it does not leak to other local processes via `ps` / `/proc/<pid>/cmdline`.
    args
}

/// Formats a shell-safe `llama-server` command snippet synced directly with `build_launch_args`.
pub fn format_launch_command(spec: &LaunchSpec, display_model_path: &str) -> String {
    let mut display_spec = spec.clone();
    display_spec.model_path = PathBuf::from(display_model_path);
    let args = build_launch_args(&display_spec);

    let mut lines = Vec::new();
    if !spec.api_key.trim().is_empty() {
        lines.push("LLAMA_API_KEY=\"<your-api-key>\" \\".to_owned());
    }
    lines.push("llama-server \\".to_owned());

    let mut i = 0;
    while i < args.len() {
        let flag = &args[i];
        let is_last_pair = i + 2 >= args.len();
        if i + 1 < args.len() && flag.starts_with('-') {
            let val = shell_quote(&args[i + 1]);
            let cont = if is_last_pair { "" } else { " \\" };
            lines.push(format!("  {flag} {val}{cont}"));
            i += 2;
        } else {
            let cont = if i + 1 >= args.len() { "" } else { " \\" };
            lines.push(format!("  {}{cont}", shell_quote(flag)));
            i += 1;
        }
    }
    lines.join("\n")
}

fn shell_quote(arg: &str) -> String {
    if arg.is_empty() {
        return "''".to_owned();
    }
    let safe = arg
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '.' | '_' | '-' | ':' | '~'));
    if safe {
        arg.to_owned()
    } else {
        format!("'{}'", arg.replace('\'', "'\\''"))
    }
}

#[derive(Debug, Clone)]
pub enum BackendEvent {
    StateChanged {
        generation: u64,
        state: ServerLifecycleState,
    },
    Log {
        level: LogLevel,
        source: String,
        message: String,
    },
}

enum SupervisorCmd {
    Start { generation: u64, spec: LaunchSpec },
    Stop { generation: u64 },
    Shutdown(mpsc::Sender<()>),
}

pub struct BackendServerManager {
    pub state: ServerLifecycleState,
    pub active_spec: Option<LaunchSpec>,
    current_gen: u64,
    cmd_tx: Option<mpsc::Sender<SupervisorCmd>>,
    event_rx: mpsc::Receiver<BackendEvent>,
    worker: Option<std::thread::JoinHandle<()>>,
    cancel_wait: Arc<AtomicBool>,
    active_pid: Arc<AtomicU32>,
}

impl BackendServerManager {
    pub fn new(repaint_ctx: Option<egui::Context>) -> Self {
        let (cmd_tx, cmd_rx) = mpsc::channel();
        let (event_tx, event_rx) = mpsc::channel();
        let cancel_wait = Arc::new(AtomicBool::new(false));
        let active_pid = Arc::new(AtomicU32::new(0));

        let cancel_clone = cancel_wait.clone();
        let pid_clone = active_pid.clone();

        let worker = std::thread::Builder::new()
            .name("kiln-backend-supervisor".to_owned())
            .spawn(move || {
                supervisor_loop(cmd_rx, event_tx, repaint_ctx, cancel_clone, pid_clone);
            })
            .ok();

        Self {
            state: ServerLifecycleState::Stopped,
            active_spec: None,
            current_gen: 0,
            cmd_tx: Some(cmd_tx),
            event_rx,
            worker,
            cancel_wait,
            active_pid,
        }
    }

    pub fn start(&mut self, spec: LaunchSpec) {
        self.current_gen += 1;
        let generation = self.current_gen;
        self.cancel_wait.store(true, Ordering::SeqCst);
        self.active_spec = Some(spec.clone());
        self.state = ServerLifecycleState::Starting {
            model_id: spec.model_id.clone(),
            model_name: spec.model_name.clone(),
            pid: None,
        };
        if let Some(tx) = &self.cmd_tx {
            let _ = tx.send(SupervisorCmd::Start { generation, spec });
        }
    }

    pub fn stop(&mut self) {
        self.current_gen += 1;
        let generation = self.current_gen;
        self.cancel_wait.store(true, Ordering::SeqCst);
        if self.state.is_managed_active() {
            self.state = ServerLifecycleState::Stopping;
        } else {
            self.state = ServerLifecycleState::Stopped;
        }
        self.active_spec = None;
        if let Some(tx) = &self.cmd_tx {
            let _ = tx.send(SupervisorCmd::Stop { generation });
        }
    }

    pub fn drain_events(&mut self) -> Vec<BackendEvent> {
        let mut out = Vec::new();
        while let Ok(ev) = self.event_rx.try_recv() {
            match ev {
                BackendEvent::StateChanged {
                    generation,
                    ref state,
                } => {
                    // Ignore stale state transitions from superseded Start/Stop generations.
                    if generation < self.current_gen {
                        continue;
                    }
                    self.state = state.clone();
                    if matches!(
                        state,
                        ServerLifecycleState::Stopped | ServerLifecycleState::Failed(_)
                    ) {
                        self.active_spec = None;
                    }
                    out.push(ev);
                }
                BackendEvent::Log { .. } => out.push(ev),
            }
        }
        out
    }

    pub fn shutdown_blocking(&mut self) {
        self.current_gen += 1;
        self.cancel_wait.store(true, Ordering::SeqCst);
        if let Some(tx) = self.cmd_tx.take() {
            let (ack_tx, ack_rx) = mpsc::channel();
            if tx.send(SupervisorCmd::Shutdown(ack_tx)).is_ok() {
                let _ = ack_rx.recv_timeout(Duration::from_secs(5));
            }
        }
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
        let leftover = self.active_pid.swap(0, Ordering::SeqCst);
        if leftover > 0 {
            terminate_pid_fallback(leftover);
        }
        self.state = ServerLifecycleState::Stopped;
        self.active_spec = None;
    }
}

impl Drop for BackendServerManager {
    fn drop(&mut self) {
        self.shutdown_blocking();
    }
}

struct ActiveChild {
    generation: u64,
    child: Child,
    spec: LaunchSpec,
    ready: bool,
    started_at: Instant,
    warned_slow_start: bool,
    last_probe: Instant,
    last_error: Arc<Mutex<Option<String>>>,
}

fn emit(tx: &mpsc::Sender<BackendEvent>, ctx: &Option<egui::Context>, event: BackendEvent) {
    let _ = tx.send(event);
    if let Some(c) = ctx {
        c.request_repaint();
    }
}

fn emit_state(
    tx: &mpsc::Sender<BackendEvent>,
    ctx: &Option<egui::Context>,
    generation: u64,
    state: ServerLifecycleState,
) {
    emit(tx, ctx, BackendEvent::StateChanged { generation, state });
}

fn emit_log(
    tx: &mpsc::Sender<BackendEvent>,
    ctx: &Option<egui::Context>,
    level: LogLevel,
    source: &str,
    message: impl Into<String>,
) {
    emit(
        tx,
        ctx,
        BackendEvent::Log {
            level,
            source: source.to_owned(),
            message: message.into(),
        },
    );
}

fn supervisor_loop(
    cmd_rx: mpsc::Receiver<SupervisorCmd>,
    event_tx: mpsc::Sender<BackendEvent>,
    repaint_ctx: Option<egui::Context>,
    cancel_wait: Arc<AtomicBool>,
    active_pid: Arc<AtomicU32>,
) {
    let health_client = reqwest::blocking::Client::builder()
        .no_proxy()
        .connect_timeout(Duration::from_millis(800))
        .timeout(Duration::from_secs(2))
        .build()
        .ok();

    let mut running: Option<ActiveChild> = None;

    loop {
        let cmd_opt = if let Some(ref active) = running {
            let poll_wait = if active.ready {
                Duration::from_millis(350)
            } else {
                Duration::from_millis(120)
            };
            match cmd_rx.recv_timeout(poll_wait) {
                Ok(cmd) => Some(cmd),
                Err(mpsc::RecvTimeoutError::Timeout) => None,
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    stop_child(&mut running, &active_pid, &event_tx, &repaint_ctx);
                    break;
                }
            }
        } else {
            match cmd_rx.recv() {
                Ok(cmd) => Some(cmd),
                Err(_) => break,
            }
        };

        if let Some(cmd) = cmd_opt {
            match cmd {
                SupervisorCmd::Start { generation, spec } => {
                    stop_child(&mut running, &active_pid, &event_tx, &repaint_ctx);
                    cancel_wait.store(false, Ordering::SeqCst);
                    running = start_child(
                        generation,
                        spec,
                        &active_pid,
                        &event_tx,
                        &repaint_ctx,
                        health_client.as_ref(),
                    );
                }
                SupervisorCmd::Stop { generation } => {
                    stop_child(&mut running, &active_pid, &event_tx, &repaint_ctx);
                    emit_state(
                        &event_tx,
                        &repaint_ctx,
                        generation,
                        ServerLifecycleState::Stopped,
                    );
                }
                SupervisorCmd::Shutdown(ack) => {
                    stop_child(&mut running, &active_pid, &event_tx, &repaint_ctx);
                    let _ = ack.send(());
                    break;
                }
            }
            continue;
        }

        if let Some(active) = running.as_mut() {
            match active.child.try_wait() {
                Ok(Some(status)) => {
                    active_pid.store(0, Ordering::SeqCst);
                    let detail = active
                        .last_error
                        .lock()
                        .ok()
                        .and_then(|g| g.clone())
                        .unwrap_or_else(|| format!("llama-server exited ({status})."));
                    emit_log(
                        &event_tx,
                        &repaint_ctx,
                        LogLevel::Error,
                        "llama-server",
                        format!("Bundled server stopped unexpectedly ({status}): {detail}"),
                    );
                    emit_state(
                        &event_tx,
                        &repaint_ctx,
                        active.generation,
                        ServerLifecycleState::Failed(detail),
                    );
                    running = None;
                    continue;
                }
                Ok(None) => {}
                Err(err) => {
                    active_pid.store(0, Ordering::SeqCst);
                    let msg = format!("Lost track of bundled server process: {err}");
                    emit_log(&event_tx, &repaint_ctx, LogLevel::Error, "backend", &msg);
                    emit_state(
                        &event_tx,
                        &repaint_ctx,
                        active.generation,
                        ServerLifecycleState::Failed(msg),
                    );
                    running = None;
                    continue;
                }
            }

            if !active.ready && !cancel_wait.load(Ordering::SeqCst) {
                if !active.warned_slow_start && active.started_at.elapsed() >= STARTUP_WARN_TIMEOUT
                {
                    active.warned_slow_start = true;
                    emit_log(
                        &event_tx,
                        &repaint_ctx,
                        LogLevel::Warn,
                        "backend",
                        format!(
                            "Model '{}' is taking longer than {}s to load. Check the Runtime console or reduce GPU offload/context size.",
                            active.spec.model_name,
                            STARTUP_WARN_TIMEOUT.as_secs()
                        ),
                    );
                }

                if active.last_probe.elapsed() >= Duration::from_millis(400) {
                    active.last_probe = Instant::now();
                    if let Some(client) = &health_client
                        && probe_health(client, &active.spec)
                    {
                        active.ready = true;
                        let pid = active.child.id();
                        emit_log(
                            &event_tx,
                            &repaint_ctx,
                            LogLevel::Info,
                            "backend",
                            format!(
                                "Bundled llama-server ready on {} (PID {}, model {}).",
                                active.spec.base_url(),
                                pid,
                                active.spec.model_id
                            ),
                        );
                        emit_state(
                            &event_tx,
                            &repaint_ctx,
                            active.generation,
                            ServerLifecycleState::Running {
                                model_id: active.spec.model_id.clone(),
                                model_name: active.spec.model_name.clone(),
                                pid,
                            },
                        );
                    }
                }
            }
        }
    }
}

fn start_child(
    generation: u64,
    spec: LaunchSpec,
    active_pid: &Arc<AtomicU32>,
    event_tx: &mpsc::Sender<BackendEvent>,
    repaint_ctx: &Option<egui::Context>,
    health_client: Option<&reqwest::blocking::Client>,
) -> Option<ActiveChild> {
    if is_tcp_port_open(spec.probe_host(), spec.port) {
        if let Some(client) = health_client
            && let Some(models) = probe_models_endpoint(client, &spec)
        {
            let matches_requested = models.iter().any(|m| m == &spec.model_id);
            if matches_requested {
                emit_log(
                    event_tx,
                    repaint_ctx,
                    LogLevel::Info,
                    "backend",
                    format!(
                        "Port {} is already serving {} ({}); attaching without spawning a duplicate server.",
                        spec.port,
                        spec.model_id,
                        spec.base_url()
                    ),
                );
            } else {
                let served = if models.is_empty() {
                    "unknown model".to_owned()
                } else {
                    models.join(", ")
                };
                emit_log(
                    event_tx,
                    repaint_ctx,
                    LogLevel::Warn,
                    "backend",
                    format!(
                        "Port {} is already serving an external API with [{}], not requested '{}'. Stop the other server or change the port in Server settings to load '{}'.",
                        spec.port, served, spec.model_id, spec.model_name
                    ),
                );
            }
            emit_state(
                event_tx,
                repaint_ctx,
                generation,
                ServerLifecycleState::ExternalRunning {
                    discovered_models: models,
                },
            );
            return None;
        }
        let msg = format!(
            "Port {} on {} is already in use by another process. Change the port in Server settings.",
            spec.port,
            spec.probe_host()
        );
        emit_log(event_tx, repaint_ctx, LogLevel::Error, "backend", &msg);
        emit_state(
            event_tx,
            repaint_ctx,
            generation,
            ServerLifecycleState::Failed(msg),
        );
        return None;
    }

    let Some(binary) = resolve_server_binary(&spec.binary_override) else {
        let msg = if spec.binary_override.trim().is_empty() {
            "Bundled llama-server binary not found (expected runtime/llama-server).".to_owned()
        } else {
            format!(
                "Configured llama-server binary not found at '{}'.",
                spec.binary_override.trim()
            )
        };
        emit_log(event_tx, repaint_ctx, LogLevel::Error, "backend", &msg);
        emit_state(
            event_tx,
            repaint_ctx,
            generation,
            ServerLifecycleState::Failed(msg),
        );
        return None;
    };

    if !spec.model_path.is_file() {
        let msg = format!(
            "Model file not found on disk: {}",
            spec.model_path.display()
        );
        emit_log(event_tx, repaint_ctx, LogLevel::Error, "backend", &msg);
        emit_state(
            event_tx,
            repaint_ctx,
            generation,
            ServerLifecycleState::Failed(msg),
        );
        return None;
    }

    let caps = probe_binary_capabilities(&binary);
    let args = build_launch_args_with_caps(&spec, caps);
    emit_log(
        event_tx,
        repaint_ctx,
        LogLevel::Info,
        "backend",
        format!(
            "Starting bundled server: {} ({})",
            binary.display(),
            spec.model_id
        ),
    );

    let mut cmd = Command::new(&binary);
    cmd.args(&args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    if !spec.api_key.trim().is_empty() {
        cmd.env("LLAMA_API_KEY", spec.api_key.trim());
    }

    if let Some(bin_dir) = binary.parent() {
        apply_runtime_library_env(&mut cmd, bin_dir);
    }

    #[cfg(target_os = "linux")]
    {
        use std::os::unix::process::CommandExt;
        let parent_pid = unsafe { libc::getpid() };
        unsafe {
            cmd.pre_exec(move || {
                libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM);
                if libc::getppid() != parent_pid {
                    libc::_exit(1);
                }
                Ok(())
            });
        }
    }

    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(err) => {
            let msg = format!("Failed to spawn {}: {err}", binary.display());
            emit_log(event_tx, repaint_ctx, LogLevel::Error, "backend", &msg);
            emit_state(
                event_tx,
                repaint_ctx,
                generation,
                ServerLifecycleState::Failed(msg),
            );
            return None;
        }
    };

    let pid = child.id();
    active_pid.store(pid, Ordering::SeqCst);

    emit_state(
        event_tx,
        repaint_ctx,
        generation,
        ServerLifecycleState::Starting {
            model_id: spec.model_id.clone(),
            model_name: spec.model_name.clone(),
            pid: Some(pid),
        },
    );

    let last_error: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));

    if let Some(stdout) = child.stdout.take() {
        spawn_log_reader(
            stdout,
            "llama-server",
            event_tx.clone(),
            repaint_ctx.clone(),
            last_error.clone(),
        );
    }
    if let Some(stderr) = child.stderr.take() {
        spawn_log_reader(
            stderr,
            "llama-server",
            event_tx.clone(),
            repaint_ctx.clone(),
            last_error.clone(),
        );
    }

    Some(ActiveChild {
        generation,
        child,
        spec,
        ready: false,
        started_at: Instant::now(),
        warned_slow_start: false,
        last_probe: Instant::now() - Duration::from_secs(1),
        last_error,
    })
}

fn spawn_log_reader<R: std::io::Read + Send + 'static>(
    reader: R,
    source: &'static str,
    event_tx: mpsc::Sender<BackendEvent>,
    repaint_ctx: Option<egui::Context>,
    last_error: Arc<Mutex<Option<String>>>,
) {
    let _ = std::thread::Builder::new()
        .name("kiln-llama-log".to_owned())
        .spawn(move || {
            let buf = BufReader::new(reader);
            let mut last_repaint: Option<Instant> = None;
            for line in buf.lines().map_while(Result::ok) {
                let cleaned = strip_ansi_codes(line.trim());
                if cleaned.is_empty() {
                    continue;
                }
                let level = classify_llama_log(&cleaned);
                if level == LogLevel::Error
                    && let Ok(mut guard) = last_error.lock()
                {
                    *guard = Some(cleaned.clone());
                }
                let _ = event_tx.send(BackendEvent::Log {
                    level,
                    source: source.to_owned(),
                    message: cleaned,
                });
                if let Some(ctx) = &repaint_ctx {
                    let due =
                        last_repaint.is_none_or(|prev| prev.elapsed() >= Duration::from_millis(25));
                    if due {
                        ctx.request_repaint();
                        last_repaint = Some(Instant::now());
                    }
                }
            }
            if let Some(ctx) = &repaint_ctx {
                ctx.request_repaint();
            }
        });
}

pub fn classify_llama_log(line: &str) -> LogLevel {
    let lower = line.to_lowercase();
    let is_error = lower.starts_with("error:")
        || lower.contains(" error:")
        || lower.contains("[error]")
        || lower.contains("fatal")
        || lower.contains("out of memory")
        || lower.contains("cuda error")
        || lower.contains("metal error")
        || lower.contains("ggml_metal_init: error")
        || lower.contains("ggml_assert")
        || lower.contains("failed to ")
        || lower.contains("segmentation fault");
    if is_error {
        LogLevel::Error
    } else if lower.starts_with("warn")
        || lower.contains(" warn")
        || lower.contains("[warn")
        || lower.contains("warning:")
    {
        LogLevel::Warn
    } else if lower.contains("tok/s")
        || lower.contains("tokens per second")
        || lower.contains("eval time")
        || lower.contains("slot ")
        || lower.contains("prompt eval")
    {
        LogLevel::Inference
    } else {
        LogLevel::Info
    }
}

pub fn strip_ansi_codes(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\x1b' {
            match chars.peek() {
                Some(&'[') => {
                    chars.next();
                    for next in chars.by_ref() {
                        if ('@'..='~').contains(&next) {
                            break;
                        }
                    }
                }
                Some(&']') => {
                    // OSC sequence terminated by BEL (\x07) or ST (\x1b\\)
                    chars.next();
                    while let Some(next) = chars.next() {
                        if next == '\x07' {
                            break;
                        }
                        if next == '\x1b' && chars.peek() == Some(&'\\') {
                            chars.next();
                            break;
                        }
                    }
                }
                _ => {}
            }
        } else if c != '\r' {
            out.push(c);
        }
    }
    out
}

fn stop_child(
    running: &mut Option<ActiveChild>,
    active_pid: &Arc<AtomicU32>,
    event_tx: &mpsc::Sender<BackendEvent>,
    repaint_ctx: &Option<egui::Context>,
) {
    let Some(mut active) = running.take() else {
        active_pid.store(0, Ordering::SeqCst);
        return;
    };

    let pid = active.child.id();
    if matches!(active.child.try_wait(), Ok(Some(_))) {
        active_pid.store(0, Ordering::SeqCst);
        return;
    }

    emit_log(
        event_tx,
        repaint_ctx,
        LogLevel::Info,
        "backend",
        format!("Stopping bundled llama-server (PID {pid})..."),
    );

    #[cfg(unix)]
    unsafe {
        libc::kill(pid as libc::pid_t, libc::SIGTERM);
    }

    let deadline = Instant::now() + Duration::from_secs(3);
    let mut exited = false;
    while Instant::now() < deadline {
        match active.child.try_wait() {
            Ok(Some(_)) => {
                exited = true;
                break;
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(50)),
            Err(_) => {
                exited = true;
                break;
            }
        }
    }

    if !exited {
        let _ = active.child.kill();
        let _ = active.child.wait();
    }

    active_pid.store(0, Ordering::SeqCst);
    emit_log(
        event_tx,
        repaint_ctx,
        LogLevel::Info,
        "backend",
        format!("Bundled llama-server (PID {pid}) stopped."),
    );
}

fn terminate_pid_fallback(pid: u32) {
    #[cfg(unix)]
    unsafe {
        let p = pid as libc::pid_t;
        if libc::kill(p, libc::SIGTERM) == 0 {
            let deadline = Instant::now() + Duration::from_millis(1200);
            while Instant::now() < deadline {
                if libc::kill(p, 0) != 0 {
                    return;
                }
                std::thread::sleep(Duration::from_millis(40));
            }
            libc::kill(p, libc::SIGKILL);
        }
    }
    #[cfg(not(unix))]
    let _ = pid;
}

fn is_tcp_port_open(host: &str, port: u16) -> bool {
    let addr_str = format_host_port(host, port);
    let Ok(addrs) = addr_str.to_socket_addrs() else {
        return false;
    };
    for addr in addrs.take(2) {
        if TcpStream::connect_timeout(&addr, Duration::from_millis(250)).is_ok() {
            return true;
        }
    }
    false
}

fn probe_health(client: &reqwest::blocking::Client, spec: &LaunchSpec) -> bool {
    let url = format!("{}/health", spec.base_url());
    let mut req = client.get(&url);
    if !spec.api_key.trim().is_empty() {
        req = req.bearer_auth(spec.api_key.trim());
    }
    match req.send() {
        Ok(resp) => resp.status().is_success(),
        Err(_) => false,
    }
}

fn probe_models_endpoint(
    client: &reqwest::blocking::Client,
    spec: &LaunchSpec,
) -> Option<Vec<String>> {
    let url = format!("{}/v1/models", spec.base_url());
    let mut req = client.get(&url).header("Accept", "application/json");
    if !spec.api_key.trim().is_empty() {
        req = req.bearer_auth(spec.api_key.trim());
    }
    let resp = req.send().ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let val = resp.json::<Value>().ok()?;
    let models = val
        .get("data")
        .and_then(|d| d.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|item| item.get("id").and_then(|id| id.as_str()).map(String::from))
                .collect()
        })
        .unwrap_or_default();
    Some(models)
}

pub fn model_exists_on_disk(file_path: &str) -> bool {
    !file_path.starts_with("http")
        && !file_path.trim().is_empty()
        && expand_tilde(file_path).is_file()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_spec() -> LaunchSpec {
        LaunchSpec {
            binary_override: String::new(),
            model_id: "qwen4-35b-a3b-cloudroom-4bit".to_owned(),
            model_name: "Qwen4".to_owned(),
            model_path: PathBuf::from("/tmp/test.gguf"),
            mmproj_path: None,
            model_layers: 40,
            host: "127.0.0.1".to_owned(),
            port: 8080,
            parallel_slots: 1,
            cors_enabled: true,
            api_key: "super-secret".to_owned(),
            context_length: 16_384,
            gpu_layers: 40,
            flash_attention: true,
            kv_cache_quant: KvCacheQuant::Q8_0,
            lazy_mmap: true,
        }
    }

    #[test]
    fn resolves_bundled_llama_server() {
        // Verify macOS .app bundle candidate ordering (Contents/MacOS -> Contents/Resources/runtime/llama-server)
        let mac_exe_dir = PathBuf::from("/Applications/Kiln.app/Contents/MacOS");
        let candidates = exe_relative_server_candidates(&mac_exe_dir);
        assert!(
            candidates.contains(&PathBuf::from(
                "/Applications/Kiln.app/Contents/Resources/runtime/llama-server"
            )),
            "expected macOS .app Resources/runtime/llama-server candidate"
        );

        // Verify Metal error log classification
        assert_eq!(
            classify_llama_log("ggml_metal_init: error: failed to allocate buffer"),
            LogLevel::Error
        );

        // When local runtime/llama-server exists in workspace, confirm it resolves first.
        let local_runtime = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("runtime")
            .join("llama-server");
        if local_runtime.is_file() {
            let bin = resolve_server_binary("");
            assert!(
                bin.is_some(),
                "expected bundled runtime/llama-server to be found"
            );
            let bin = bin.unwrap();
            assert!(
                bin.ends_with("runtime/llama-server"),
                "expected bundled runtime/llama-server first, got {}",
                bin.display()
            );
        }
    }

    #[test]
    fn builds_expected_launch_args_without_leaking_api_key() {
        let spec = sample_spec();
        let args = build_launch_args(&spec);
        assert!(args.windows(2).any(|w| w == ["-m", "/tmp/test.gguf"]));
        assert!(
            args.windows(2)
                .any(|w| w == ["--alias", "qwen4-35b-a3b-cloudroom-4bit"])
        );
        assert!(args.windows(2).any(|w| w == ["--load-mode", "mmap"]));
        assert!(args.windows(2).any(|w| w == ["--lazy-mode", "on"]));
        assert!(args.windows(2).any(|w| w == ["--fit", "on"]));
        assert!(args.windows(2).any(|w| w == ["-fa", "on"]));
        assert!(args.windows(2).any(|w| w == ["-c", "16384"]));
        assert!(args.windows(2).any(|w| w == ["-ctk", "q8_0"]));
        assert!(args.windows(2).any(|w| w == ["--port", "8080"]));
        assert!(args.windows(2).any(|w| w == ["--cors-origins", "*"]));
        assert!(!args.iter().any(|a| a == "-ngl"));
        assert!(!args.iter().any(|a| a == "--api-key" || a == "super-secret"));

        let mut cpu_spec = sample_spec();
        cpu_spec.gpu_layers = 0;
        let cpu_args = build_launch_args(&cpu_spec);
        assert!(cpu_args.windows(2).any(|w| w == ["--fit", "off"]));
        assert!(cpu_args.windows(2).any(|w| w == ["-ngl", "0"]));
    }

    #[test]
    fn formats_ipv6_host_port_and_strips_ansi_and_classifies_logs() {
        assert_eq!(format_host_port("::1", 8080), "[::1]:8080");
        assert_eq!(format_host_port("[::1]", 8080), "[::1]:8080");
        assert_eq!(format_host_port("127.0.0.1", 8080), "127.0.0.1:8080");

        let stripped = strip_ansi_codes("\x1b[32mReady\x1b[0m\x1b]0;title\x07\r");
        assert_eq!(stripped, "Ready");

        assert_eq!(
            classify_llama_log("loaded 0 errors in 12ms"),
            LogLevel::Info
        );
        assert_eq!(
            classify_llama_log("error: failed to allocate CUDA buffer"),
            LogLevel::Error
        );
        assert_eq!(classify_llama_log("warning: low VRAM"), LogLevel::Warn);
        assert_eq!(
            classify_llama_log("slot 0: eval time = 100ms (42.5 tok/s)"),
            LogLevel::Inference
        );
    }

    #[test]
    fn stops_child_cleanly_on_drop() {
        let dummy_model =
            std::env::temp_dir().join(format!("kiln-dummy-model-{}.gguf", std::process::id()));
        std::fs::write(&dummy_model, b"dummy").expect("write dummy model");

        let script =
            std::env::temp_dir().join(format!("kiln-fake-server-{}.sh", std::process::id()));
        std::fs::write(
            &script,
            "#!/bin/sh\nif [ \"$1\" = \"--help\" ]; then exit 0; fi\nexec sleep 60\n",
        )
        .expect("write fake server");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mut perms = std::fs::metadata(&script).unwrap().permissions();
            perms.set_mode(0o755);
            std::fs::set_permissions(&script, perms).unwrap();
        }

        let mut mgr = BackendServerManager::new(None);
        let spec = LaunchSpec {
            binary_override: script.to_string_lossy().into_owned(),
            model_id: "test-model".to_owned(),
            model_name: "Test".to_owned(),
            model_path: dummy_model.clone(),
            mmproj_path: None,
            model_layers: 10,
            host: "127.0.0.1".to_owned(),
            port: 19876,
            parallel_slots: 1,
            cors_enabled: true,
            api_key: String::new(),
            context_length: 4096,
            gpu_layers: 10,
            flash_attention: true,
            kv_cache_quant: KvCacheQuant::Q8_0,
            lazy_mmap: true,
        };
        mgr.start(spec);

        let mut spawned_pid = None;
        let deadline = Instant::now() + Duration::from_secs(3);
        while Instant::now() < deadline {
            mgr.drain_events();
            if let Some(pid) = mgr.state.pid() {
                spawned_pid = Some(pid);
                break;
            }
            std::thread::sleep(Duration::from_millis(30));
        }

        let pid = spawned_pid.expect("expected fake server to spawn with a PID");
        drop(mgr);

        #[cfg(unix)]
        {
            let alive = unsafe { libc::kill(pid as libc::pid_t, 0) == 0 };
            assert!(!alive, "expected child PID {pid} to be terminated on Drop");
        }

        let _ = std::fs::remove_file(&dummy_model);
        let _ = std::fs::remove_file(&script);
    }
}
