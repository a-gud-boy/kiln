# Kiln

Native Rust desktop studio (`egui` / `eframe`) for running and managing local GGUF LLMs with an integrated `llama-server` supervisor or any external OpenAI-compatible backend.

## Features

- **Native desktop UI** for Linux and macOS (Apple Silicon / Metal)
- **Bundled `llama-server` lifecycle management** — automatic startup, health polling, live log console, capability probing, and clean shutdown
- **Local GGUF model library** — scans directories (default `~/models`), parses GGUF headers, detects vision `mmproj` sidecars, and estimates VRAM / Metal memory usage
- **Live hardware telemetry** — `nvidia-smi` VRAM polling on Linux NVIDIA systems and native `sysctl` / `system_profiler` / `vm_stat` Metal unified memory telemetry on macOS
- **Multimodal & document attachments** — images, code/text files, and PDF text extraction (`pdftotext` on Linux/macOS, with built-in Apple PDFKit fallback on macOS)
- **External backend mode** — connect to any external `llama-server`, Ollama, vLLM, or OpenAI-compatible HTTP endpoint

## Installation

Download the latest release from the [Releases](../../releases) page:

### macOS (Apple Silicon / Metal)

1. Download `kiln-<version>-macos-arm64.dmg`, open it, and drag **Kiln.app** to **Applications**.
2. Because releases are ad-hoc signed (not notarized with an Apple Developer ID), run this once in Terminal to clear the quarantine flag:

   ```bash
   xattr -dr com.apple.quarantine /Applications/Kiln.app
   ```

3. Launch **Kiln** from Applications. `llama-server` (Metal) is bundled inside `Kiln.app/Contents/Resources/runtime/`, or you can point Kiln to a custom binary (e.g. `brew install llama.cpp`).

### Linux (x86_64)

- **Vulkan / CPU**: Download `kiln-<version>-linux-x86_64-vulkan.tar.gz`
- **NVIDIA CUDA**: Download `kiln-<version>-linux-x86_64-cuda.tar.gz`

Extract and run:

```bash
tar -xzf kiln-<version>-linux-x86_64-vulkan.tar.gz
cd kiln-<version>-linux-x86_64-vulkan
./kiln
```

## Building from Source

Requires Rust (2024 edition / stable toolchain).

```bash
cargo build --release
```

### Linux system libraries

On Debian/Ubuntu:

```bash
sudo apt-get install -y pkg-config libxkbcommon-dev libwayland-dev libegl1-mesa-dev libgl1-mesa-dev libx11-dev libxcursor-dev libxi-dev libxrandr-dev
```

### Runtime discovery

Kiln looks for `llama-server` in the following order (unless overridden in **Backend** settings):

1. `<exe_dir>/runtime/llama-server` and `<exe_dir>/llama-server`
2. `Kiln.app/Contents/Resources/runtime/llama-server` (macOS `.app` bundle)
3. `./runtime/llama-server`
4. User data directory (`~/.local/share/kiln/runtime/llama-server` on Linux, `~/Library/Application Support/kiln/runtime/llama-server` on macOS)
5. `~/.local/bin/llama-server`, `/opt/homebrew/bin/llama-server`, `/usr/local/bin/llama-server`, and `$PATH`

## Keyboard Shortcuts

| Action | Linux | macOS |
| --- | --- | --- |
| New conversation | `Ctrl+N` | `⌘N` |
| Toggle sidebar | `Ctrl+B` | `⌘B` |
| Toggle parameters | `Ctrl+I` | `⌘I` |
| Switch view (Chat / Models / Server / Backend) | `Ctrl+1`–`4` | `⌘1`–`4` |
| Stop generation | `Esc` | `Esc` |
