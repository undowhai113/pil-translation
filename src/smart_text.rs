//! Offline smart text utilities: OCR cleanup, language detection, code detection,
//! bidirectional target resolution, and dictionary lookup normalization.

use std::collections::HashSet;
use std::sync::LazyLock;

use regex::Regex;
use unicode_normalization::UnicodeNormalization;

use crate::models::AppConfig;

/// Uniquely Vietnamese precomposed letters (cannot be confused with French/Spanish/German).
const VI_UNIQUE_CHARS: &str = concat!(
    "ăâđêôơưĂÂĐÊÔƠƯ",
    "ắằẳẵặẮẰẲẴẶ",
    "ấầẩẫậẤẦẨẪẬ",
    "ếềểễệẾỀỂỄỆ",
    "ốồổỗộỐỒỔỖỘ",
    "ớờởỡợỚỜỞỠỢ",
    "ứừửữựỨỪỬỮỰ",
    "ảãạẢÃẠ",
    "ẻẽẹẺẼẸ",
    "ỉĩịỈĨỊ",
    "ỏõọỎÕỌ",
    "ủũụỦŨỤ",
    "ýỳỷỹỵÝỲỶỸỴ",
);

const VI_ACCENTED_WORDS: &[&str] = &[
    "chào", "mèo", "tôi", "của", "không", "được", "người", "này", "rất", "làm", "nhà", "ngày",
    "từ", "về", "để", "vào", "nhiều", "cũng", "nhưng", "rồi", "nào", "đó", "với", "trên",
    "dưới", "đang", "đã", "sẽ", "nếu", "thì", "mà", "vì", "bạn", "học", "tiếng", "dịch",
    "trời", "khỏe", "nhé", "ơi", "bài", "đầu", "một", "bốn", "sáu", "bảy", "chín", "mười",
    "giờ", "phút", "tiền", "nước", "ngon", "đẹp", "buồn", "vui",
];

const VI_UNACCENTED_MARKERS: &[&str] = &[
    "khong", "duoc", "nhung", "nguoi", "chao", "viet", "tieng", "dich", "nhieu", "truong",
    "chuong", "chuyen", "nhanh", "chung", "trong", "khac", "thich", "muon", "dang", "biet",
    "ngay", "giup", "tuyet", "xin",
];

const EDGE_PUNCT_CHARS: &[char] = &[
    ' ', '\t', '\r', '\n', '.', ',', '!', '?', ';', ':', '\'', '"', '(', ')', '[', ']', '{', '}',
    '«', '»', '“', '”', '‘', '’', '<', '>', '—', '–', '-', '…', '/', '\\', '|', '@', '#', '$',
    '%', '^', '&', '*', '+', '=', '~', '`',
];

static BULLET_LINE_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^\s*(?:[-*•▪◦‣–—]|\d+[.)]|[a-zA-Z][.)])\s+").expect("valid bullet regex")
});

static HYPHEN_WRAP_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"([A-Za-z\u{00C0}-\u{1EF9}])-\n([a-z\u{00E0}-\u{1EF9}])")
        .expect("valid hyphen-wrap regex")
});

static HORIZONTAL_WS_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[ \t]+").expect("valid horizontal ws regex"));

static ANY_WS_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\s+").expect("valid ws regex"));

static WORD_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[A-Za-z\u{00C0}-\u{1EF9}]+").expect("valid word regex"));

static SINGLE_WORD_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^[\p{L}]+(?:['’-][\p{L}]+)*$").expect("valid single-word regex")
});

static CODE_LINE_PATTERNS: LazyLock<Vec<Regex>> = LazyLock::new(|| {
    [
        r"^\s*(?:def|async\s+def|class)\s+[A-Za-z_]\w*\s*[\(:]",
        r"^\s*(?:from\s+[\w.]+\s+import|import\s+[\w.{*])",
        r"^\s*(?:const|let|var|function|export\s+(?:default\s+)?(?:function|const|class))\s+",
        r"^\s*(?:public|private|protected)\s+(?:static\s+)?(?:void|class|interface|int|String|boolean)\b",
        r#"^\s*#include\s*[<"].+[>"]"#,
        r"^\s*(?:fn|pub\s+fn|struct|impl|enum)\s+[A-Za-z_]\w*",
        r"(?i)^\s*(?:SELECT|INSERT\s+INTO|UPDATE|DELETE\s+FROM|CREATE\s+TABLE)\b",
        r"^\s*Traceback\s*\(most recent call last\):",
        r#"^\s*File\s+"[^"]+",\s+line\s+\d+"#,
        r"^\s*at\s+[\w.<>$]+\s*\([^)]+:\d+(?::\d+)?\)",
        r"^\s*(?:\$|>|#)\s*(?:git|pip|pip3|python|python3|pytest|npm|npx|yarn|pnpm|docker|curl|wget|sudo|cd|ls|cat|grep|rg|uvicorn|make|cmake|cargo|go)\b",
        r"^\s*(?:git|pip|pip3|python|python3|pytest|npm|npx|yarn|pnpm|docker|curl|sudo|cargo)\s+[-\w]",
    ]
    .into_iter()
    .map(|pat| Regex::new(pat).expect("valid code line pattern"))
    .collect()
});

static CODE_INLINE_PATTERNS: LazyLock<Vec<Regex>> = LazyLock::new(|| {
    [
        r"(?:===|!==|=>|->|::|\+=|-=|\*=|&&|\|\|)",
        r"\b[a-zA-Z_]\w*\.[a-zA-Z_]\w*\s*\([^)]*\)",
        r"\b[a-z]+_[a-z0-9_]+\s*\(",
        r#"</?[a-zA-Z][a-zA-Z0-9-]*(?:\s+[a-zA-Z-]+="[^"]*")*\s*/?>"#,
        r"\b(?:TypeError|ValueError|KeyError|AttributeError|RuntimeError|ImportError|NullPointerException|SyntaxError|OSError):",
    ]
    .into_iter()
    .map(|pat| Regex::new(pat).expect("valid code inline pattern"))
    .collect()
});

static CLI_FLAG_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?:^|\s)--[a-zA-Z][a-zA-Z0-9-]{1,}\b").expect("valid cli flag regex"));

static SEMI_LINE_END_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r";\s*(?:$|\n)").expect("valid semicolon regex"));

static C_FOR_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\bfor\s*\([^)]*;[^)]*\)").expect("valid for regex"));

static C_IF_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\bif\s*\([^)]*(?:==|!=|<=|>=|<|>)[^)]*\)").expect("valid if regex")
});

/// Heuristically determines whether `text` looks like source code, JSON, CLI commands,
/// or a stack trace.
pub fn is_code_like(text: &str) -> bool {
    let stripped = text.trim();
    if stripped.is_empty() {
        return false;
    }

    // Valid JSON object or array
    if (stripped.starts_with('{') && stripped.ends_with('}'))
        || (stripped.starts_with('[') && stripped.ends_with(']'))
    {
        if let Ok(val) = serde_json::from_str::<serde_json::Value>(stripped) {
            if val.is_object() || val.is_array() {
                return true;
            }
        }
    }

    let lines: Vec<&str> = stripped.lines().collect();
    for line in &lines {
        if CODE_LINE_PATTERNS.iter().any(|pat| pat.is_match(line)) {
            return true;
        }
    }

    // CLI flags paired with short command-like structure
    if CLI_FLAG_RE.is_match(stripped)
        && lines.len() == 1
        && stripped.split_whitespace().count() <= 16
    {
        return true;
    }

    let mut score = 0usize;
    for pat in CODE_INLINE_PATTERNS.iter() {
        if pat.is_match(stripped) {
            score += 2;
        }
    }

    if SEMI_LINE_END_RE.is_match(stripped)
        && (stripped.contains('=') || stripped.contains('(') || stripped.contains('{'))
    {
        score += 2;
    }
    if stripped.contains('{')
        && stripped.contains('}')
        && (stripped.contains(':') || stripped.contains(';') || stripped.contains('='))
    {
        score += 2;
    }
    if C_FOR_RE.is_match(stripped) || C_IF_RE.is_match(stripped) {
        score += 2;
    }

    let char_count = stripped.chars().count();
    let code_symbols = stripped
        .chars()
        .filter(|ch| matches!(ch, '{' | '}' | '[' | ']' | '(' | ')' | ';' | '=' | '<' | '>' | '_' | '\\' | '|'))
        .count();

    if char_count >= 12 && (code_symbols as f64 / char_count as f64) >= 0.16 {
        score += 2;
    } else if char_count >= 8
        && code_symbols >= 4
        && stripped.contains('(')
        && stripped.contains(')')
    {
        score += 1;
    }

    score >= 2
}

/// Cleans raw OCR output: fixes hyphenated line wraps, merges mid-sentence breaks,
/// preserves paragraph breaks and bullet lists, preserves code formatting, and normalizes quotes/spaces.
pub fn clean_ocr_text(text: &str) -> String {
    if text.is_empty() {
        return String::new();
    }

    let cleaned = text
        .replace("\r\n", "\n")
        .replace('\r', "\n")
        .replace('\u{00A0}', " ")
        .replace(['\u{200B}', '\u{FEFF}'], "")
        .replace(['\u{201C}', '\u{201D}'], "\"")
        .replace(['\u{2018}', '\u{2019}'], "'");

    if is_code_like(&cleaned) {
        let code_lines: Vec<&str> = cleaned.split('\n').map(str::trim_end).collect();
        return code_lines.join("\n").trim().to_string();
    }

    let raw_lines: Vec<String> = cleaned
        .split('\n')
        .map(|line| HORIZONTAL_WS_RE.replace_all(line, " ").trim().to_string())
        .collect();

    let mut paragraphs: Vec<Vec<String>> = Vec::new();
    let mut current: Vec<String> = Vec::new();
    for line in raw_lines {
        if line.is_empty() {
            if !current.is_empty() {
                paragraphs.push(std::mem::take(&mut current));
            }
        } else {
            current.push(line);
        }
    }
    if !current.is_empty() {
        paragraphs.push(current);
    }

    let mut processed_paragraphs: Vec<String> = Vec::with_capacity(paragraphs.len());
    for para_lines in paragraphs {
        let mut merged_segments: Vec<String> = Vec::new();
        for line in para_lines {
            if merged_segments.is_empty() {
                merged_segments.push(line);
                continue;
            }

            if BULLET_LINE_RE.is_match(&line) {
                merged_segments.push(format!("\n{line}"));
                continue;
            }

            let prev = merged_segments.last_mut().expect("non-empty segments");
            if is_hyphen_line_wrap(prev, &line) {
                prev.pop(); // remove trailing '-'
                prev.push_str(&line);
            } else if should_unwrap_prose_line(prev, &line) {
                prev.push(' ');
                prev.push_str(&line);
            } else {
                merged_segments.push(format!("\n{line}"));
            }
        }

        let joined = merged_segments.concat();
        let dehyphenated = HYPHEN_WRAP_RE.replace_all(&joined, "$1$2");
        let normalized = HORIZONTAL_WS_RE
            .replace_all(&dehyphenated, " ")
            .trim()
            .to_string();
        processed_paragraphs.push(normalized);
    }

    processed_paragraphs.join("\n\n").trim().to_string()
}

/// Returns `true` only when `prev` + `next` is clearly a hard mid-sentence prose column wrap
/// (long line >= 52 chars without terminal punctuation followed by a lowercase continuation).
/// Short lines, chat messages, headings, lists, and subtitles preserve their `\n` line breaks.
fn should_unwrap_prose_line(prev: &str, next: &str) -> bool {
    let prev_trimmed = prev.trim_end();
    let next_trimmed = next.trim_start();
    if prev_trimmed.chars().count() < 52 || next_trimmed.is_empty() {
        return false;
    }
    if BULLET_LINE_RE.is_match(next_trimmed) {
        return false;
    }
    let Some(last_ch) = prev_trimmed.chars().last() else {
        return false;
    };
    if matches!(
        last_ch,
        '.' | '!' | '?' | ':' | ';' | '…' | '。' | '！' | '？' | '"' | '\'' | ')' | ']' | '}'
    ) {
        return false;
    }
    next_trimmed
        .chars()
        .next()
        .is_some_and(char::is_lowercase)
}

fn is_hyphen_line_wrap(prev: &str, next: &str) -> bool {
    let mut prev_rev = prev.chars().rev();
    let Some('-') = prev_rev.next() else {
        return false;
    };
    let Some(before_hyphen) = prev_rev.next() else {
        return false;
    };
    let Some(first_next) = next.chars().next() else {
        return false;
    };
    let probe = format!("{before_hyphen}-\n{first_next}");
    HYPHEN_WRAP_RE.is_match(&probe)
}

/// Detects the primary script/language offline.
///
/// Returns one of: `"vi"`, `"ja"`, `"ko"`, `"zh"`, `"ru"`, `"en"`, or `"auto"`.
pub fn detect_language(text: &str) -> &'static str {
    if text.trim().is_empty() {
        return "auto";
    }

    let normalized: String = text.nfc().collect();

    let mut hiragana_katakana = 0usize;
    let mut hangul = 0usize;
    let mut cjk = 0usize;
    let mut cyrillic = 0usize;
    let mut latin = 0usize;
    let mut vi_unique = 0usize;

    for ch in normalized.chars() {
        let code = ch as u32;
        if (0x3040..=0x30FF).contains(&code) || (0x31F0..=0x31FF).contains(&code) {
            hiragana_katakana += 1;
        } else if (0xAC00..=0xD7AF).contains(&code)
            || (0x1100..=0x11FF).contains(&code)
            || (0x3130..=0x318F).contains(&code)
        {
            hangul += 1;
        } else if (0x4E00..=0x9FFF).contains(&code) || (0x3400..=0x4DBF).contains(&code) {
            cjk += 1;
        } else if (0x0400..=0x04FF).contains(&code) {
            cyrillic += 1;
        } else if ch.is_alphabetic() {
            latin += 1;
            if VI_UNIQUE_CHARS.contains(ch) {
                vi_unique += 1;
            }
        }
    }

    // Script-specific detections (Japanese before Chinese because Japanese mixes Kanji)
    if hiragana_katakana > 0 {
        return "ja";
    }
    if hangul > 0 && hangul >= cjk {
        return "ko";
    }
    if cjk > 0 && cjk >= latin {
        return "zh";
    }
    if cyrillic > 0 && cyrillic >= latin {
        return "ru";
    }

    if latin == 0 {
        if cjk > 0 {
            return "zh";
        }
        if hangul > 0 {
            return "ko";
        }
        if cyrillic > 0 {
            return "ru";
        }
        return "auto";
    }

    if vi_unique > 0 {
        return "vi";
    }

    let lowered = normalized.to_lowercase();
    let words: Vec<&str> = WORD_RE.find_iter(&lowered).map(|m| m.as_str()).collect();
    if !words.is_empty() {
        if words.iter().any(|w| VI_ACCENTED_WORDS.contains(w)) {
            return "vi";
        }

        let unaccented_hits: HashSet<&str> = words
            .iter()
            .copied()
            .filter(|w| VI_UNACCENTED_MARKERS.contains(w))
            .collect();
        if unaccented_hits.len() >= 2 {
            return "vi";
        }
    }

    "en"
}

/// Resolves `(source_lang, target_lang)` using offline language detection and
/// `AppConfig::auto_bidirectional`.
pub fn resolve_target_lang(
    text: &str,
    config: &AppConfig,
    explicit_target: Option<&str>,
) -> (String, String) {
    let detected = detect_language(text);
    let primary = {
        let p = config.primary_lang.trim().to_ascii_lowercase();
        if p.is_empty() {
            "vi".to_string()
        } else {
            p
        }
    };
    let secondary = {
        let s = config.secondary_lang.trim().to_ascii_lowercase();
        if s.is_empty() {
            "en".to_string()
        } else {
            s
        }
    };

    if let Some(target) = explicit_target {
        let cleaned = target.trim().to_ascii_lowercase();
        if !cleaned.is_empty() && cleaned != "auto" {
            return (detected.to_string(), cleaned);
        }
    }

    if config.auto_bidirectional && detected == primary {
        return (detected.to_string(), secondary);
    }

    (detected.to_string(), primary)
}

/// Normalizes a word or short phrase for dictionary lookup and cache keys.
pub fn normalize_for_lookup(text: &str) -> String {
    if text.is_empty() {
        return String::new();
    }
    let normalized: String = text.nfc().collect();
    let trimmed = normalized.trim_matches(EDGE_PUNCT_CHARS);
    let collapsed = ANY_WS_RE.replace_all(trimmed, " ");
    collapsed.to_lowercase()
}

/// Returns `true` if `text` represents a single natural-language word suitable
/// for dictionary lookup (e.g., `"serendipity"`, `"don't"`, `"well-known"`, `"chào"`).
pub fn is_single_word(text: &str) -> bool {
    let stripped = text.trim();
    if stripped.is_empty() || stripped.chars().any(char::is_whitespace) {
        return false;
    }

    const DISALLOWED_TOKENS: &[&str] = &[
        "://", "/", "\\", "=", "(", ")", "{", "}", "[", "]", "<", ">", "@", ";", "_",
    ];
    if DISALLOWED_TOKENS.iter().any(|tok| stripped.contains(tok)) {
        return false;
    }

    let cleaned = normalize_for_lookup(stripped);
    if cleaned.is_empty() || cleaned.chars().count() > 45 {
        return false;
    }
    if cleaned.chars().any(char::is_whitespace) {
        return false;
    }
    if !cleaned.chars().any(char::is_alphabetic) {
        return false;
    }

    SINGLE_WORD_RE.is_match(&cleaned)
}
