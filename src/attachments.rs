use std::fs::{self, File};
use std::io::Read;
use std::path::Path;
use std::process::Command;

use base64::Engine;
use chrono::Local;

use crate::types::AttachedFile;

pub const MAX_ATTACHMENT_CHARS: usize = 60_000;
const MAX_TEXT_READ_BYTES: u64 = 512 * 1024; // 512 KiB bounded read for text files
const MAX_IMAGE_BYTES: u64 = 12 * 1024 * 1024; // 12 MiB cap for vision images
const MAX_PDF_BYTES: u64 = 50 * 1024 * 1024; // 50 MiB cap before invoking pdftotext

pub fn image_mime_for_extension(ext: &str) -> Option<&'static str> {
    match ext.to_ascii_lowercase().as_str() {
        "png" => Some("image/png"),
        "jpg" | "jpeg" => Some("image/jpeg"),
        "webp" => Some("image/webp"),
        "gif" => Some("image/gif"),
        _ => None,
    }
}

pub fn load_attachment_from_path(path: &Path, idx: usize) -> Result<AttachedFile, String> {
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("file.txt")
        .to_owned();

    let meta = fs::metadata(path).map_err(|e| format!("Could not read {name}: {e}"))?;
    if !meta.is_file() {
        return Err(format!("{name} is not a regular file."));
    }
    let file_len = meta.len();

    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");

    if let Some(mime) = image_mime_for_extension(ext) {
        if file_len > MAX_IMAGE_BYTES {
            return Err(format!(
                "{name} is too large for an image attachment ({:.1} MB, max 12 MB).",
                file_len as f64 / 1_048_576.0
            ));
        }
        let bytes = fs::read(path).map_err(|e| format!("Could not read image {name}: {e}"))?;
        return build_image_attachment(&name, mime, &bytes, idx);
    }

    if ext.eq_ignore_ascii_case("pdf") {
        if file_len > MAX_PDF_BYTES {
            return Err(format!("{name} exceeds the 50 MB PDF attachment limit."));
        }
        return load_pdf_from_path(&name, path, idx);
    }

    // Bounded read so accidentally dropping a multi-GB binary file can never OOM the app.
    let file = File::open(path).map_err(|e| format!("Could not open {name}: {e}"))?;
    let mut buf = Vec::with_capacity((file_len.min(MAX_TEXT_READ_BYTES)) as usize);
    file.take(MAX_TEXT_READ_BYTES)
        .read_to_end(&mut buf)
        .map_err(|e| format!("Could not read {name}: {e}"))?;

    let was_byte_clipped = file_len > MAX_TEXT_READ_BYTES;
    load_attachment_from_bytes_inner(&name, &buf, file_len as usize, was_byte_clipped, idx)
}

pub fn load_attachment_from_bytes(
    name: &str,
    bytes: &[u8],
    idx: usize,
) -> Result<AttachedFile, String> {
    let ext = Path::new(name)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("");

    if let Some(mime) = image_mime_for_extension(ext) {
        if bytes.len() as u64 > MAX_IMAGE_BYTES {
            return Err(format!("{name} exceeds the 12 MB image attachment limit."));
        }
        return build_image_attachment(name, mime, bytes, idx);
    }

    if ext.eq_ignore_ascii_case("pdf") {
        if bytes.len() as u64 > MAX_PDF_BYTES {
            return Err(format!("{name} exceeds the 50 MB PDF attachment limit."));
        }
        let tmp_path = std::env::temp_dir().join(format!(
            "kiln-drop-{}-{}-{idx}.pdf",
            std::process::id(),
            Local::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        fs::write(&tmp_path, bytes).map_err(|e| format!("Could not stage PDF {name}: {e}"))?;
        let res = load_pdf_from_path(name, &tmp_path, idx);
        let _ = fs::remove_file(&tmp_path);
        return res;
    }

    let capped = &bytes[..bytes.len().min(MAX_TEXT_READ_BYTES as usize)];
    let was_byte_clipped = bytes.len() as u64 > MAX_TEXT_READ_BYTES;
    load_attachment_from_bytes_inner(name, capped, bytes.len(), was_byte_clipped, idx)
}

fn try_pdftotext(bin: &str, path: &Path) -> Option<String> {
    let first_try = Command::new(bin)
        .arg("-nopgbrk")
        .arg("--")
        .arg(path)
        .arg("-")
        .output();

    let output = match first_try {
        Ok(out) if out.status.success() => out,
        _ => Command::new(bin)
            .arg("--")
            .arg(path)
            .arg("-")
            .output()
            .ok()?,
    };
    if !output.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&output.stdout).into_owned())
}

#[cfg(target_os = "macos")]
fn try_macos_pdfkit(path: &Path) -> Option<String> {
    let script = r#"
ObjC.import('Foundation');
ObjC.import('PDFKit');
function run(argv) {
    var url = $.NSURL.fileURLWithPath(argv[0]);
    var doc = $.PDFDocument.alloc.initWithURL(url);
    if (!doc || doc.isNil()) { return ''; }
    var text = doc.string;
    return (text && !text.isNil()) ? ObjC.unwrap(text) : '';
}
"#;
    let output = Command::new("/usr/bin/osascript")
        .args(["-l", "JavaScript", "-e", script, "--"])
        .arg(path)
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&output.stdout).into_owned())
}

fn load_pdf_from_path(name: &str, path: &Path, idx: usize) -> Result<AttachedFile, String> {
    #[cfg(target_os = "macos")]
    let candidates: &[&str] = &[
        "pdftotext",
        "/opt/homebrew/bin/pdftotext",
        "/usr/local/bin/pdftotext",
    ];
    #[cfg(not(target_os = "macos"))]
    let candidates: &[&str] = &["pdftotext"];

    let mut extracted: Option<String> = None;
    for &bin in candidates {
        if let Some(raw) = try_pdftotext(bin, path) {
            extracted = Some(raw);
            break;
        }
    }

    #[cfg(target_os = "macos")]
    if extracted.is_none() {
        extracted = try_macos_pdfkit(path);
    }

    let raw = extracted.ok_or_else(|| {
        if cfg!(target_os = "macos") {
            format!("Could not extract text from PDF {name} (install poppler or verify the file).")
        } else {
            format!("Could not extract text from {name} (pdftotext not available).")
        }
    })?;

    let cleaned = clean_extracted_pdf_text(&raw);
    if cleaned.is_empty() {
        return Err(format!("{name} has no extractable text (scanned PDF?)."));
    }
    build_text_attachment(name, cleaned, false, idx)
}

fn load_attachment_from_bytes_inner(
    name: &str,
    bytes: &[u8],
    original_size_bytes: usize,
    was_byte_clipped: bool,
    idx: usize,
) -> Result<AttachedFile, String> {
    let probe_len = bytes.len().min(8192);
    if bytes[..probe_len].contains(&0) {
        return Err(format!(
            "{name} is a binary file and cannot be attached as text."
        ));
    }
    let text = match std::str::from_utf8(bytes) {
        Ok(s) => s.to_owned(),
        Err(_) => String::from_utf8_lossy(bytes).into_owned(),
    };
    let mut att = build_text_attachment(name, text, was_byte_clipped, idx)?;
    att.size_bytes = original_size_bytes;
    Ok(att)
}

fn build_image_attachment(
    name: &str,
    mime: &str,
    bytes: &[u8],
    idx: usize,
) -> Result<AttachedFile, String> {
    if bytes.is_empty() {
        return Err(format!("{name} is empty."));
    }
    let b64 = base64::engine::general_purpose::STANDARD.encode(bytes);
    let data_url = format!("data:{mime};base64,{b64}");
    Ok(AttachedFile {
        id: format!("att-{}-{idx}", Local::now().timestamp_millis()),
        name: name.to_owned(),
        size_bytes: bytes.len(),
        content: String::new(),
        char_count: 0,
        mime_type: Some(mime.to_owned()),
        image_data_url: Some(data_url),
    })
}

fn build_text_attachment(
    name: &str,
    text: String,
    was_byte_clipped: bool,
    idx: usize,
) -> Result<AttachedFile, String> {
    let size_bytes = text.len();
    let total_chars = text.chars().count();
    let mut clipped: String = text.chars().take(MAX_ATTACHMENT_CHARS).collect();
    if was_byte_clipped || total_chars > MAX_ATTACHMENT_CHARS {
        clipped.push_str("\n\n[... truncated for context length ...]");
    }
    let char_count = clipped.chars().count();
    Ok(AttachedFile {
        id: format!("att-{}-{idx}", Local::now().timestamp_millis()),
        name: name.to_owned(),
        size_bytes,
        content: clipped,
        char_count,
        mime_type: Some("text/plain".to_owned()),
        image_data_url: None,
    })
}

pub fn clean_extracted_pdf_text(raw: &str) -> String {
    let mut out_lines: Vec<String> = Vec::new();
    let mut blank_run = 0usize;
    for page in raw.split('\u{000C}') {
        for line in page.lines() {
            let collapsed = line.split_whitespace().collect::<Vec<_>>().join(" ");
            if collapsed.is_empty() {
                blank_run += 1;
                if blank_run == 1 && !out_lines.is_empty() {
                    out_lines.push(String::new());
                }
            } else {
                blank_run = 0;
                out_lines.push(collapsed);
            }
        }
        if !out_lines.is_empty() && !out_lines.last().is_some_and(String::is_empty) {
            out_lines.push(String::new());
            blank_run = 1;
        }
    }
    while out_lines.last().is_some_and(String::is_empty) {
        out_lines.pop();
    }
    out_lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loads_utf8_lossy_images_and_rejects_binary() {
        let ok = load_attachment_from_bytes("notes.txt", b"hello kiln", 0).unwrap();
        assert_eq!(ok.name, "notes.txt");
        assert_eq!(ok.content, "hello kiln");
        assert_eq!(ok.size_bytes, 10);
        assert_eq!(ok.char_count, 10);
        assert!(!ok.is_image());

        let lossy = load_attachment_from_bytes("latin.txt", b"caf\xe9", 1).unwrap();
        assert!(lossy.content.starts_with("caf"));

        let bin = load_attachment_from_bytes("archive.bin", b"\x7fELF\x00\x00", 2);
        assert!(bin.is_err());

        let img = load_attachment_from_bytes("photo.png", b"\x89PNG\r\n\x1a\n\x00\x00", 3).unwrap();
        assert!(img.is_image());
        assert_eq!(img.mime_type.as_deref(), Some("image/png"));
        assert!(
            img.image_data_url
                .as_deref()
                .unwrap()
                .starts_with("data:image/png;base64,")
        );

        let pdf_cleaned = clean_extracted_pdf_text("   Hello    world  \n\n\n\x0C   Page   two \n");
        assert_eq!(pdf_cleaned, "Hello world\n\nPage two");
    }

    #[test]
    fn bounds_large_text_files_without_reading_all() {
        let dir = std::env::temp_dir().join(format!("kiln-att-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let big = dir.join("big.log");
        let payload = "a".repeat(700_000);
        fs::write(&big, &payload).unwrap();

        let att = load_attachment_from_path(&big, 0).unwrap();
        assert_eq!(att.size_bytes, 700_000);
        assert!(att.content.contains("truncated for context length"));
        assert!(att.char_count < 61_000);

        let _ = fs::remove_dir_all(&dir);
    }
}
