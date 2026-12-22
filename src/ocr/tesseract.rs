//! Free Tesseract CLI OCR backend (`tesseract`).
//!
//! Invokes `tesseract stdin stdout -l <langs> --psm 6 tsv` (falling back to
//! `--psm 7` for single-line snips when `--psm 6` produces no text), intersects
//! configured languages with installed tessdata packs, and maps bounding boxes
//! back to original screenshot coordinates.

use std::io::{Cursor, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::time::Instant;

use image::{DynamicImage, ImageFormat};
use unicode_normalization::UnicodeNormalization;

use crate::models::{OcrBox, OcrResult};
use crate::ocr::preprocess::PreprocessMeta;

/// Tesseract CLI OCR wrapper with cached binary & language discovery.
#[derive(Debug, Default)]
pub struct TesseractOcr {
    binary: OnceLock<Option<PathBuf>>,
    installed_langs: OnceLock<Vec<String>>,
}

impl TesseractOcr {
    /// Creates a new `TesseractOcr` wrapper.
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns the discovered `tesseract` executable path, if installed.
    pub fn binary_path(&self) -> Option<&PathBuf> {
        self.binary.get_or_init(discover_tesseract_binary).as_ref()
    }

    /// Returns `true` if `tesseract` is installed and executable.
    pub fn is_available(&self) -> bool {
        self.binary_path().is_some()
    }

    /// Returns the list of language packs installed in Tesseract (e.g., `["eng", "vie"]`).
    pub fn installed_languages(&self) -> &[String] {
        self.installed_langs.get_or_init(|| {
            let Some(bin) = self.binary_path() else {
                return Vec::new();
            };
            query_installed_langs(bin)
        })
    }

    /// Resolves configured Pili language codes against installed Tesseract languages.
    pub fn resolve_lang_arg(&self, configured_langs: &[String]) -> String {
        resolve_tesseract_langs(configured_langs, self.installed_languages())
    }

    /// Runs Tesseract OCR on a preprocessed image and maps boxes back to original coordinates.
    pub fn recognize(
        &self,
        preprocessed: &DynamicImage,
        configured_langs: &[String],
        meta: &PreprocessMeta,
    ) -> OcrResult {
        let start = Instant::now();
        let Some(bin) = self.binary_path() else {
            return OcrResult {
                engine: "tesseract".to_string(),
                duration_ms: start.elapsed().as_secs_f64() * 1000.0,
                error: Some("Tesseract executable was not found on PATH".to_string()),
                ..OcrResult::default()
            };
        };

        let mut png_bytes: Vec<u8> = Vec::new();
        if let Err(err) = preprocessed.write_to(&mut Cursor::new(&mut png_bytes), ImageFormat::Png) {
            return OcrResult {
                engine: "tesseract".to_string(),
                duration_ms: start.elapsed().as_secs_f64() * 1000.0,
                error: Some(format!("Failed encoding PNG for Tesseract: {err}")),
                ..OcrResult::default()
            };
        }

        let lang_arg = self.resolve_lang_arg(configured_langs);

        // Pass 1: --psm 6 (uniform block of text).
        let (mut text, mut boxes, mut conf, mut last_err) =
            match run_tesseract_tsv(bin, &png_bytes, &lang_arg, "6") {
                Ok(tsv) => {
                    let (t, b, c) = parse_tesseract_tsv(&tsv, meta);
                    (t, b, c, None)
                }
                Err(err) => (String::new(), Vec::new(), 0.0, Some(err)),
            };

        // Pass 2: fallback to --psm 7 (single text line) when --psm 6 found nothing.
        if text.trim().is_empty() {
            match run_tesseract_tsv(bin, &png_bytes, &lang_arg, "7") {
                Ok(tsv) => {
                    let (t7, b7, c7) = parse_tesseract_tsv(&tsv, meta);
                    if !t7.trim().is_empty() {
                        text = t7;
                        boxes = b7;
                        conf = c7;
                        last_err = None;
                    }
                }
                Err(err) => {
                    if last_err.is_none() {
                        last_err = Some(err);
                    }
                }
            }
        }

        OcrResult {
            text,
            boxes,
            engine: "tesseract".to_string(),
            confidence: conf,
            duration_ms: start.elapsed().as_secs_f64() * 1000.0,
            image_hash: String::new(),
            error: last_err,
        }
    }
}

/// Maps Pili short language codes (`"en"`, `"vi"`, `"ja"`, ...) to Tesseract tessdata codes
/// and intersects them with `installed`.
pub fn resolve_tesseract_langs(configured: &[String], installed: &[String]) -> String {
    let mut selected: Vec<String> = Vec::new();

    for raw in configured {
        let code = map_to_tesseract_lang(raw);
        if code.is_empty() {
            continue;
        }
        let allowed = installed.is_empty() || installed.iter().any(|inst| inst == &code);
        if allowed && !selected.iter().any(|s| s == &code) {
            selected.push(code);
        }
    }

    if selected.is_empty() {
        if installed.iter().any(|l| l == "eng") {
            selected.push("eng".to_string());
        } else if let Some(first) = installed.iter().find(|l| l.as_str() != "osd") {
            selected.push(first.clone());
        } else {
            selected.push("eng".to_string());
        }
    }

    // Tesseract LSTM preserves Vietnamese diacritics far better when `vie` precedes `eng`,
    // while retaining full English accuracy because `vie` covers the Latin alphabet.
    if let (Some(vie_idx), Some(eng_idx)) = (
        selected.iter().position(|l| l == "vie"),
        selected.iter().position(|l| l == "eng"),
    ) {
        if vie_idx > eng_idx {
            selected.swap(vie_idx, eng_idx);
        }
    }

    selected.join("+")
}

/// Parses Tesseract `tsv` output into `(joined_text, mapped_boxes, average_confidence)`.
pub fn parse_tesseract_tsv(tsv: &str, meta: &PreprocessMeta) -> (String, Vec<OcrBox>, f32) {
    let mut boxes: Vec<OcrBox> = Vec::new();
    let mut lines: Vec<((i32, i32, i32), Vec<String>)> = Vec::new();
    let mut conf_sum: f32 = 0.0;

    for (line_idx, raw_line) in tsv.lines().enumerate() {
        if line_idx == 0 && raw_line.starts_with("level\t") {
            continue;
        }
        let cols: Vec<&str> = raw_line.split('\t').collect();
        if cols.len() < 12 {
            continue;
        }

        let conf: f32 = match cols[10].trim().parse::<f32>() {
            Ok(v) if v >= 0.0 => v,
            _ => continue,
        };

        let word_raw = cols[11..].join("\t");
        let word: String = word_raw.trim().nfc().collect();
        if word.is_empty() {
            continue;
        }

        let block_num: i32 = cols[2].trim().parse().unwrap_or(0);
        let par_num: i32 = cols[3].trim().parse().unwrap_or(0);
        let line_num: i32 = cols[4].trim().parse().unwrap_or(0);
        let left: i32 = cols[6].trim().parse().unwrap_or(0);
        let top: i32 = cols[7].trim().parse().unwrap_or(0);
        let width: u32 = cols[8].trim().parse().unwrap_or(0);
        let height: u32 = cols[9].trim().parse().unwrap_or(0);

        let (ox, oy, ow, oh) = meta.map_box_to_original(left, top, width, height);
        let norm_conf = (conf / 100.0).clamp(0.0, 1.0);
        conf_sum += norm_conf;

        boxes.push(OcrBox {
            text: word.clone(),
            x: ox,
            y: oy,
            width: ow,
            height: oh,
            confidence: norm_conf,
        });

        let key = (block_num, par_num, line_num);
        if let Some(last) = lines.last_mut() {
            if last.0 == key {
                last.1.push(word);
                continue;
            }
        }
        lines.push((key, vec![word]));
    }

    let mut out = String::new();
    let mut prev_block_par: Option<(i32, i32)> = None;
    for ((block, par, _), words) in lines {
        let line_str = words.join(" ");
        if let Some((pb, pp)) = prev_block_par {
            if pb != block || pp != par {
                out.push_str("\n\n");
            } else {
                out.push('\n');
            }
        }
        out.push_str(&line_str);
        prev_block_par = Some((block, par));
    }

    let avg_conf = if boxes.is_empty() {
        0.0
    } else {
        conf_sum / (boxes.len() as f32)
    };

    (out.trim().nfc().collect(), boxes, avg_conf)
}

fn map_to_tesseract_lang(code: &str) -> String {
    match code.trim().to_ascii_lowercase().as_str() {
        "" => String::new(),
        "en" | "en-us" | "en-gb" => "eng".to_string(),
        "vi" | "vi-vn" => "vie".to_string(),
        "ja" | "jp" => "jpn".to_string(),
        "ko" | "kr" => "kor".to_string(),
        "zh" | "zh-cn" | "zh-hans" => "chi_sim".to_string(),
        "zh-tw" | "zh-hant" => "chi_tra".to_string(),
        "fr" => "fra".to_string(),
        "de" => "deu".to_string(),
        "es" => "spa".to_string(),
        "ru" => "rus".to_string(),
        "th" => "tha".to_string(),
        "pt" => "por".to_string(),
        "it" => "ita".to_string(),
        other => other.to_string(),
    }
}

fn configure_hidden_command(cmd: &mut Command) {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = cmd;
    }
}

fn discover_tesseract_binary() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    let candidates = [
        PathBuf::from("tesseract"),
        PathBuf::from(r"C:\Program Files\Tesseract-OCR\tesseract.exe"),
        PathBuf::from(r"C:\Program Files (x86)\Tesseract-OCR\tesseract.exe"),
    ];
    #[cfg(not(target_os = "windows"))]
    let candidates = [PathBuf::from("tesseract")];

    for candidate in candidates {
        let mut cmd = Command::new(&candidate);
        cmd.arg("--version")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        configure_hidden_command(&mut cmd);
        if let Ok(status) = cmd.status() {
            if status.success() {
                return Some(candidate);
            }
        }
    }
    None
}

fn query_installed_langs(bin: &PathBuf) -> Vec<String> {
    let mut cmd = Command::new(bin);
    cmd.arg("--list-langs")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    configure_hidden_command(&mut cmd);

    let Ok(output) = cmd.output() else {
        return Vec::new();
    };
    let combined = format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let mut langs = Vec::new();
    for line in combined.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty()
            || trimmed.starts_with("List of available languages")
            || trimmed.contains('/')
            || trimmed.contains('\\')
            || trimmed.contains(' ')
        {
            continue;
        }
        if !langs.iter().any(|l| l == trimmed) {
            langs.push(trimmed.to_string());
        }
    }
    langs
}

fn run_tesseract_tsv(
    bin: &PathBuf,
    png_bytes: &[u8],
    lang_arg: &str,
    psm: &str,
) -> Result<String, String> {
    let mut cmd = Command::new(bin);
    cmd.args(["stdin", "stdout", "-l", lang_arg, "--psm", psm, "tsv"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    configure_hidden_command(&mut cmd);

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Failed to spawn tesseract: {e}"))?;

    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(png_bytes)
            .map_err(|e| format!("Failed writing PNG to tesseract stdin: {e}"))?;
    }

    let output = child
        .wait_with_output()
        .map_err(|e| format!("Failed waiting on tesseract process: {e}"))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(format!(
            "tesseract exited with {}: {stderr}",
            output.status
        ));
    }

    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}
