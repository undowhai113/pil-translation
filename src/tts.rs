//! Non-blocking cross-platform Text-to-Speech (`TtsEngine`).
//!
//! - **Windows**: Plays `audio_url` / free Google TTS MP3 via hidden PowerShell
//!   WPF `MediaPlayer` (strictly waiting for `NaturalDuration.HasTimeSpan` before
//!   reading `.TimeSpan`), falling back cleanly to native Windows SAPI
//!   `System.Speech.Synthesis.SpeechSynthesizer`.
//! - **Linux / macOS**: Plays `audio_url` via `mpv`/`ffplay` (or `afplay` on macOS)
//!   and speaks text via `say` (macOS) or `espeak-ng`/`espeak`/`spd-say` (Linux),
//!   safely degrading with zero panics in headless environments.

use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::thread;

use tracing::debug;

use crate::models::AppConfig;

/// Hidden PowerShell WPF `MediaPlayer` script for Windows MP3 playback.
///
/// Always checks `$player.NaturalDuration.HasTimeSpan` in a bounded wait loop
/// BEFORE accessing `$player.NaturalDuration.TimeSpan` to avoid WPF exceptions.
pub const WINDOWS_WPF_MEDIA_PLAYER_SCRIPT: &str = r#"
Add-Type -AssemblyName presentationCore
$path = $env:PILI_TTS_PATH
if (-not $path) { exit 1 }
$player = New-Object System.Windows.Media.MediaPlayer
$player.Open([Uri]$path)
$waited = 0
while (-not $player.NaturalDuration.HasTimeSpan -and $waited -lt 60) {
    Start-Sleep -Milliseconds 100
    $waited++
}
$player.Play()
if ($player.NaturalDuration.HasTimeSpan) {
    $ms = [int][Math]::Ceiling($player.NaturalDuration.TimeSpan.TotalMilliseconds) + 250
    Start-Sleep -Milliseconds ([Math]::Min([Math]::Max($ms, 400), 30000))
} else {
    Start-Sleep -Milliseconds 4000
}
$player.Stop()
$player.Close()
"#;

/// Hidden PowerShell Windows SAPI `SpeechSynthesizer` fallback script.
pub const WINDOWS_SAPI_TTS_SCRIPT: &str = r#"
Add-Type -AssemblyName System.Speech
$text = $env:PILI_TTS_TEXT
if (-not $text) { exit 0 }
$synth = New-Object System.Speech.Synthesis.SpeechSynthesizer
$lang = $env:PILI_TTS_LANG
if ($lang) {
    $match = $synth.GetInstalledVoices() | Where-Object {
        $_.Enabled -and $_.VoiceInfo.Culture.Name.StartsWith($lang, [StringComparison]::OrdinalIgnoreCase)
    } | Select-Object -First 1
    if ($match) { $synth.SelectVoice($match.VoiceInfo.Name) }
}
$synth.Speak($text)
"#;

/// Non-blocking TTS engine safe to share as `Arc<TtsEngine>` across UI and async tasks.
pub struct TtsEngine {
    config: RwLock<AppConfig>,
    generation: Arc<AtomicU64>,
    active_child: Arc<Mutex<Option<Child>>>,
}

impl TtsEngine {
    /// Creates a new `TtsEngine` using `config`.
    pub fn new(config: AppConfig) -> Self {
        Self {
            config: RwLock::new(config),
            generation: Arc::new(AtomicU64::new(0)),
            active_child: Arc::new(Mutex::new(None)),
        }
    }

    /// Updates TTS settings atomically.
    pub fn update_config(&self, config: AppConfig) {
        if let Ok(mut guard) = self.config.write() {
            *guard = config;
        }
    }

    /// Returns `true` if a supported TTS / audio playback mechanism is available on this host.
    pub fn is_available(&self) -> bool {
        #[cfg(target_os = "windows")]
        {
            true
        }
        #[cfg(target_os = "macos")]
        {
            command_exists("say") || command_exists("afplay") || command_exists("mpv") || command_exists("ffplay")
        }
        #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
        {
            command_exists("espeak-ng")
                || command_exists("espeak")
                || command_exists("spd-say")
                || command_exists("mpv")
                || command_exists("ffplay")
        }
    }

    /// Speaks `text` (or plays `audio_url` if provided) asynchronously on a background thread.
    ///
    /// Cancels any currently active playback first and returns immediately without blocking the UI.
    pub fn speak(&self, text: &str, lang: &str, audio_url: &str) {
        let enabled = self
            .config
            .read()
            .map(|c| c.tts_enabled)
            .unwrap_or(true);
        if !enabled {
            return;
        }

        let clean_text = text.trim().to_string();
        let clean_url = audio_url.trim().to_string();
        if clean_text.is_empty() && clean_url.is_empty() {
            return;
        }

        let clean_lang = normalize_tts_lang(lang);
        self.stop();

        let my_gen = self.generation.fetch_add(1, Ordering::SeqCst) + 1;
        let gen_ref = Arc::clone(&self.generation);
        let child_ref = Arc::clone(&self.active_child);

        thread::Builder::new()
            .name("pili-tts".to_string())
            .spawn(move || {
                run_tts_worker(clean_text, clean_lang, clean_url, my_gen, gen_ref, child_ref);
            })
            .ok();
    }

    /// Immediately stops any in-progress TTS playback.
    pub fn stop(&self) {
        self.generation.fetch_add(1, Ordering::SeqCst);
        kill_active_child(&self.active_child);
    }

    /// Returns the Windows WPF PowerShell playback script (exposed for testing/audit).
    pub fn windows_wpf_script() -> &'static str {
        WINDOWS_WPF_MEDIA_PLAYER_SCRIPT
    }

    /// Returns the Windows SAPI PowerShell fallback script (exposed for testing/audit).
    pub fn windows_sapi_script() -> &'static str {
        WINDOWS_SAPI_TTS_SCRIPT
    }
}

impl Drop for TtsEngine {
    fn drop(&mut self) {
        self.stop();
    }
}

fn kill_active_child(slot: &Arc<Mutex<Option<Child>>>) {
    if let Ok(mut guard) = slot.lock() {
        if let Some(mut child) = guard.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

fn is_still_current(my_gen: u64, gen_ref: &Arc<AtomicU64>) -> bool {
    gen_ref.load(Ordering::SeqCst) == my_gen
}

fn spawn_and_wait_cancellable(
    mut cmd: Command,
    my_gen: u64,
    gen_ref: &Arc<AtomicU64>,
    child_ref: &Arc<Mutex<Option<Child>>>,
) -> bool {
    if !is_still_current(my_gen, gen_ref) {
        return false;
    }

    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());

    let Ok(child) = cmd.spawn() else {
        return false;
    };

    {
        let Ok(mut guard) = child_ref.lock() else {
            return false;
        };
        if !is_still_current(my_gen, gen_ref) {
            let mut c = child;
            let _ = c.kill();
            let _ = c.wait();
            return false;
        }
        *guard = Some(child);
    }

    // Poll cleanly so `stop()` can interrupt and kill the child promptly without holding the mutex.
    loop {
        if !is_still_current(my_gen, gen_ref) {
            kill_active_child(child_ref);
            return false;
        }
        let status_opt = {
            let Ok(mut guard) = child_ref.lock() else {
                return false;
            };
            match guard.as_mut() {
                Some(child) => match child.try_wait() {
                    Ok(Some(status)) => {
                        *guard = None;
                        Some(status.success())
                    }
                    Ok(None) => None,
                    Err(_) => {
                        *guard = None;
                        Some(false)
                    }
                },
                None => Some(false),
            }
        };

        if let Some(success) = status_opt {
            return success;
        }
        thread::sleep(std::time::Duration::from_millis(40));
    }
}

fn run_tts_worker(
    text: String,
    lang: String,
    audio_url: String,
    my_gen: u64,
    gen_ref: Arc<AtomicU64>,
    child_ref: Arc<Mutex<Option<Child>>>,
) {
    #[cfg(target_os = "windows")]
    {
        run_windows_tts(text, lang, audio_url, my_gen, &gen_ref, &child_ref);
    }

    #[cfg(not(target_os = "windows"))]
    {
        run_unix_tts(text, lang, audio_url, my_gen, &gen_ref, &child_ref);
    }
}

#[cfg(target_os = "windows")]
fn run_windows_tts(
    text: String,
    lang: String,
    audio_url: String,
    my_gen: u64,
    gen_ref: &Arc<AtomicU64>,
    child_ref: &Arc<Mutex<Option<Child>>>,
) {
    // 1. Prefer direct dictionary audio_url if available, otherwise try free Google TTS MP3 for short text.
    let candidate_url = if is_http_url(&audio_url) {
        Some(audio_url)
    } else if !text.is_empty() && text.chars().count() <= 200 {
        Some(build_free_tts_mp3_url(&text, &lang))
    } else {
        None
    };

    if let Some(url) = candidate_url {
        if let Some(tmp_mp3) = download_audio_to_temp(&url) {
            let mut cmd = Command::new("powershell");
            cmd.args([
                "-NoProfile",
                "-NonInteractive",
                "-WindowStyle",
                "Hidden",
                "-Command",
                WINDOWS_WPF_MEDIA_PLAYER_SCRIPT,
            ])
            .env("PILI_TTS_PATH", &tmp_mp3);

            let ok = spawn_and_wait_cancellable(cmd, my_gen, gen_ref, child_ref);
            let _ = std::fs::remove_file(&tmp_mp3);
            if ok || !is_still_current(my_gen, gen_ref) {
                return;
            }
        }
    }

    // 2. Fallback to native Windows SAPI SpeechSynthesizer.
    if !text.is_empty() && is_still_current(my_gen, gen_ref) {
        debug!("Speaking via Windows SAPI SpeechSynthesizer fallback");
        let mut cmd = Command::new("powershell");
        cmd.args([
            "-NoProfile",
            "-NonInteractive",
            "-WindowStyle",
            "Hidden",
            "-Command",
            WINDOWS_SAPI_TTS_SCRIPT,
        ])
        .env("PILI_TTS_TEXT", &text)
        .env("PILI_TTS_LANG", &lang);
        let _ = spawn_and_wait_cancellable(cmd, my_gen, gen_ref, child_ref);
    }
}

#[cfg(not(target_os = "windows"))]
fn run_unix_tts(
    text: String,
    lang: String,
    audio_url: String,
    my_gen: u64,
    gen_ref: &Arc<AtomicU64>,
    child_ref: &Arc<Mutex<Option<Child>>>,
) {
    // 1. If a direct audio_url was provided, try mpv / ffplay / afplay.
    if is_http_url(&audio_url) {
        if command_exists("mpv") {
            let mut cmd = Command::new("mpv");
            cmd.args(["--no-video", "--really-quiet", &audio_url]);
            if spawn_and_wait_cancellable(cmd, my_gen, gen_ref, child_ref)
                || !is_still_current(my_gen, gen_ref)
            {
                return;
            }
        }
        if command_exists("ffplay") {
            let mut cmd = Command::new("ffplay");
            cmd.args(["-nodisp", "-autoexit", "-loglevel", "quiet", &audio_url]);
            if spawn_and_wait_cancellable(cmd, my_gen, gen_ref, child_ref)
                || !is_still_current(my_gen, gen_ref)
            {
                return;
            }
        }
        #[cfg(target_os = "macos")]
        if command_exists("afplay") {
            if let Some(tmp_mp3) = download_audio_to_temp(&audio_url) {
                let mut cmd = Command::new("afplay");
                cmd.arg(&tmp_mp3);
                let ok = spawn_and_wait_cancellable(cmd, my_gen, gen_ref, child_ref);
                let _ = std::fs::remove_file(&tmp_mp3);
                if ok || !is_still_current(my_gen, gen_ref) {
                    return;
                }
            }
        }
    }

    if text.is_empty() || !is_still_current(my_gen, gen_ref) {
        return;
    }

    // 2. Native speech synthesizers on macOS / Linux.
    #[cfg(target_os = "macos")]
    if command_exists("say") {
        let mut cmd = Command::new("say");
        cmd.arg(&text);
        let _ = spawn_and_wait_cancellable(cmd, my_gen, gen_ref, child_ref);
        return;
    }

    for bin in ["espeak-ng", "espeak"] {
        if command_exists(bin) {
            let mut cmd = Command::new(bin);
            cmd.args(["-v", map_espeak_voice(&lang), &text]);
            if spawn_and_wait_cancellable(cmd, my_gen, gen_ref, child_ref)
                || !is_still_current(my_gen, gen_ref)
            {
                return;
            }
        }
    }

    if command_exists("spd-say") {
        let mut cmd = Command::new("spd-say");
        cmd.args(["-w", "-l", &lang, &text]);
        let _ = spawn_and_wait_cancellable(cmd, my_gen, gen_ref, child_ref);
        return;
    }

    debug!("No TTS backend available on this host; skipping playback safely.");
}

fn is_http_url(url: &str) -> bool {
    url.starts_with("https://") || url.starts_with("http://")
}

#[cfg(any(target_os = "windows", target_os = "macos"))]
fn download_audio_to_temp(url: &str) -> Option<std::path::PathBuf> {
    use std::io::Write;
    use std::time::Duration;

    // Lightweight synchronous download inside the background TTS thread using a single-thread tokio runtime.
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .ok()?;

    let bytes = rt.block_on(async {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(6))
            .connect_timeout(Duration::from_secs(3))
            .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64)")
            .build()
            .ok()?;
        let resp = client.get(url).send().await.ok()?;
        if !resp.status().is_success() {
            return None;
        }
        let data = resp.bytes().await.ok()?;
        if data.len() < 128 {
            return None;
        }
        Some(data)
    })?;

    let tmp_path = std::env::temp_dir().join(format!("pili_tts_{}.mp3", uuid::Uuid::new_v4()));
    let mut file = std::fs::File::create(&tmp_path).ok()?;
    file.write_all(&bytes).ok()?;
    Some(tmp_path)
}

#[cfg(target_os = "windows")]
fn build_free_tts_mp3_url(text: &str, lang: &str) -> String {
    format!(
        "https://translate.google.com/translate_tts?ie=UTF-8&client=tw-ob&tl={}&q={}",
        urlencoding::encode(lang),
        urlencoding::encode(text)
    )
}

#[cfg(not(target_os = "windows"))]
fn command_exists(bin: &str) -> bool {
    if let Ok(path_var) = std::env::var("PATH") {
        for dir in std::env::split_paths(&path_var) {
            let candidate = dir.join(bin);
            if candidate.is_file() {
                return true;
            }
        }
    }
    false
}

#[cfg(not(target_os = "windows"))]
fn map_espeak_voice(lang: &str) -> &str {
    match lang {
        "vi" => "vi",
        "en" => "en",
        "ja" => "ja",
        "ko" => "ko",
        "zh" => "zh",
        "fr" => "fr",
        "de" => "de",
        "es" => "es",
        "ru" => "ru",
        _ => "en",
    }
}

fn normalize_tts_lang(lang: &str) -> String {
    let clean = lang.trim().to_ascii_lowercase();
    if clean.is_empty() || clean == "auto" {
        "en".to_string()
    } else if let Some((prefix, _)) = clean.split_once('-') {
        prefix.to_string()
    } else {
        clean
    }
}
