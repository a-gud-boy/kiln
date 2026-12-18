use std::fs::{self, File};
use std::io::{self, BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use crate::types::KvCacheQuant;

const GGUF_MAGIC: &[u8; 4] = b"GGUF";
const MAX_KV_PAIRS: u64 = 16_384;
const MAX_STRING_BYTES: u64 = 1_048_576; // 1 MiB safety cap per metadata string
const MAX_ARRAY_LEN: u64 = 1_000_000;

#[derive(Debug, Clone, Default)]
pub struct GgufMetadata {
    pub name: Option<String>,
    pub architecture: Option<String>,
    pub size_label: Option<String>,
    pub quantization: Option<String>,
    pub block_count: Option<u32>,
    pub context_length: Option<u32>,
}

/// Reads metadata from the header of a GGUF v2/v3 file without loading tensors.
pub fn parse_gguf_header(path: &Path) -> Option<GgufMetadata> {
    let file = File::open(path).ok()?;
    let mut reader = BufReader::with_capacity(64 * 1024, file);
    parse_gguf_from_reader(&mut reader).ok()
}

fn parse_gguf_from_reader<R: Read + Seek>(r: &mut R) -> io::Result<GgufMetadata> {
    let mut magic = [0u8; 4];
    r.read_exact(&mut magic)?;
    if &magic != GGUF_MAGIC {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "not a GGUF file",
        ));
    }

    let version = read_u32(r)?;
    if !(2..=3).contains(&version) {
        return Err(io::Error::new(
            io::ErrorKind::Unsupported,
            format!("unsupported GGUF version {version}"),
        ));
    }

    let _tensor_count = read_u64(r)?;
    let kv_count = read_u64(r)?;
    if kv_count > MAX_KV_PAIRS {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "excessive GGUF metadata count",
        ));
    }

    let mut meta = GgufMetadata::default();
    let mut block_counts: Vec<(String, u32)> = Vec::new();
    let mut context_lengths: Vec<(String, u32)> = Vec::new();

    for _ in 0..kv_count {
        let key = read_string(r)?;
        let val_type = read_u32(r)?;

        match key.as_str() {
            "general.name" => {
                if val_type == 8 {
                    let s = read_string(r)?;
                    if !s.trim().is_empty() {
                        meta.name = Some(s.trim().to_owned());
                    }
                } else {
                    skip_value(r, val_type)?;
                }
            }
            "general.architecture" => {
                if val_type == 8 {
                    let s = read_string(r)?;
                    if !s.trim().is_empty() {
                        meta.architecture = Some(s.trim().to_owned());
                    }
                } else {
                    skip_value(r, val_type)?;
                }
            }
            "general.size_label" => {
                if val_type == 8 {
                    let s = read_string(r)?;
                    if !s.trim().is_empty() {
                        meta.size_label = Some(s.trim().to_owned());
                    }
                } else {
                    skip_value(r, val_type)?;
                }
            }
            "general.file_type" => {
                if let Some(ft) = read_int_as_u32(r, val_type)? {
                    meta.quantization = file_type_to_quant(ft).map(str::to_owned);
                }
            }
            k if k.ends_with(".block_count") => {
                if let Some(v) = read_int_as_u32(r, val_type)? {
                    let prefix = k.trim_end_matches(".block_count").to_owned();
                    block_counts.push((prefix, v));
                }
            }
            k if k.ends_with(".context_length") => {
                if let Some(v) = read_int_as_u32(r, val_type)? {
                    let prefix = k.trim_end_matches(".context_length").to_owned();
                    context_lengths.push((prefix, v));
                }
            }
            _ => {
                skip_value(r, val_type)?;
            }
        }
    }

    if let Some(arch) = &meta.architecture {
        meta.block_count = block_counts
            .iter()
            .find(|(p, _)| p == arch)
            .or_else(|| block_counts.first())
            .map(|(_, v)| *v);
        meta.context_length = context_lengths
            .iter()
            .find(|(p, _)| p == arch)
            .or_else(|| context_lengths.first())
            .map(|(_, v)| *v);
    } else {
        meta.block_count = block_counts.first().map(|(_, v)| *v);
        meta.context_length = context_lengths.first().map(|(_, v)| *v);
    }

    Ok(meta)
}

/// Maps `general.file_type` enum values from `llama.cpp` to display quantization labels.
pub fn file_type_to_quant(ft: u32) -> Option<&'static str> {
    match ft {
        0 => Some("F32"),
        1 => Some("F16"),
        2 => Some("Q4_0"),
        3 => Some("Q4_1"),
        7 => Some("Q8_0"),
        8 => Some("Q5_0"),
        9 => Some("Q5_1"),
        10 => Some("Q2_K"),
        11 => Some("Q3_K_S"),
        12 => Some("Q3_K_M"),
        13 => Some("Q3_K_L"),
        14 => Some("Q4_K_S"),
        15 => Some("Q4_K_M"),
        16 => Some("Q5_K_S"),
        17 => Some("Q5_K_M"),
        18 => Some("Q6_K"),
        19 => Some("IQ2_XXS"),
        20 => Some("IQ2_XS"),
        21 => Some("Q2_K_S"),
        22 => Some("IQ3_XS"),
        23 => Some("IQ3_XXS"),
        24 => Some("IQ1_S"),
        25 => Some("IQ4_NL"),
        26 => Some("IQ3_S"),
        27 => Some("IQ3_M"),
        28 => Some("IQ2_S"),
        29 => Some("IQ2_M"),
        30 => Some("IQ4_XS"),
        31 => Some("IQ1_M"),
        32 => Some("BF16"),
        36 => Some("TQ1_0"),
        37 => Some("TQ2_0"),
        38 => Some("MXFP4"),
        _ => None,
    }
}

/// Maps a GGUF `general.architecture` string to a clean display family name.
pub fn family_from_arch(arch: &str) -> String {
    let lower = arch.to_lowercase();
    if lower.starts_with("qwen4") {
        "Qwen 4".to_owned()
    } else if lower.starts_with("qwen3") {
        "Qwen 3".to_owned()
    } else if lower.starts_with("qwen2") {
        "Qwen 2".to_owned()
    } else if lower.contains("qwen") {
        "Qwen".to_owned()
    } else if lower.contains("deepseek") {
        "DeepSeek".to_owned()
    } else if lower.contains("gemma") {
        "Gemma".to_owned()
    } else if lower.contains("llama") {
        "Llama".to_owned()
    } else if lower.contains("mistral") || lower.contains("mixtral") {
        "Mistral".to_owned()
    } else if lower.contains("phi") {
        "Phi".to_owned()
    } else if lower.contains("command") {
        "Command-R".to_owned()
    } else if lower.contains("glm") {
        "GLM".to_owned()
    } else {
        let mut chars = arch.chars();
        match chars.next() {
            Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
            None => "Local GGUF".to_owned(),
        }
    }
}

/// Computes total disk bytes for a GGUF model, summing all shards if it is a split model
/// (`<prefix>-00001-of-0000N.gguf`).
pub fn total_gguf_size_bytes(path: &Path) -> u64 {
    let base_len = fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    let Some(file_name) = path.file_name().and_then(|n| n.to_str()) else {
        return base_len;
    };
    let lower = file_name.to_lowercase();
    let Some(pos) = lower.find("-00001-of-") else {
        return base_len;
    };
    let Some(parent) = path.parent() else {
        return base_len;
    };
    let prefix = &file_name[..pos];
    let suffix = &file_name[pos + "-00001".len()..]; // "-of-0000N.gguf"
    let Ok(entries) = fs::read_dir(parent) else {
        return base_len;
    };

    let mut total = 0u64;
    for entry in entries.flatten() {
        let p = entry.path();
        if !p.is_file() {
            continue;
        }
        let Some(name) = p.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if name.starts_with(prefix) && name.ends_with(suffix) {
            total = total.saturating_add(fs::metadata(&p).map(|m| m.len()).unwrap_or(0));
        }
    }
    if total > 0 { total } else { base_len }
}

/// Finds a sibling `mmproj*.gguf` multimodal projector file in the same directory as `model_path`.
pub fn find_sibling_mmproj(model_path: &Path) -> Option<PathBuf> {
    let parent = model_path.parent()?;
    let model_stem = model_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_lowercase();
    let entries = fs::read_dir(parent).ok()?;

    let mut candidates: Vec<PathBuf> = Vec::new();
    for entry in entries.flatten() {
        let p = entry.path();
        if !p.is_file() {
            continue;
        }
        let is_gguf = p
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("gguf"));
        if !is_gguf {
            continue;
        }
        let name = p
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_lowercase();
        if name.contains("mmproj") {
            candidates.push(p);
        }
    }

    if candidates.is_empty() {
        return None;
    }
    if candidates.len() == 1 {
        return candidates.into_iter().next();
    }

    // Prefer an mmproj whose filename shares the longest prefix with the model stem.
    candidates.sort_by_key(|p| {
        let n = p
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_lowercase();
        let common = n
            .chars()
            .zip(model_stem.chars())
            .take_while(|(a, b)| a == b)
            .count();
        std::cmp::Reverse(common)
    });
    candidates.into_iter().next()
}

/// Rough VRAM estimate (weights + KV cache + CUDA compute overhead) in GB.
pub fn estimate_vram_gb(size_gb: f32, context_length: u32, kv_quant: KvCacheQuant) -> f32 {
    if size_gb <= 0.05 {
        return 0.0;
    }
    let kv_factor = match kv_quant {
        KvCacheQuant::Fp16 => 1.0,
        KvCacheQuant::Q8_0 => 0.55,
        KvCacheQuant::Q4_0 => 0.30,
    };
    let kv_gb = (context_length as f32 / 16_384.0) * (size_gb * 0.14).clamp(0.4, 3.0) * kv_factor;
    let overhead_gb = 0.6;
    ((size_gb + kv_gb + overhead_gb) * 10.0).round() / 10.0
}

fn read_u32<R: Read>(r: &mut R) -> io::Result<u32> {
    let mut buf = [0u8; 4];
    r.read_exact(&mut buf)?;
    Ok(u32::from_le_bytes(buf))
}

fn read_u64<R: Read>(r: &mut R) -> io::Result<u64> {
    let mut buf = [0u8; 8];
    r.read_exact(&mut buf)?;
    Ok(u64::from_le_bytes(buf))
}

fn read_string<R: Read>(r: &mut R) -> io::Result<String> {
    let len = read_u64(r)?;
    if len > MAX_STRING_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "GGUF string exceeds safety cap",
        ));
    }
    let mut buf = vec![0u8; len as usize];
    r.read_exact(&mut buf)?;
    Ok(String::from_utf8_lossy(&buf).into_owned())
}

fn read_int_as_u32<R: Read + Seek>(r: &mut R, val_type: u32) -> io::Result<Option<u32>> {
    match val_type {
        0 => {
            let mut b = [0u8; 1];
            r.read_exact(&mut b)?;
            Ok(Some(u32::from(b[0])))
        }
        1 => {
            let mut b = [0u8; 1];
            r.read_exact(&mut b)?;
            Ok(u32::try_from(i8::from_le_bytes(b)).ok())
        }
        2 => {
            let mut b = [0u8; 2];
            r.read_exact(&mut b)?;
            Ok(Some(u32::from(u16::from_le_bytes(b))))
        }
        3 => {
            let mut b = [0u8; 2];
            r.read_exact(&mut b)?;
            Ok(u32::try_from(i16::from_le_bytes(b)).ok())
        }
        4 => Ok(Some(read_u32(r)?)),
        5 => {
            let mut b = [0u8; 4];
            r.read_exact(&mut b)?;
            Ok(u32::try_from(i32::from_le_bytes(b)).ok())
        }
        10 => Ok(u32::try_from(read_u64(r)?).ok()),
        11 => {
            let mut b = [0u8; 8];
            r.read_exact(&mut b)?;
            Ok(u32::try_from(i64::from_le_bytes(b)).ok())
        }
        other => {
            skip_value(r, other)?;
            Ok(None)
        }
    }
}

fn scalar_byte_width(val_type: u32) -> Option<i64> {
    match val_type {
        0 | 1 | 7 => Some(1), // uint8, int8, bool
        2 | 3 => Some(2),     // uint16, int16
        4..=6 => Some(4),     // uint32, int32, float32
        10..=12 => Some(8),   // uint64, int64, float64
        _ => None,
    }
}

fn skip_value<R: Read + Seek>(r: &mut R, val_type: u32) -> io::Result<()> {
    if let Some(width) = scalar_byte_width(val_type) {
        r.seek(SeekFrom::Current(width))?;
        return Ok(());
    }
    match val_type {
        8 => {
            let len = read_u64(r)?;
            if len > MAX_STRING_BYTES * 64 {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "GGUF skipped string too large",
                ));
            }
            r.seek(SeekFrom::Current(len as i64))?;
            Ok(())
        }
        9 => {
            let elem_type = read_u32(r)?;
            let count = read_u64(r)?;
            if count > MAX_ARRAY_LEN {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "GGUF array exceeds safety cap",
                ));
            }
            if let Some(width) = scalar_byte_width(elem_type) {
                let bytes = count.checked_mul(width as u64).ok_or_else(|| {
                    io::Error::new(io::ErrorKind::InvalidData, "GGUF array size overflow")
                })?;
                r.seek(SeekFrom::Current(bytes as i64))?;
            } else {
                for _ in 0..count {
                    skip_value(r, elem_type)?;
                }
            }
            Ok(())
        }
        _ => Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("unknown GGUF metadata type {val_type}"),
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn push_str(buf: &mut Vec<u8>, s: &str) {
        buf.extend_from_slice(&(s.len() as u64).to_le_bytes());
        buf.extend_from_slice(s.as_bytes());
    }

    fn build_synthetic_gguf() -> Vec<u8> {
        let mut buf = Vec::new();
        buf.extend_from_slice(b"GGUF");
        buf.extend_from_slice(&3u32.to_le_bytes()); // version 3
        buf.extend_from_slice(&0u64.to_le_bytes()); // tensor_count
        buf.extend_from_slice(&7u64.to_le_bytes()); // kv_count

        // 1. general.architecture = "qwen3"
        push_str(&mut buf, "general.architecture");
        buf.extend_from_slice(&8u32.to_le_bytes());
        push_str(&mut buf, "qwen3");

        // 2. general.name = "Qwen3-32B"
        push_str(&mut buf, "general.name");
        buf.extend_from_slice(&8u32.to_le_bytes());
        push_str(&mut buf, "Qwen3-32B");

        // 3. general.size_label = "32B"
        push_str(&mut buf, "general.size_label");
        buf.extend_from_slice(&8u32.to_le_bytes());
        push_str(&mut buf, "32B");

        // 4. general.file_type = 15 (Q4_K_M)
        push_str(&mut buf, "general.file_type");
        buf.extend_from_slice(&4u32.to_le_bytes());
        buf.extend_from_slice(&15u32.to_le_bytes());

        // 5. dummy array to test array skipping
        push_str(&mut buf, "tokenizer.ggml.scores");
        buf.extend_from_slice(&9u32.to_le_bytes()); // array
        buf.extend_from_slice(&6u32.to_le_bytes()); // f32
        buf.extend_from_slice(&3u64.to_le_bytes()); // len 3
        buf.extend_from_slice(&[0u8; 12]);

        // 6. qwen3.block_count = 64
        push_str(&mut buf, "qwen3.block_count");
        buf.extend_from_slice(&4u32.to_le_bytes());
        buf.extend_from_slice(&64u32.to_le_bytes());

        // 7. qwen3.context_length = 40960
        push_str(&mut buf, "qwen3.context_length");
        buf.extend_from_slice(&4u32.to_le_bytes());
        buf.extend_from_slice(&40_960u32.to_le_bytes());

        buf
    }

    #[test]
    fn parses_valid_gguf_v3_header() {
        let bytes = build_synthetic_gguf();
        let meta = parse_gguf_from_reader(&mut Cursor::new(bytes)).expect("parse gguf");
        assert_eq!(meta.name.as_deref(), Some("Qwen3-32B"));
        assert_eq!(meta.architecture.as_deref(), Some("qwen3"));
        assert_eq!(meta.size_label.as_deref(), Some("32B"));
        assert_eq!(meta.quantization.as_deref(), Some("Q4_K_M"));
        assert_eq!(meta.block_count, Some(64));
        assert_eq!(meta.context_length, Some(40_960));
    }

    #[test]
    fn rejects_non_gguf_and_truncated_headers() {
        assert!(parse_gguf_from_reader(&mut Cursor::new(b"NOT_GGUF")).is_err());
        assert!(parse_gguf_from_reader(&mut Cursor::new(b"GGUF\x03\x00")).is_err());
    }

    #[test]
    fn sums_split_shards_and_detects_sibling_mmproj() {
        let dir = std::env::temp_dir().join(format!("kiln-gguf-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let shard1 = dir.join("qwen-vl-00001-of-00002.gguf");
        let shard2 = dir.join("qwen-vl-00002-of-00002.gguf");
        let mmproj = dir.join("qwen-vl-mmproj-f16.gguf");
        fs::write(&shard1, vec![0u8; 1000]).unwrap();
        fs::write(&shard2, vec![0u8; 2500]).unwrap();
        fs::write(&mmproj, vec![0u8; 500]).unwrap();

        assert_eq!(total_gguf_size_bytes(&shard1), 3500);
        assert_eq!(find_sibling_mmproj(&shard1), Some(mmproj));

        let _ = fs::remove_dir_all(&dir);
    }
}
