//! High-DPI procedural chibi pet sprites and custom Shimeji PNG/GIF loader.
//!
//! Built-in skins (`mochi_cat`, `shiba_pup`, `pixel_slime`) are rendered at 2x
//! supersampling using smooth SDF anti-aliased primitives and downsampled with
//! premultiplied-alpha Lanczos3 filtering for crisp, halo-free edges.

use std::collections::HashMap;
use std::f32::consts::PI;
use std::fs::File;
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use egui::ColorImage;
use image::codecs::gif::GifDecoder;
use image::imageops::{flip_horizontal, overlay, resize, FilterType};
use image::{AnimationDecoder, DynamicImage, Rgba, RgbaImage};
use thiserror::Error;

use crate::models::PetState;

/// Built-in procedural chibi skin names in display order.
pub const BUILTIN_SKINS: &[&str] = &["mochi_cat", "shiba_pup", "pixel_slime"];

/// Embedded WLOP starry-sky portrait avatars: `(skin_id, display_name, jpeg_bytes)`.
pub const WLOP_AVATARS: &[(&str, &str, &[u8])] = &[
    (
        "wlop_1",
        "Starlight Violin",
        include_bytes!("../../assets/avatars/wlop_1.jpg"),
    ),
    (
        "wlop_2",
        "Cyber Glance",
        include_bytes!("../../assets/avatars/wlop_2.jpg"),
    ),
    (
        "wlop_3",
        "Neon Rider",
        include_bytes!("../../assets/avatars/wlop_3.jpg"),
    ),
    (
        "wlop_4",
        "Skyline Solo",
        include_bytes!("../../assets/avatars/wlop_4.jpg"),
    ),
    (
        "wlop_5",
        "Orbital Aria",
        include_bytes!("../../assets/avatars/wlop_5.jpg"),
    ),
    (
        "wlop_6",
        "Starry Stage",
        include_bytes!("../../assets/avatars/wlop_6.jpg"),
    ),
    (
        "wlop_7",
        "Midnight Bike",
        include_bytes!("../../assets/avatars/wlop_7.jpg"),
    ),
    (
        "wlop_8",
        "Celestial Horizon",
        include_bytes!("../../assets/avatars/wlop_8.jpg"),
    ),
];

/// Errors returned by [`SpriteManager`] I/O helpers.
#[derive(Debug, Error)]
pub enum SpriteError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("Image encoding/decoding error: {0}")]
    Image(#[from] image::ImageError),
}

/// Manages animated pet sprites (embedded WLOP portrait avatars, procedural chibi skins,
/// and custom PNG/GIF folders).
#[derive(Clone)]
pub struct SpriteManager {
    skin_name: String,
    custom_dir: String,
    size: u32,
    /// Precomputed `egui::ColorImage` frames facing right per [`PetState`].
    frames_right: HashMap<PetState, Vec<Arc<ColorImage>>>,
    /// Precomputed horizontally flipped `egui::ColorImage` frames facing left per [`PetState`].
    frames_left: HashMap<PetState, Vec<Arc<ColorImage>>>,
    /// Raw RGBA images (facing right) kept for sprite sheet export & inspection.
    raw_frames: HashMap<PetState, Vec<RgbaImage>>,
}

impl std::fmt::Debug for SpriteManager {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SpriteManager")
            .field("skin_name", &self.skin_name)
            .field("custom_dir", &self.custom_dir)
            .field("size", &self.size)
            .field("states", &self.raw_frames.len())
            .finish()
    }
}

impl SpriteManager {
    /// Lists the 3 built-in high-DPI procedural chibi skins.
    pub fn list_builtin_skins() -> Vec<String> {
        BUILTIN_SKINS.iter().map(|s| (*s).to_string()).collect()
    }

    /// Lists all 8 embedded WLOP starry portrait avatar skin IDs (`wlop_1`..`wlop_8`).
    pub fn list_wlop_skins() -> Vec<String> {
        WLOP_AVATARS.iter().map(|(id, _, _)| (*id).to_string()).collect()
    }

    /// Returns `true` if `skin_name` refers to one of the embedded WLOP portrait avatars.
    pub fn is_wlop_skin(skin_name: &str) -> bool {
        let trimmed = skin_name.trim();
        WLOP_AVATARS.iter().any(|(id, _, _)| *id == trimmed)
    }

    /// Returns the human-readable title for a WLOP avatar skin ID, if matched.
    pub fn wlop_skin_label(skin_name: &str) -> Option<&'static str> {
        let trimmed = skin_name.trim();
        WLOP_AVATARS
            .iter()
            .find(|(id, _, _)| *id == trimmed)
            .map(|(_, label, _)| *label)
    }

    /// Cycles cleanly to the next WLOP avatar skin (`wlop_1` -> `wlop_2` -> ... -> `wlop_8` -> `wlop_1`).
    pub fn next_wlop_skin(current: &str) -> (&'static str, &'static str, usize) {
        let trimmed = current.trim();
        let next_idx = WLOP_AVATARS
            .iter()
            .position(|(id, _, _)| *id == trimmed)
            .map(|idx| (idx + 1) % WLOP_AVATARS.len())
            .unwrap_or(0);
        let (id, label, _) = WLOP_AVATARS[next_idx];
        (id, label, next_idx + 1)
    }

    /// Renders a crisp anti-aliased circular thumbnail `ColorImage` for a WLOP avatar ID.
    pub fn render_wlop_thumbnail(skin_id: &str, size: u32) -> Option<ColorImage> {
        let (_, _, bytes) = WLOP_AVATARS.iter().find(|(id, _, _)| *id == skin_id.trim())?;
        let img = render_circular_wlop_avatar(bytes, size.clamp(20, 256), 0.48, PetState::Idle);
        Some(rgba_to_color_image(&img))
    }

    /// Creates a new [`SpriteManager`] for the requested skin, optional custom skin directory,
    /// and target display size in pixels (clamped safely to `32..=256`).
    pub fn new(skin_name: &str, custom_dir: &str, size: u32) -> Self {
        let clamped_size = size.clamp(32, 256);
        let normalized_skin = skin_name.trim().to_string();
        let normalized_dir = custom_dir.trim().to_string();

        let is_wlop = Self::is_wlop_skin(&normalized_skin);
        let raw_frames = if is_wlop {
            generate_wlop_skin(&normalized_skin, clamped_size)
        } else if !BUILTIN_SKINS.contains(&normalized_skin.as_str()) && !normalized_dir.is_empty() {
            load_custom_skin_frames(&normalized_skin, &normalized_dir, clamped_size)
                .unwrap_or_else(|| generate_wlop_skin("wlop_1", clamped_size))
        } else if normalized_skin == "custom" && !normalized_dir.is_empty() {
            load_custom_skin_frames(&normalized_skin, &normalized_dir, clamped_size)
                .unwrap_or_else(|| generate_wlop_skin("wlop_1", clamped_size))
        } else if BUILTIN_SKINS.contains(&normalized_skin.as_str()) {
            generate_builtin_skin(&normalized_skin, clamped_size)
        } else {
            generate_wlop_skin("wlop_1", clamped_size)
        };

        let effective_skin = if normalized_skin.is_empty() {
            "wlop_1".to_string()
        } else {
            normalized_skin
        };
        let keep_unmirrored = Self::is_wlop_skin(&effective_skin);

        let mut frames_right = HashMap::with_capacity(PetState::all().len());
        let mut frames_left = HashMap::with_capacity(PetState::all().len());

        for &state in PetState::all() {
            let state_raw = raw_frames
                .get(&state)
                .filter(|v| !v.is_empty())
                .or_else(|| raw_frames.get(&PetState::Idle))
                .expect("every skin must provide at least one Idle frame");

            let right_vec: Vec<Arc<ColorImage>> = state_raw
                .iter()
                .map(|img| Arc::new(rgba_to_color_image(img)))
                .collect();
            let left_vec: Vec<Arc<ColorImage>> = if keep_unmirrored {
                right_vec.clone()
            } else {
                state_raw
                    .iter()
                    .map(|img| Arc::new(rgba_to_color_image(&flip_horizontal(img))))
                    .collect()
            };

            frames_right.insert(state, right_vec);
            frames_left.insert(state, left_vec);
        }

        Self {
            skin_name: effective_skin,
            custom_dir: normalized_dir,
            size: clamped_size,
            frames_right,
            frames_left,
            raw_frames,
        }
    }

    /// Returns the active skin identifier.
    pub fn skin_name(&self) -> &str {
        &self.skin_name
    }

    /// Returns `true` when the active skin is a circular WLOP portrait avatar.
    pub fn is_avatar_medallion(&self) -> bool {
        Self::is_wlop_skin(&self.skin_name)
    }

    /// Returns the custom skin directory path (may be empty).
    pub fn custom_dir(&self) -> &str {
        &self.custom_dir
    }

    /// Returns the rendered sprite square dimension in pixels.
    pub fn size(&self) -> u32 {
        self.size
    }

    /// Returns the number of animation frames for `state`.
    pub fn frame_count(&self, state: PetState) -> usize {
        self.frames_right
            .get(&state)
            .map(Vec::len)
            .unwrap_or(1)
            .max(1)
    }

    /// Returns the `egui::ColorImage` for `(state, frame_idx, facing_left)`.
    ///
    /// Out-of-bounds `frame_idx` wraps around cleanly via modulo.
    pub fn get_frame_rgba(
        &self,
        state: PetState,
        frame_idx: usize,
        facing_left: bool,
    ) -> Arc<ColorImage> {
        let map = if facing_left {
            &self.frames_left
        } else {
            &self.frames_right
        };
        let frames = map
            .get(&state)
            .filter(|v| !v.is_empty())
            .or_else(|| map.get(&PetState::Idle))
            .expect("Idle frames always exist");
        Arc::clone(&frames[frame_idx % frames.len()])
    }

    /// Generates a crisp 32x32 RGBA icon suitable for system tray & taskbar icon.
    /// Uses the active circular WLOP portrait when a WLOP skin is active, otherwise the cat badge.
    pub fn get_tray_icon_rgba(&self) -> (Vec<u8>, u32, u32) {
        let tray_size = 32u32;
        if let Some((_, _, bytes)) = WLOP_AVATARS
            .iter()
            .find(|(id, _, _)| *id == self.skin_name.as_str())
        {
            let img = render_circular_wlop_avatar(bytes, tray_size, 0.48, PetState::Idle);
            return (img.into_raw(), tray_size, tray_size);
        }
        let hi_res = render_tray_cat_icon(tray_size * 2);
        let down = downsample_rgba_clean(&hi_res, tray_size, tray_size);
        (down.into_raw(), tray_size, tray_size)
    }

    /// Returns a crisp compact circular/square mini avatar `ColorImage` (e.g. for ResultBubble header).
    pub fn get_mini_avatar_image(&self, size: u32) -> ColorImage {
        let target = size.clamp(16, 128);
        if let Some(img) = Self::render_wlop_thumbnail(&self.skin_name, target) {
            return img;
        }
        if let Some(frames) = self.raw_frames.get(&PetState::Idle) {
            if let Some(first) = frames.first() {
                let down = downsample_rgba_clean(first, target, target);
                return rgba_to_color_image(&down);
            }
        }
        let hi = render_tray_cat_icon(target * 2);
        rgba_to_color_image(&downsample_rgba_clean(&hi, target, target))
    }

    /// Saves a high-DPI transparent sprite sheet PNG covering all 8 states across rows
    /// and all animation frames across columns — useful for visual inspection.
    pub fn save_sprite_sheet_png(&self, path: &Path) -> Result<(), SpriteError> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)?;
            }
        }

        let states = PetState::all();
        let max_cols = states
            .iter()
            .map(|s| self.raw_frames.get(s).map(Vec::len).unwrap_or(1))
            .max()
            .unwrap_or(1) as u32;
        let pad = (self.size / 8).max(8);
        let cell = self.size + pad;
        let sheet_w = max_cols * cell + pad;
        let sheet_h = (states.len() as u32) * cell + pad;

        let mut sheet = RgbaImage::from_pixel(sheet_w, sheet_h, Rgba([0, 0, 0, 0]));

        for (row, state) in states.iter().enumerate() {
            if let Some(frames) = self.raw_frames.get(state) {
                for (col, frame) in frames.iter().enumerate() {
                    let x = (pad + col as u32 * cell) as i64;
                    let y = (pad + row as u32 * cell) as i64;
                    overlay(&mut sheet, frame, x, y);
                }
            }
        }

        sheet.save(path)?;
        Ok(())
    }

    /// Saves a single state frame as a transparent PNG for targeted inspection.
    pub fn save_state_png(
        &self,
        state: PetState,
        frame_idx: usize,
        path: &Path,
    ) -> Result<(), SpriteError> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)?;
            }
        }
        let frames = self
            .raw_frames
            .get(&state)
            .filter(|v| !v.is_empty())
            .or_else(|| self.raw_frames.get(&PetState::Idle))
            .expect("Idle frames always exist");
        let img = &frames[frame_idx % frames.len()];
        img.save(path)?;
        Ok(())
    }
}

fn rgba_to_color_image(img: &RgbaImage) -> ColorImage {
    ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img.as_raw())
}

// ============================================================================
// Custom Shimeji PNG / GIF Folder Loader
// ============================================================================

fn load_custom_skin_frames(
    skin_name: &str,
    custom_dir: &str,
    size: u32,
) -> Option<HashMap<PetState, Vec<RgbaImage>>> {
    let base_dir = resolve_custom_skin_dir(skin_name, custom_dir)?;

    let state_aliases: &[(PetState, &[&str])] = &[
        (PetState::Idle, &["idle", "stand", "shime1"]),
        (PetState::Walking, &["walk", "walking", "run"]),
        (PetState::Sleeping, &["sleep", "sleeping", "sit"]),
        (PetState::Thinking, &["think", "thinking", "search"]),
        (PetState::Dragged, &["drag", "dragged", "pinch"]),
        (PetState::Falling, &["fall", "falling", "drag", "dragged"]),
        (PetState::Speaking, &["speak", "speaking", "happy"]),
        (PetState::Ghost, &["ghost"]),
    ];

    let mut loaded: HashMap<PetState, Vec<RgbaImage>> = HashMap::new();
    for &(state, stems) in state_aliases {
        if let Some(frames) = load_first_matching_asset(&base_dir, stems, size) {
            if !frames.is_empty() {
                loaded.insert(state, frames);
            }
        }
    }

    // Must have at least Idle (or any state we can promote to Idle)
    if !loaded.contains_key(&PetState::Idle) {
        let fallback = loaded.values().next().cloned()?;
        loaded.insert(PetState::Idle, fallback);
    }

    let idle_frames = loaded.get(&PetState::Idle).cloned()?;

    // Fill missing states cleanly from Idle (or translucent Idle for Ghost)
    for &state in PetState::all() {
        loaded.entry(state).or_insert_with(|| {
            if state == PetState::Ghost {
                idle_frames
                    .iter()
                    .map(|img| apply_alpha_scale(img, 0.55))
                    .collect()
            } else {
                idle_frames.clone()
            }
        });
    }

    Some(loaded)
}

fn resolve_custom_skin_dir(skin_name: &str, custom_dir: &str) -> Option<PathBuf> {
    let root = Path::new(custom_dir);
    if !root.is_dir() {
        return None;
    }
    if !skin_name.is_empty() && skin_name != "custom" {
        let sub = root.join(skin_name);
        if sub.is_dir() {
            return Some(sub);
        }
    }
    Some(root.to_path_buf())
}

fn load_first_matching_asset(dir: &Path, stems: &[&str], size: u32) -> Option<Vec<RgbaImage>> {
    const EXTS: &[&str] = &["gif", "png", "webp", "jpg", "jpeg", "bmp"];
    for stem in stems {
        for ext in EXTS {
            let candidate = dir.join(format!("{stem}.{ext}"));
            if candidate.is_file() {
                if *ext == "gif" {
                    if let Some(frames) = load_gif_frames(&candidate, size) {
                        return Some(frames);
                    }
                } else if let Ok(img) = image::open(&candidate) {
                    return Some(vec![fit_image_to_square(&img, size)]);
                }
            }
        }
    }
    None
}

fn load_gif_frames(path: &Path, size: u32) -> Option<Vec<RgbaImage>> {
    let file = File::open(path).ok()?;
    let reader = BufReader::new(file);
    let decoder = GifDecoder::new(reader).ok()?;
    let frames = decoder.into_frames().collect_frames().ok()?;
    if frames.is_empty() {
        return None;
    }
    let out: Vec<RgbaImage> = frames
        .into_iter()
        .map(|frame| {
            let dyn_img = DynamicImage::ImageRgba8(frame.into_buffer());
            fit_image_to_square(&dyn_img, size)
        })
        .collect();
    Some(out)
}

fn fit_image_to_square(img: &DynamicImage, size: u32) -> RgbaImage {
    let rgba = img.to_rgba8();
    let (w, h) = rgba.dimensions();
    if w == 0 || h == 0 {
        return RgbaImage::from_pixel(size, size, Rgba([0, 0, 0, 0]));
    }
    let scale = (size as f32 / w as f32).min(size as f32 / h as f32);
    let new_w = ((w as f32 * scale).round() as u32).clamp(1, size);
    let new_h = ((h as f32 * scale).round() as u32).clamp(1, size);
    let resized = downsample_rgba_clean(&rgba, new_w, new_h);
    let mut canvas = RgbaImage::from_pixel(size, size, Rgba([0, 0, 0, 0]));
    let ox = ((size - new_w) / 2) as i64;
    let oy = ((size - new_h) / 2) as i64;
    overlay(&mut canvas, &resized, ox, oy);
    canvas
}

fn apply_alpha_scale(img: &RgbaImage, scale: f32) -> RgbaImage {
    let mut out = img.clone();
    for px in out.pixels_mut() {
        px[3] = ((px[3] as f32 * scale).round()).clamp(0.0, 255.0) as u8;
    }
    out
}

// ============================================================================
// High-DPI Premultiplied Lanczos3 Downsampler & Anti-Aliased 2D Canvas
// ============================================================================

fn downsample_rgba_clean(src: &RgbaImage, dst_w: u32, dst_h: u32) -> RgbaImage {
    if src.width() == dst_w && src.height() == dst_h {
        return src.clone();
    }
    // Premultiply RGB by alpha so Lanczos3 never bleeds dark transparent RGB into edges.
    let mut premul = RgbaImage::new(src.width(), src.height());
    for (p_src, p_dst) in src.pixels().zip(premul.pixels_mut()) {
        let a = p_src[3] as f32 / 255.0;
        p_dst[0] = (p_src[0] as f32 * a).round() as u8;
        p_dst[1] = (p_src[1] as f32 * a).round() as u8;
        p_dst[2] = (p_src[2] as f32 * a).round() as u8;
        p_dst[3] = p_src[3];
    }

    let resized = resize(&premul, dst_w, dst_h, FilterType::Lanczos3);
    let mut out = RgbaImage::new(dst_w, dst_h);
    for (p_src, p_dst) in resized.pixels().zip(out.pixels_mut()) {
        let a_u8 = p_src[3];
        if a_u8 == 0 {
            *p_dst = Rgba([0, 0, 0, 0]);
        } else {
            let a = a_u8 as f32 / 255.0;
            p_dst[0] = (p_src[0] as f32 / a).clamp(0.0, 255.0).round() as u8;
            p_dst[1] = (p_src[1] as f32 / a).clamp(0.0, 255.0).round() as u8;
            p_dst[2] = (p_src[2] as f32 / a).clamp(0.0, 255.0).round() as u8;
            p_dst[3] = a_u8;
        }
    }
    out
}

#[derive(Clone, Copy)]
struct Color([u8; 4]);

impl Color {
    const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self([r, g, b, a])
    }

    const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self([r, g, b, 255])
    }

    fn lerp(self, other: Self, t: f32) -> Self {
        let t = t.clamp(0.0, 1.0);
        Self([
            (self.0[0] as f32 + (other.0[0] as f32 - self.0[0] as f32) * t).round() as u8,
            (self.0[1] as f32 + (other.0[1] as f32 - self.0[1] as f32) * t).round() as u8,
            (self.0[2] as f32 + (other.0[2] as f32 - self.0[2] as f32) * t).round() as u8,
            (self.0[3] as f32 + (other.0[3] as f32 - self.0[3] as f32) * t).round() as u8,
        ])
    }
}

/// Smooth SDF anti-aliased canvas operating in normalized `0.0..=1.0` coordinates.
struct Canvas {
    size: u32,
    s: f32,
    img: RgbaImage,
}

impl Canvas {
    fn new(size: u32) -> Self {
        Self {
            size,
            s: size as f32,
            img: RgbaImage::from_pixel(size, size, Rgba([0, 0, 0, 0])),
        }
    }

    fn into_image(self) -> RgbaImage {
        self.img
    }

    fn blend_px(&mut self, x: i32, y: i32, color: Color, coverage: f32) {
        if x < 0 || y < 0 || x >= self.size as i32 || y >= self.size as i32 {
            return;
        }
        let sa = (color.0[3] as f32 / 255.0) * coverage.clamp(0.0, 1.0);
        if sa <= 0.001 {
            return;
        }
        let px = self.img.get_pixel_mut(x as u32, y as u32);
        let dr = px[0] as f32 / 255.0;
        let dg = px[1] as f32 / 255.0;
        let db = px[2] as f32 / 255.0;
        let da = px[3] as f32 / 255.0;

        let sr = color.0[0] as f32 / 255.0;
        let sg = color.0[1] as f32 / 255.0;
        let sb = color.0[2] as f32 / 255.0;

        let out_a = sa + da * (1.0 - sa);
        if out_a <= 0.001 {
            return;
        }
        let inv = 1.0 - sa;
        px[0] = (((sr * sa + dr * da * inv) / out_a).clamp(0.0, 1.0) * 255.0).round() as u8;
        px[1] = (((sg * sa + dg * da * inv) / out_a).clamp(0.0, 1.0) * 255.0).round() as u8;
        px[2] = (((sb * sa + db * da * inv) / out_a).clamp(0.0, 1.0) * 255.0).round() as u8;
        px[3] = (out_a.clamp(0.0, 1.0) * 255.0).round() as u8;
    }

    fn fill_circle(&mut self, cx: f32, cy: f32, r: f32, color: Color) {
        let pcx = cx * self.s;
        let pcy = cy * self.s;
        let pr = r * self.s;
        let min_x = (pcx - pr - 2.0).floor() as i32;
        let max_x = (pcx + pr + 2.0).ceil() as i32;
        let min_y = (pcy - pr - 2.0).floor() as i32;
        let max_y = (pcy + pr + 2.0).ceil() as i32;
        for y in min_y..=max_y {
            let dy = (y as f32 + 0.5) - pcy;
            for x in min_x..=max_x {
                let dx = (x as f32 + 0.5) - pcx;
                let dist = (dx * dx + dy * dy).sqrt() - pr;
                let cov = smooth_edge(-dist);
                if cov > 0.0 {
                    self.blend_px(x, y, color, cov);
                }
            }
        }
    }

    fn fill_ellipse(&mut self, cx: f32, cy: f32, rx: f32, ry: f32, color: Color) {
        self.fill_ellipse_rot(cx, cy, rx, ry, 0.0, color);
    }

    fn fill_ellipse_gradient(
        &mut self,
        cx: f32,
        cy: f32,
        rx: f32,
        ry: f32,
        top_color: Color,
        bottom_color: Color,
    ) {
        let pcx = cx * self.s;
        let pcy = cy * self.s;
        let prx = (rx * self.s).max(0.5);
        let pry = (ry * self.s).max(0.5);
        let min_x = (pcx - prx - 2.0).floor() as i32;
        let max_x = (pcx + prx + 2.0).ceil() as i32;
        let min_y = (pcy - pry - 2.0).floor() as i32;
        let max_y = (pcy + pry + 2.0).ceil() as i32;
        for y in min_y..=max_y {
            let dy = (y as f32 + 0.5) - pcy;
            let grad_t = ((dy / (2.0 * pry)) + 0.5).clamp(0.0, 1.0);
            let col = top_color.lerp(bottom_color, grad_t);
            for x in min_x..=max_x {
                let dx = (x as f32 + 0.5) - pcx;
                let dist = ellipse_approx_sdf(dx, dy, prx, pry);
                let cov = smooth_edge(-dist);
                if cov > 0.0 {
                    self.blend_px(x, y, col, cov);
                }
            }
        }
    }

    fn fill_ellipse_rot(
        &mut self,
        cx: f32,
        cy: f32,
        rx: f32,
        ry: f32,
        angle: f32,
        color: Color,
    ) {
        let pcx = cx * self.s;
        let pcy = cy * self.s;
        let prx = (rx * self.s).max(0.5);
        let pry = (ry * self.s).max(0.5);
        let bound = prx.max(pry) + 2.0;
        let cos_a = angle.cos();
        let sin_a = angle.sin();
        let min_x = (pcx - bound).floor() as i32;
        let max_x = (pcx + bound).ceil() as i32;
        let min_y = (pcy - bound).floor() as i32;
        let max_y = (pcy + bound).ceil() as i32;
        for y in min_y..=max_y {
            let dy = (y as f32 + 0.5) - pcy;
            for x in min_x..=max_x {
                let dx = (x as f32 + 0.5) - pcx;
                let lx = dx * cos_a + dy * sin_a;
                let ly = -dx * sin_a + dy * cos_a;
                let dist = ellipse_approx_sdf(lx, ly, prx, pry);
                let cov = smooth_edge(-dist);
                if cov > 0.0 {
                    self.blend_px(x, y, color, cov);
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn fill_outlined_ellipse(
        &mut self,
        cx: f32,
        cy: f32,
        rx: f32,
        ry: f32,
        top_fill: Color,
        bot_fill: Color,
        outline: Color,
        stroke_w: f32,
    ) {
        self.fill_ellipse(cx, cy, rx + stroke_w, ry + stroke_w, outline);
        self.fill_ellipse_gradient(cx, cy, rx, ry, top_fill, bot_fill);
    }

    fn fill_soft_shadow(&mut self, cx: f32, cy: f32, rx: f32, ry: f32, max_alpha: u8) {
        let pcx = cx * self.s;
        let pcy = cy * self.s;
        let prx = (rx * self.s).max(1.0);
        let pry = (ry * self.s).max(1.0);
        let min_x = (pcx - prx - 2.0).floor() as i32;
        let max_x = (pcx + prx + 2.0).ceil() as i32;
        let min_y = (pcy - pry - 2.0).floor() as i32;
        let max_y = (pcy + pry + 2.0).ceil() as i32;
        for y in min_y..=max_y {
            let dy = ((y as f32 + 0.5) - pcy) / pry;
            for x in min_x..=max_x {
                let dx = ((x as f32 + 0.5) - pcx) / prx;
                let r2 = dx * dx + dy * dy;
                if r2 < 1.0 {
                    let falloff = (1.0 - r2).powf(1.6);
                    self.blend_px(x, y, Color::rgba(32, 24, 48, max_alpha), falloff);
                }
            }
        }
    }

    fn fill_triangle_rounded(
        &mut self,
        p0: (f32, f32),
        p1: (f32, f32),
        p2: (f32, f32),
        round: f32,
        color: Color,
    ) {
        let a = (p0.0 * self.s, p0.1 * self.s);
        let b = (p1.0 * self.s, p1.1 * self.s);
        let c = (p2.0 * self.s, p2.1 * self.s);
        let r = round * self.s;
        let min_x = (a.0.min(b.0).min(c.0) - r - 2.0).floor() as i32;
        let max_x = (a.0.max(b.0).max(c.0) + r + 2.0).ceil() as i32;
        let min_y = (a.1.min(b.1).min(c.1) - r - 2.0).floor() as i32;
        let max_y = (a.1.max(b.1).max(c.1) + r + 2.0).ceil() as i32;
        for y in min_y..=max_y {
            let py = y as f32 + 0.5;
            for x in min_x..=max_x {
                let px = x as f32 + 0.5;
                let d = sd_triangle((px, py), a, b, c) - r;
                let cov = smooth_edge(-d);
                if cov > 0.0 {
                    self.blend_px(x, y, color, cov);
                }
            }
        }
    }

    fn draw_capsule(&mut self, p0: (f32, f32), p1: (f32, f32), radius: f32, color: Color) {
        let a = (p0.0 * self.s, p0.1 * self.s);
        let b = (p1.0 * self.s, p1.1 * self.s);
        let r = (radius * self.s).max(0.5);
        let min_x = (a.0.min(b.0) - r - 2.0).floor() as i32;
        let max_x = (a.0.max(b.0) + r + 2.0).ceil() as i32;
        let min_y = (a.1.min(b.1) - r - 2.0).floor() as i32;
        let max_y = (a.1.max(b.1) + r + 2.0).ceil() as i32;
        for y in min_y..=max_y {
            let py = y as f32 + 0.5;
            for x in min_x..=max_x {
                let px = x as f32 + 0.5;
                let d = sd_segment((px, py), a, b) - r;
                let cov = smooth_edge(-d);
                if cov > 0.0 {
                    self.blend_px(x, y, color, cov);
                }
            }
        }
    }

    fn draw_quad_bezier(
        &mut self,
        p0: (f32, f32),
        p1: (f32, f32),
        p2: (f32, f32),
        radius: f32,
        color: Color,
    ) {
        let steps = 20;
        let mut pts = Vec::with_capacity(steps + 1);
        for i in 0..=steps {
            let t = i as f32 / steps as f32;
            let inv = 1.0 - t;
            let x = inv * inv * p0.0 + 2.0 * inv * t * p1.0 + t * t * p2.0;
            let y = inv * inv * p0.1 + 2.0 * inv * t * p1.1 + t * t * p2.1;
            pts.push((x * self.s, y * self.s));
        }
        let r = (radius * self.s).max(0.5);
        let min_x = (pts.iter().map(|p| p.0).fold(f32::INFINITY, f32::min) - r - 2.0).floor() as i32;
        let max_x =
            (pts.iter().map(|p| p.0).fold(f32::NEG_INFINITY, f32::max) + r + 2.0).ceil() as i32;
        let min_y = (pts.iter().map(|p| p.1).fold(f32::INFINITY, f32::min) - r - 2.0).floor() as i32;
        let max_y =
            (pts.iter().map(|p| p.1).fold(f32::NEG_INFINITY, f32::max) + r + 2.0).ceil() as i32;

        for y in min_y..=max_y {
            let py = y as f32 + 0.5;
            for x in min_x..=max_x {
                let px = x as f32 + 0.5;
                let mut best = f32::INFINITY;
                for seg in pts.windows(2) {
                    let d = sd_segment((px, py), seg[0], seg[1]);
                    if d < best {
                        best = d;
                    }
                }
                let cov = smooth_edge(-(best - r));
                if cov > 0.0 {
                    self.blend_px(x, y, color, cov);
                }
            }
        }
    }

    fn stroke_circle(&mut self, cx: f32, cy: f32, r: f32, thickness: f32, color: Color) {
        let pcx = cx * self.s;
        let pcy = cy * self.s;
        let pr = r * self.s;
        let half_t = (thickness * 0.5 * self.s).max(0.5);
        let min_x = (pcx - pr - half_t - 2.0).floor() as i32;
        let max_x = (pcx + pr + half_t + 2.0).ceil() as i32;
        let min_y = (pcy - pr - half_t - 2.0).floor() as i32;
        let max_y = (pcy + pr + half_t + 2.0).ceil() as i32;
        for y in min_y..=max_y {
            let dy = (y as f32 + 0.5) - pcy;
            for x in min_x..=max_x {
                let dx = (x as f32 + 0.5) - pcx;
                let d = ((dx * dx + dy * dy).sqrt() - pr).abs() - half_t;
                let cov = smooth_edge(-d);
                if cov > 0.0 {
                    self.blend_px(x, y, color, cov);
                }
            }
        }
    }

    /// Draws an adorable 4-point star sparkle with subtle outline for crisp visibility.
    fn draw_sparkle(&mut self, cx: f32, cy: f32, r: f32, fill: Color, outline: Color) {
        let pcx = cx * self.s;
        let pcy = cy * self.s;
        let pr = (r * self.s).max(1.0);
        let bound = pr + 3.0;
        let min_x = (pcx - bound).floor() as i32;
        let max_x = (pcx + bound).ceil() as i32;
        let min_y = (pcy - bound).floor() as i32;
        let max_y = (pcy + bound).ceil() as i32;
        for y in min_y..=max_y {
            let dy = ((y as f32 + 0.5) - pcy).abs() / pr;
            for x in min_x..=max_x {
                let dx = ((x as f32 + 0.5) - pcx).abs() / pr;
                // Astroid-like 4-point star: x^0.65 + y^0.65 <= 1
                let v = dx.powf(0.65) + dy.powf(0.65);
                let dist_px = (v - 1.0) * pr * 0.65;
                let out_cov = smooth_edge(-(dist_px - 1.6));
                if out_cov > 0.0 {
                    self.blend_px(x, y, outline, out_cov);
                }
                let in_cov = smooth_edge(-dist_px);
                if in_cov > 0.0 {
                    self.blend_px(x, y, fill, in_cov);
                }
            }
        }
    }

    /// Draws a bright glowing pastel-lavender `Z` with thick dark outline FIRST so it
    /// remains razor-sharp on both light and dark wallpapers!
    fn draw_sleep_z(&mut self, x: f32, y: f32, size: f32, alpha: u8) {
        let half = size * 0.5;
        let tl = (x - half, y - half);
        let tr = (x + half, y - half);
        let bl = (x - half, y + half);
        let br = (x + half, y + half);

        let dark_outline = Color::rgba(34, 22, 62, alpha);
        let soft_glow = Color::rgba(192, 168, 255, ((alpha as f32) * 0.52) as u8);
        let bright_fill = Color::rgba(224, 208, 255, alpha);

        let r_glow = size * 0.28;
        let r_out = size * 0.21;
        let r_in = size * 0.115;

        for (col, rad) in [
            (soft_glow, r_glow),
            (dark_outline, r_out),
            (bright_fill, r_in),
        ] {
            self.draw_capsule(tl, tr, rad, col);
            self.draw_capsule(tr, bl, rad, col);
            self.draw_capsule(bl, br, rad, col);
        }
    }

    /// Draws a cute floating magnifying glass (used in `Thinking` state).
    fn draw_magnifying_glass(&mut self, cx: f32, cy: f32, r: f32) {
        let rim = Color::rgb(98, 76, 168);
        let outline = Color::rgb(42, 32, 66);
        let handle = Color::rgb(138, 102, 74);
        let glass = Color::rgba(165, 243, 252, 200);

        // Handle extending down-right
        let h0 = (cx + r * 0.68, cy + r * 0.68);
        let h1 = (cx + r * 1.48, cy + r * 1.48);
        self.draw_capsule(h0, h1, r * 0.28, outline);
        self.draw_capsule(h0, h1, r * 0.16, handle);

        // Rim & tinted lens
        self.fill_circle(cx, cy, r + 0.018, outline);
        self.fill_circle(cx, cy, r + 0.008, rim);
        self.fill_circle(cx, cy, r * 0.78, glass);

        // Lens highlight gleam
        self.fill_ellipse_rot(
            cx - r * 0.26,
            cy - r * 0.26,
            r * 0.26,
            r * 0.13,
            -0.7,
            Color::rgba(255, 255, 255, 230),
        );
    }

    /// Draws a squishy jelly slime dome (rounded top, subtly flattened bottom).
    #[allow(clippy::too_many_arguments)]
    fn fill_slime_body(
        &mut self,
        cx: f32,
        cy: f32,
        rx: f32,
        ry: f32,
        top_col: Color,
        bot_col: Color,
        outline: Color,
        stroke_w: f32,
    ) {
        let pcx = cx * self.s;
        let pcy = cy * self.s;
        let prx = (rx * self.s).max(1.0);
        let pry = (ry * self.s).max(1.0);
        let sw = stroke_w * self.s;
        let min_x = (pcx - prx - sw - 3.0).floor() as i32;
        let max_x = (pcx + prx + sw + 3.0).ceil() as i32;
        let min_y = (pcy - pry - sw - 3.0).floor() as i32;
        let max_y = (pcy + pry + sw + 3.0).ceil() as i32;

        for y in min_y..=max_y {
            let dy = (y as f32 + 0.5) - pcy;
            let ny = dy / pry;
            // Wider squishy base below center, slightly narrower dome above
            let width_mod = if ny > 0.0 {
                1.0 + 0.12 * ny.min(1.0)
            } else {
                1.0 - 0.10 * (-ny).min(1.0)
            };
            let eff_rx = prx * width_mod;
            let grad_t = ((ny + 1.0) * 0.5).clamp(0.0, 1.0);
            let fill_col = top_col.lerp(bot_col, grad_t);

            for x in min_x..=max_x {
                let dx = (x as f32 + 0.5) - pcx;
                // Superellipse power slightly higher at bottom for flat squishy seat
                let p_exp = if ny > 0.15 { 2.55 } else { 2.05 };
                let u = (dx.abs() / eff_rx).powf(p_exp) + (dy.abs() / pry).powf(p_exp);
                let dist = (u.powf(1.0 / p_exp) - 1.0) * eff_rx.min(pry);

                let out_cov = smooth_edge(-(dist - sw));
                if out_cov > 0.0 {
                    self.blend_px(x, y, outline, out_cov);
                }
                let in_cov = smooth_edge(-dist);
                if in_cov > 0.0 {
                    self.blend_px(x, y, fill_col, in_cov);
                }
            }
        }
    }
}

fn smooth_edge(signed_inside_px: f32) -> f32 {
    let t = (signed_inside_px + 0.65) / 1.3;
    let c = t.clamp(0.0, 1.0);
    c * c * (3.0 - 2.0 * c)
}

fn ellipse_approx_sdf(dx: f32, dy: f32, rx: f32, ry: f32) -> f32 {
    let nx = dx / rx;
    let ny = dy / ry;
    let k0 = (nx * nx + ny * ny).sqrt();
    if k0 < 1e-6 {
        return -rx.min(ry);
    }
    let gx = dx / (rx * rx);
    let gy = dy / (ry * ry);
    let k1 = (gx * gx + gy * gy).sqrt();
    k0 * (k0 - 1.0) / k1.max(1e-6)
}

fn sd_segment(p: (f32, f32), a: (f32, f32), b: (f32, f32)) -> f32 {
    let pax = p.0 - a.0;
    let pay = p.1 - a.1;
    let bax = b.0 - a.0;
    let bay = b.1 - a.1;
    let denom = bax * bax + bay * bay;
    let h = if denom > 1e-6 {
        ((pax * bax + pay * bay) / denom).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let dx = pax - bax * h;
    let dy = pay - bay * h;
    (dx * dx + dy * dy).sqrt()
}

fn sd_triangle(p: (f32, f32), p0: (f32, f32), p1: (f32, f32), p2: (f32, f32)) -> f32 {
    let d0 = sd_segment(p, p0, p1);
    let d1 = sd_segment(p, p1, p2);
    let d2 = sd_segment(p, p2, p0);
    let min_d = d0.min(d1).min(d2);

    let c0 = (p1.0 - p0.0) * (p.1 - p0.1) - (p1.1 - p0.1) * (p.0 - p0.0);
    let c1 = (p2.0 - p1.0) * (p.1 - p1.1) - (p2.1 - p1.1) * (p.0 - p1.0);
    let c2 = (p0.0 - p2.0) * (p.1 - p2.1) - (p0.1 - p2.1) * (p.0 - p2.0);
    let inside = (c0 >= 0.0 && c1 >= 0.0 && c2 >= 0.0) || (c0 <= 0.0 && c1 <= 0.0 && c2 <= 0.0);
    if inside {
        -min_d
    } else {
        min_d
    }
}

// ============================================================================
// Procedural Chibi Skin Generators (2x Supersampled -> Premultiplied Lanczos3)
// ============================================================================

fn generate_builtin_skin(skin_name: &str, size: u32) -> HashMap<PetState, Vec<RgbaImage>> {
    let render_size = (size * 2).max(128);
    let mut map = HashMap::with_capacity(PetState::all().len());

    for &state in PetState::all() {
        let count = state_frame_count(state);
        let mut frames = Vec::with_capacity(count);
        for frame_idx in 0..count {
            let hi_res = match skin_name {
                "shiba_pup" => render_shiba_pup(state, frame_idx, render_size),
                "pixel_slime" => render_pixel_slime(state, frame_idx, render_size),
                _ => render_mochi_cat(state, frame_idx, render_size),
            };
            let final_img = downsample_rgba_clean(&hi_res, size, size);
            frames.push(final_img);
        }
        map.insert(state, frames);
    }

    map
}

const fn state_frame_count(state: PetState) -> usize {
    match state {
        PetState::Idle => 4,
        PetState::Walking => 4,
        PetState::Sleeping => 4,
        PetState::Dragged => 2,
        PetState::Falling => 2,
        PetState::Thinking => 4,
        PetState::Speaking => 4,
        PetState::Ghost => 2,
    }
}

/// Shared adorable expression helpers for eyes/mouth/Zzz/sparkles.
#[allow(clippy::too_many_arguments)]
fn draw_cute_eyes(
    c: &mut Canvas,
    lx: f32,
    rx: f32,
    y: f32,
    eye_r: f32,
    eye_col: Color,
    state: PetState,
    frame_idx: usize,
) {
    match state {
        PetState::Idle if frame_idx == 3 => {
            // Adorable blink frame (`- -`)
            c.draw_quad_bezier(
                (lx - eye_r * 1.15, y),
                (lx, y + eye_r * 0.55),
                (lx + eye_r * 1.15, y),
                0.013,
                eye_col,
            );
            c.draw_quad_bezier(
                (rx - eye_r * 1.15, y),
                (rx, y + eye_r * 0.55),
                (rx + eye_r * 1.15, y),
                0.013,
                eye_col,
            );
        }
        PetState::Sleeping => {
            // Peaceful curved sleeping eyes (`u u`)
            c.draw_quad_bezier(
                (lx - eye_r * 1.25, y - 0.005),
                (lx, y + eye_r * 0.9),
                (lx + eye_r * 1.25, y - 0.005),
                0.014,
                eye_col,
            );
            c.draw_quad_bezier(
                (rx - eye_r * 1.25, y - 0.005),
                (rx, y + eye_r * 0.9),
                (rx + eye_r * 1.25, y - 0.005),
                0.014,
                eye_col,
            );
        }
        PetState::Speaking => {
            // Happy starry sparkling eyes!
            for ex in [lx, rx] {
                c.fill_circle(ex, y, eye_r * 1.08, eye_col);
                c.draw_sparkle(
                    ex,
                    y,
                    eye_r * 0.78,
                    Color::rgb(255, 245, 168),
                    Color::rgba(255, 255, 255, 160),
                );
                c.fill_circle(
                    ex - eye_r * 0.35,
                    y - eye_r * 0.35,
                    eye_r * 0.24,
                    Color::rgb(255, 255, 255),
                );
            }
        }
        PetState::Dragged | PetState::Falling => {
            // Wide surprised glossy eyes
            for ex in [lx, rx] {
                c.fill_circle(ex, y, eye_r * 1.18, eye_col);
                c.fill_circle(
                    ex - eye_r * 0.32,
                    y - eye_r * 0.35,
                    eye_r * 0.38,
                    Color::rgb(255, 255, 255),
                );
                c.fill_circle(
                    ex + eye_r * 0.32,
                    y + eye_r * 0.32,
                    eye_r * 0.18,
                    Color::rgba(255, 255, 255, 210),
                );
            }
        }
        PetState::Ghost => {
            // Serene dreamy arched eyes (`^ ^`)
            c.draw_quad_bezier(
                (lx - eye_r * 1.1, y + 0.012),
                (lx, y - eye_r * 0.85),
                (lx + eye_r * 1.1, y + 0.012),
                0.013,
                eye_col,
            );
            c.draw_quad_bezier(
                (rx - eye_r * 1.1, y + 0.012),
                (rx, y - eye_r * 0.85),
                (rx + eye_r * 1.1, y + 0.012),
                0.013,
                eye_col,
            );
        }
        _ => {
            // Big expressive kawaii eyes with dual specular catchlights
            let look_x = if state == PetState::Thinking {
                eye_r * 0.18
            } else {
                0.0
            };
            let look_y = if state == PetState::Thinking {
                -eye_r * 0.12
            } else {
                0.0
            };
            for ex in [lx, rx] {
                c.fill_circle(ex, y, eye_r, eye_col);
                c.fill_circle(
                    ex - eye_r * 0.30 + look_x,
                    y - eye_r * 0.32 + look_y,
                    eye_r * 0.36,
                    Color::rgb(255, 255, 255),
                );
                c.fill_circle(
                    ex + eye_r * 0.28 + look_x * 0.5,
                    y + eye_r * 0.28 + look_y * 0.5,
                    eye_r * 0.16,
                    Color::rgba(255, 255, 255, 220),
                );
            }
        }
    }
}

fn draw_floating_zzz(c: &mut Canvas, frame_idx: usize) {
    let phase = (frame_idx as f32 / 4.0) * 2.0 * PI;
    let drift = phase.sin() * 0.016;
    // Three ascending cleanly-spaced Z letters with dark outline + bright pastel-lavender fill
    c.draw_sleep_z(0.65, 0.37 - drift * 0.6, 0.068, 238);
    c.draw_sleep_z(0.76, 0.25 - drift, 0.088, 248);
    c.draw_sleep_z(0.87, 0.12 - drift * 1.2, 0.106, 255);
}

fn draw_thinking_props(c: &mut Canvas, frame_idx: usize) {
    let phase = (frame_idx as f32 / 4.0) * 2.0 * PI;
    let bob = phase.sin() * 0.016;
    c.draw_magnifying_glass(0.76, 0.54 + bob, 0.095);

    let s1 = 0.048 + 0.012 * phase.cos();
    let s2 = 0.036 + 0.010 * (-phase).sin();
    c.draw_sparkle(
        0.22,
        0.21 + bob * 0.7,
        s1,
        Color::rgb(253, 224, 71),
        Color::rgb(68, 48, 22),
    );
    c.draw_sparkle(
        0.82,
        0.22 - bob * 0.8,
        s2,
        Color::rgb(125, 211, 252),
        Color::rgb(28, 48, 86),
    );
}

fn draw_speaking_sparkles(c: &mut Canvas, frame_idx: usize) {
    let phase = (frame_idx as f32 / 4.0) * 2.0 * PI;
    let s1 = 0.046 + 0.012 * phase.sin();
    let s2 = 0.038 + 0.012 * phase.cos();
    c.draw_sparkle(
        0.18,
        0.24 + 0.015 * phase.cos(),
        s1,
        Color::rgb(253, 224, 71),
        Color::rgb(68, 46, 20),
    );
    c.draw_sparkle(
        0.84,
        0.22 - 0.015 * phase.sin(),
        s2,
        Color::rgb(249, 168, 212),
        Color::rgb(78, 30, 56),
    );
}

// ----------------------------------------------------------------------------
// Skin 1: Mochi Cat (creamy mochi round cat)
// ----------------------------------------------------------------------------

fn render_mochi_cat(state: PetState, frame_idx: usize, render_size: u32) -> RgbaImage {
    let mut c = Canvas::new(render_size);
    let phase = (frame_idx as f32 / state_frame_count(state) as f32) * 2.0 * PI;

    let outline = Color::rgb(74, 52, 58);
    let body_top = Color::rgb(255, 251, 244);
    let body_bot = Color::rgb(246, 232, 214);
    let ear_inner = Color::rgb(255, 182, 202);
    let stripe = Color::rgb(226, 196, 174);
    let cheek = Color::rgba(255, 148, 174, 175);
    let nose = Color::rgb(255, 128, 156);
    let eye_col = Color::rgb(52, 34, 42);
    let tail_tip = Color::rgb(236, 204, 178);
    let sw = 0.022;

    if state == PetState::Ghost {
        // Soft ethereal lavender aura
        c.fill_circle(0.50, 0.54, 0.40, Color::rgba(196, 181, 253, 55));
    }

    let bob = match state {
        PetState::Idle => phase.sin() * 0.014,
        PetState::Walking => -(phase.sin().abs() * 0.032),
        PetState::Sleeping => phase.sin() * 0.008,
        PetState::Dragged => 0.0,
        PetState::Falling => -0.02 + 0.012 * phase.sin(),
        PetState::Thinking => phase.sin() * 0.012,
        PetState::Speaking => -(phase.sin().abs() * 0.028),
        PetState::Ghost => phase.sin() * 0.024,
    };

    // Soft ground shadow when grounded
    if !matches!(
        state,
        PetState::Dragged | PetState::Falling | PetState::Ghost
    ) {
        let shadow_rx = if state == PetState::Sleeping {
            0.34
        } else {
            0.27
        };
        c.fill_soft_shadow(0.50, 0.87, shadow_rx, 0.055, 78);
    }

    if state == PetState::Sleeping {
        // Curled-up round cozy mochi cat
        let cy = 0.67 + bob;
        // Cozy curled tail wrapping gently around the right
        c.draw_quad_bezier(
            (0.70, cy + 0.02),
            (0.88, cy + 0.07),
            (0.68, cy + 0.16),
            0.050,
            outline,
        );
        c.draw_quad_bezier(
            (0.70, cy + 0.02),
            (0.88, cy + 0.07),
            (0.68, cy + 0.16),
            0.031,
            body_bot,
        );
        c.fill_circle(0.68, cy + 0.16, 0.030, tail_tip);

        // Perky visible sleeping cat ears
        draw_cat_ear(
            &mut c,
            (0.28, cy - 0.25),
            (0.21, cy - 0.04),
            (0.40, cy - 0.12),
            outline,
            body_top,
            ear_inner,
        );
        draw_cat_ear(
            &mut c,
            (0.64, cy - 0.25),
            (0.52, cy - 0.12),
            (0.71, cy - 0.04),
            outline,
            body_top,
            ear_inner,
        );

        // Curled mochi bun body
        c.fill_outlined_ellipse(0.47, cy, 0.30, 0.19, body_top, body_bot, outline, sw);
        // Subtle forehead stripes
        c.draw_capsule((0.46, cy - 0.16), (0.46, cy - 0.10), 0.012, stripe);
        c.draw_capsule((0.41, cy - 0.15), (0.42, cy - 0.10), 0.010, stripe);
        c.draw_capsule((0.51, cy - 0.15), (0.50, cy - 0.10), 0.010, stripe);

        // Cozy sleeping face with peaceful little cat smile
        draw_cute_eyes(&mut c, 0.36, 0.56, cy - 0.015, 0.036, eye_col, state, frame_idx);
        c.fill_ellipse(0.29, cy + 0.035, 0.044, 0.024, cheek);
        c.fill_ellipse(0.63, cy + 0.035, 0.044, 0.024, cheek);
        c.fill_ellipse(0.46, cy + 0.028, 0.017, 0.012, nose);
        c.draw_quad_bezier(
            (0.425, cy + 0.060),
            (0.443, cy + 0.082),
            (0.46, cy + 0.056),
            0.009,
            outline,
        );
        c.draw_quad_bezier(
            (0.46, cy + 0.056),
            (0.477, cy + 0.082),
            (0.495, cy + 0.060),
            0.009,
            outline,
        );

        // Two tiny cozy paws tucked at the bottom edges
        c.fill_outlined_ellipse(0.32, cy + 0.16, 0.055, 0.032, body_top, body_bot, outline, 0.015);
        c.fill_outlined_ellipse(0.58, cy + 0.16, 0.055, 0.032, body_top, body_bot, outline, 0.015);

        draw_floating_zzz(&mut c, frame_idx);
        return c.into_image();
    }

    // Bobbing tail behind body
    let tail_wag = match state {
        PetState::Walking => phase.sin() * 0.07,
        PetState::Dragged | PetState::Falling => phase.cos() * 0.05,
        _ => phase.sin() * 0.035,
    };
    let tail_base = (0.24, 0.66 + bob);
    let tail_ctrl = (0.09, 0.54 + bob + tail_wag);
    let tail_end = (0.16, 0.39 + bob + tail_wag * 0.8);
    c.draw_quad_bezier(tail_base, tail_ctrl, tail_end, 0.055, outline);
    c.draw_quad_bezier(tail_base, tail_ctrl, tail_end, 0.035, body_top);
    c.fill_circle(tail_end.0, tail_end.1, 0.034, tail_tip);

    // Body dimensions (slightly stretched vertically when dragged!)
    let (body_cy, body_rx, body_ry) = match state {
        PetState::Dragged => (0.58, 0.25, 0.29),
        PetState::Falling => (0.54 + bob, 0.27, 0.25),
        _ => (0.56 + bob, 0.28, 0.26),
    };

    // Cute ears (flap slightly up when falling!)
    let ear_lift = if state == PetState::Falling { -0.04 } else { 0.0 };
    let ear_twitch = if state == PetState::Idle && frame_idx == 2 {
        -0.015
    } else {
        0.0
    };
    draw_cat_ear(
        &mut c,
        (0.31, body_cy - body_ry - 0.09 + ear_lift),
        (0.24, body_cy - body_ry + 0.09),
        (0.44, body_cy - body_ry + 0.02),
        outline,
        body_top,
        ear_inner,
    );
    draw_cat_ear(
        &mut c,
        (0.69 + ear_twitch, body_cy - body_ry - 0.09 + ear_lift),
        (0.56, body_cy - body_ry + 0.02),
        (0.76, body_cy - body_ry + 0.09),
        outline,
        body_top,
        ear_inner,
    );

    // Round creamy mochi body/head silhouette
    c.fill_outlined_ellipse(0.50, body_cy, body_rx, body_ry, body_top, body_bot, outline, sw);

    // Forehead cream-caramel tabby stripes
    let top_y = body_cy - body_ry;
    c.draw_capsule((0.50, top_y + 0.035), (0.50, top_y + 0.095), 0.013, stripe);
    c.draw_capsule((0.44, top_y + 0.045), (0.45, top_y + 0.092), 0.011, stripe);
    c.draw_capsule((0.56, top_y + 0.045), (0.55, top_y + 0.092), 0.011, stripe);

    // Paws depending on state
    match state {
        PetState::Walking => {
            let step = phase.sin() * 0.048;
            c.fill_outlined_ellipse(0.39 + step, 0.80 + bob * 0.3, 0.062, 0.045, body_top, body_bot, outline, 0.017);
            c.fill_outlined_ellipse(0.61 - step, 0.80 + bob * 0.3, 0.062, 0.045, body_top, body_bot, outline, 0.017);
        }
        PetState::Dragged => {
            let wig = phase.sin() * 0.022;
            // Dangling paws positioned cleanly below cheeks/whiskers
            c.fill_outlined_ellipse(0.37 + wig, 0.87, 0.050, 0.058, body_top, body_bot, outline, 0.017);
            c.fill_outlined_ellipse(0.63 - wig, 0.87, 0.050, 0.058, body_top, body_bot, outline, 0.017);
            c.fill_outlined_ellipse(0.26, 0.72 + wig, 0.044, 0.046, body_top, body_bot, outline, 0.015);
            c.fill_outlined_ellipse(0.74, 0.72 - wig, 0.044, 0.046, body_top, body_bot, outline, 0.015);
        }
        PetState::Falling => {
            let wave = phase.sin() * 0.03;
            c.fill_outlined_ellipse(0.24, 0.56 + wave, 0.055, 0.042, body_top, body_bot, outline, 0.016);
            c.fill_outlined_ellipse(0.76, 0.56 - wave, 0.055, 0.042, body_top, body_bot, outline, 0.016);
            c.fill_outlined_ellipse(0.39, 0.82 - wave, 0.052, 0.052, body_top, body_bot, outline, 0.016);
            c.fill_outlined_ellipse(0.61, 0.82 + wave, 0.052, 0.052, body_top, body_bot, outline, 0.016);
        }
        _ => {
            c.fill_outlined_ellipse(0.39, body_cy + body_ry - 0.02, 0.062, 0.042, body_top, body_bot, outline, 0.017);
            c.fill_outlined_ellipse(0.61, body_cy + body_ry - 0.02, 0.062, 0.042, body_top, body_bot, outline, 0.017);
        }
    }

    // Face features
    let face_y = body_cy - 0.02;
    draw_cute_eyes(&mut c, 0.39, 0.61, face_y, 0.042, eye_col, state, frame_idx);

    // Rosy cheeks
    c.fill_ellipse(0.31, face_y + 0.055, 0.048, 0.026, cheek);
    c.fill_ellipse(0.69, face_y + 0.055, 0.048, 0.026, cheek);

    // Tiny pink nose
    c.fill_ellipse(0.50, face_y + 0.045, 0.019, 0.013, nose);

    // Expressive mouth
    match state {
        PetState::Dragged | PetState::Falling => {
            // Surprised `O` mouth
            c.fill_circle(0.50, face_y + 0.095, 0.028, outline);
            c.fill_circle(0.50, face_y + 0.095, 0.017, Color::rgb(255, 132, 158));
        }
        PetState::Speaking => {
            // Cheerful open smile
            c.fill_ellipse(0.50, face_y + 0.092, 0.036, 0.028, outline);
            c.fill_ellipse(0.50, face_y + 0.096, 0.025, 0.018, Color::rgb(255, 134, 160));
        }
        _ => {
            // Classic cute `:3` / `w` cat mouth
            c.draw_quad_bezier(
                (0.455, face_y + 0.078),
                (0.478, face_y + 0.105),
                (0.50, face_y + 0.072),
                0.010,
                outline,
            );
            c.draw_quad_bezier(
                (0.50, face_y + 0.072),
                (0.522, face_y + 0.105),
                (0.545, face_y + 0.078),
                0.010,
                outline,
            );
        }
    }

    // Delicate whiskers
    c.draw_capsule((0.23, face_y + 0.03), (0.31, face_y + 0.042), 0.007, outline);
    c.draw_capsule((0.24, face_y + 0.075), (0.31, face_y + 0.068), 0.007, outline);
    c.draw_capsule((0.69, face_y + 0.042), (0.77, face_y + 0.03), 0.007, outline);
    c.draw_capsule((0.69, face_y + 0.068), (0.76, face_y + 0.075), 0.007, outline);

    // State props
    if state == PetState::Thinking {
        draw_thinking_props(&mut c, frame_idx);
    } else if state == PetState::Speaking {
        draw_speaking_sparkles(&mut c, frame_idx);
    }

    let img = c.into_image();
    if state == PetState::Ghost {
        apply_alpha_scale(&img, 0.62)
    } else {
        img
    }
}

fn draw_cat_ear(
    c: &mut Canvas,
    tip: (f32, f32),
    left_base: (f32, f32),
    right_base: (f32, f32),
    outline: Color,
    outer_fill: Color,
    inner_fill: Color,
) {
    c.fill_triangle_rounded(tip, left_base, right_base, 0.028, outline);
    c.fill_triangle_rounded(tip, left_base, right_base, 0.008, outer_fill);
    let cx = (tip.0 + left_base.0 + right_base.0) / 3.0;
    let cy = (tip.1 + left_base.1 + right_base.1) / 3.0;
    let shrink = |p: (f32, f32)| (cx + (p.0 - cx) * 0.52, cy + (p.1 - cy) * 0.52);
    c.fill_triangle_rounded(shrink(tip), shrink(left_base), shrink(right_base), 0.006, inner_fill);
}

// ----------------------------------------------------------------------------
// Skin 2: Shiba Pup (golden Shiba Inu with white cheeks, eyebrow dots & curly tail)
// ----------------------------------------------------------------------------

fn render_shiba_pup(state: PetState, frame_idx: usize, render_size: u32) -> RgbaImage {
    let mut c = Canvas::new(render_size);
    let phase = (frame_idx as f32 / state_frame_count(state) as f32) * 2.0 * PI;

    let outline = Color::rgb(78, 49, 34);
    let fur_top = Color::rgb(244, 174, 88);
    let fur_bot = Color::rgb(226, 146, 62);
    let cream = Color::rgb(255, 248, 236);
    let ear_inner = Color::rgb(255, 200, 176);
    let cheek = Color::rgba(255, 142, 152, 165);
    let eye_col = Color::rgb(46, 30, 24);
    let nose_col = Color::rgb(48, 32, 28);
    let tongue = Color::rgb(255, 130, 154);
    let sw = 0.022;

    if state == PetState::Ghost {
        c.fill_circle(0.50, 0.54, 0.40, Color::rgba(253, 224, 165, 55));
    }

    let bob = match state {
        PetState::Idle => phase.sin() * 0.014,
        PetState::Walking => -(phase.sin().abs() * 0.034),
        PetState::Sleeping => phase.sin() * 0.008,
        PetState::Dragged => 0.0,
        PetState::Falling => -0.02 + 0.012 * phase.sin(),
        PetState::Thinking => phase.sin() * 0.012,
        PetState::Speaking => -(phase.sin().abs() * 0.028),
        PetState::Ghost => phase.sin() * 0.024,
    };

    if !matches!(
        state,
        PetState::Dragged | PetState::Falling | PetState::Ghost
    ) {
        let shadow_rx = if state == PetState::Sleeping {
            0.34
        } else {
            0.27
        };
        c.fill_soft_shadow(0.50, 0.87, shadow_rx, 0.055, 78);
    }

    if state == PetState::Sleeping {
        let cy = 0.67 + bob;
        // Curly fluffy Shiba tail resting at back
        c.fill_circle(0.76, cy - 0.01, 0.090, outline);
        c.fill_circle(0.76, cy - 0.01, 0.070, fur_top);
        c.fill_circle(0.75, cy + 0.01, 0.038, cream);

        // Perky visible sleeping Shiba ears
        draw_cat_ear(
            &mut c,
            (0.27, cy - 0.25),
            (0.20, cy - 0.04),
            (0.39, cy - 0.12),
            outline,
            fur_top,
            ear_inner,
        );
        draw_cat_ear(
            &mut c,
            (0.63, cy - 0.25),
            (0.51, cy - 0.12),
            (0.70, cy - 0.04),
            outline,
            fur_top,
            ear_inner,
        );

        c.fill_outlined_ellipse(0.47, cy, 0.30, 0.19, fur_top, fur_bot, outline, sw);
        // Cream Shiba lower face mask
        c.fill_ellipse(0.46, cy + 0.055, 0.22, 0.105, cream);
        // Signature Shiba eyebrow dots
        c.fill_ellipse(0.37, cy - 0.085, 0.028, 0.018, cream);
        c.fill_ellipse(0.55, cy - 0.085, 0.028, 0.018, cream);

        draw_cute_eyes(&mut c, 0.36, 0.56, cy - 0.015, 0.036, eye_col, state, frame_idx);
        c.fill_ellipse(0.29, cy + 0.035, 0.044, 0.024, cheek);
        c.fill_ellipse(0.63, cy + 0.035, 0.044, 0.024, cheek);
        c.fill_ellipse(0.46, cy + 0.032, 0.024, 0.016, nose_col);
        // Peaceful sleeping puppy smile
        c.draw_quad_bezier(
            (0.425, cy + 0.064),
            (0.443, cy + 0.086),
            (0.46, cy + 0.060),
            0.009,
            outline,
        );
        c.draw_quad_bezier(
            (0.46, cy + 0.060),
            (0.477, cy + 0.086),
            (0.495, cy + 0.064),
            0.009,
            outline,
        );
        // Tucked cozy cream paws
        c.fill_outlined_ellipse(0.32, cy + 0.16, 0.055, 0.032, cream, cream, outline, 0.015);
        c.fill_outlined_ellipse(0.58, cy + 0.16, 0.055, 0.032, cream, cream, outline, 0.015);

        draw_floating_zzz(&mut c, frame_idx);
        return c.into_image();
    }

    // Iconic curly golden-cream Shiba tail curled up on the left side!
    let tail_wag = phase.sin() * 0.028;
    let tcx = 0.21;
    let tcy = 0.54 + bob + tail_wag;
    c.fill_circle(tcx, tcy, 0.095, outline);
    c.fill_circle(tcx, tcy, 0.074, fur_top);
    c.fill_circle(tcx + 0.012, tcy + 0.015, 0.042, cream);
    c.stroke_circle(tcx + 0.006, tcy + 0.008, 0.030, 0.016, outline);

    let (body_cy, body_rx, body_ry) = match state {
        PetState::Dragged => (0.58, 0.25, 0.29),
        PetState::Falling => (0.54 + bob, 0.27, 0.25),
        _ => (0.56 + bob, 0.28, 0.26),
    };

    // Perky Shiba ears
    let ear_lift = if state == PetState::Falling { -0.04 } else { 0.0 };
    draw_cat_ear(
        &mut c,
        (0.30, body_cy - body_ry - 0.10 + ear_lift),
        (0.23, body_cy - body_ry + 0.09),
        (0.44, body_cy - body_ry + 0.02),
        outline,
        fur_top,
        ear_inner,
    );
    draw_cat_ear(
        &mut c,
        (0.70, body_cy - body_ry - 0.10 + ear_lift),
        (0.56, body_cy - body_ry + 0.02),
        (0.77, body_cy - body_ry + 0.09),
        outline,
        fur_top,
        ear_inner,
    );

    // Chubby golden Shiba body/head
    c.fill_outlined_ellipse(0.50, body_cy, body_rx, body_ry, fur_top, fur_bot, outline, sw);

    // Cream Shiba cheek/muzzle/belly mask (distinctive urajiro pattern!)
    c.fill_ellipse(0.50, body_cy + 0.09, body_rx * 0.84, body_ry * 0.58, cream);
    c.fill_ellipse(0.37, body_cy + 0.05, 0.11, 0.085, cream);
    c.fill_ellipse(0.63, body_cy + 0.05, 0.11, 0.085, cream);

    // Cute cream Shiba eyebrow dots ("maro")
    let face_y = body_cy - 0.02;
    c.fill_ellipse(0.40, face_y - 0.075, 0.032, 0.020, cream);
    c.fill_ellipse(0.60, face_y - 0.075, 0.032, 0.020, cream);

    // Paws (cream Shiba socks!)
    match state {
        PetState::Walking => {
            let step = phase.sin() * 0.048;
            c.fill_outlined_ellipse(0.39 + step, 0.80 + bob * 0.3, 0.062, 0.045, cream, cream, outline, 0.017);
            c.fill_outlined_ellipse(0.61 - step, 0.80 + bob * 0.3, 0.062, 0.045, cream, cream, outline, 0.017);
        }
        PetState::Dragged => {
            let wig = phase.sin() * 0.022;
            c.fill_outlined_ellipse(0.37 + wig, 0.87, 0.050, 0.058, cream, cream, outline, 0.017);
            c.fill_outlined_ellipse(0.63 - wig, 0.87, 0.050, 0.058, cream, cream, outline, 0.017);
            c.fill_outlined_ellipse(0.26, 0.72 + wig, 0.044, 0.046, cream, cream, outline, 0.015);
            c.fill_outlined_ellipse(0.74, 0.72 - wig, 0.044, 0.046, cream, cream, outline, 0.015);
        }
        PetState::Falling => {
            let wave = phase.sin() * 0.03;
            c.fill_outlined_ellipse(0.24, 0.56 + wave, 0.055, 0.042, cream, cream, outline, 0.016);
            c.fill_outlined_ellipse(0.76, 0.56 - wave, 0.055, 0.042, cream, cream, outline, 0.016);
            c.fill_outlined_ellipse(0.39, 0.82 - wave, 0.052, 0.052, cream, cream, outline, 0.016);
            c.fill_outlined_ellipse(0.61, 0.82 + wave, 0.052, 0.052, cream, cream, outline, 0.016);
        }
        _ => {
            c.fill_outlined_ellipse(0.39, body_cy + body_ry - 0.02, 0.062, 0.042, cream, cream, outline, 0.017);
            c.fill_outlined_ellipse(0.61, body_cy + body_ry - 0.02, 0.062, 0.042, cream, cream, outline, 0.017);
        }
    }

    // Eyes & cheeks
    draw_cute_eyes(&mut c, 0.39, 0.61, face_y, 0.040, eye_col, state, frame_idx);
    c.fill_ellipse(0.31, face_y + 0.055, 0.046, 0.025, cheek);
    c.fill_ellipse(0.69, face_y + 0.055, 0.046, 0.025, cheek);

    // Glossy Shiba button nose
    c.fill_ellipse(0.50, face_y + 0.042, 0.026, 0.018, nose_col);
    c.fill_ellipse(0.493, face_y + 0.036, 0.008, 0.005, Color::rgba(255, 255, 255, 190));

    // Mouth & happy puppy tongue
    match state {
        PetState::Dragged | PetState::Falling => {
            c.fill_circle(0.50, face_y + 0.095, 0.028, outline);
            c.fill_circle(0.50, face_y + 0.095, 0.017, tongue);
        }
        PetState::Speaking | PetState::Walking => {
            // Happy puppy smile + cute pink tongue blep!
            c.fill_ellipse(0.50, face_y + 0.102, 0.024, 0.026, outline);
            c.fill_ellipse(0.50, face_y + 0.104, 0.017, 0.019, tongue);
            c.draw_quad_bezier(
                (0.452, face_y + 0.078),
                (0.478, face_y + 0.105),
                (0.50, face_y + 0.070),
                0.010,
                outline,
            );
            c.draw_quad_bezier(
                (0.50, face_y + 0.070),
                (0.522, face_y + 0.105),
                (0.548, face_y + 0.078),
                0.010,
                outline,
            );
        }
        _ => {
            c.draw_quad_bezier(
                (0.452, face_y + 0.078),
                (0.478, face_y + 0.105),
                (0.50, face_y + 0.070),
                0.010,
                outline,
            );
            c.draw_quad_bezier(
                (0.50, face_y + 0.070),
                (0.522, face_y + 0.105),
                (0.548, face_y + 0.078),
                0.010,
                outline,
            );
        }
    }

    if state == PetState::Thinking {
        draw_thinking_props(&mut c, frame_idx);
    } else if state == PetState::Speaking {
        draw_speaking_sparkles(&mut c, frame_idx);
    }

    let img = c.into_image();
    if state == PetState::Ghost {
        apply_alpha_scale(&img, 0.62)
    } else {
        img
    }
}

// ----------------------------------------------------------------------------
// Skin 3: Pixel Slime (pastel mint-teal bouncy squishy slime)
// ----------------------------------------------------------------------------

fn render_pixel_slime(state: PetState, frame_idx: usize, render_size: u32) -> RgbaImage {
    let mut c = Canvas::new(render_size);
    let phase = (frame_idx as f32 / state_frame_count(state) as f32) * 2.0 * PI;

    let outline = Color::rgb(30, 82, 82);
    let top_mint = Color::rgb(142, 245, 224);
    let bot_teal = Color::rgb(72, 206, 186);
    let inner_glow = Color::rgba(220, 255, 248, 130);
    let cheek = Color::rgba(255, 146, 174, 180);
    let eye_col = Color::rgb(24, 56, 62);
    let sw = 0.023;

    if state == PetState::Ghost {
        c.fill_circle(0.50, 0.58, 0.39, Color::rgba(142, 245, 224, 62));
    }

    // Squish & bounce kinematics
    let (cy, rx, ry) = match state {
        PetState::Idle => {
            let sq = phase.sin() * 0.020;
            (0.62 + sq * 0.6, 0.31 + sq, 0.25 - sq)
        }
        PetState::Walking => {
            let hop = phase.sin().abs();
            (0.62 - hop * 0.09, 0.33 - hop * 0.04, 0.22 + hop * 0.05)
        }
        PetState::Sleeping => {
            let sq = phase.sin() * 0.012;
            (0.69 + sq * 0.4, 0.35 + sq, 0.19 - sq)
        }
        PetState::Dragged => {
            let wig = phase.sin() * 0.018;
            (0.56, 0.24 + wig, 0.31 - wig)
        }
        PetState::Falling => {
            let wig = phase.sin() * 0.015;
            (0.54, 0.26 - wig, 0.29 + wig)
        }
        PetState::Thinking => {
            let sq = phase.sin() * 0.014;
            (0.61 + sq * 0.4, 0.30 + sq, 0.25 - sq)
        }
        PetState::Speaking => {
            let hop = phase.sin().abs();
            (0.60 - hop * 0.05, 0.31 - hop * 0.02, 0.25 + hop * 0.03)
        }
        PetState::Ghost => {
            let fl = phase.sin() * 0.028;
            (0.58 + fl, 0.29, 0.25)
        }
    };

    if !matches!(
        state,
        PetState::Dragged | PetState::Falling | PetState::Ghost
    ) {
        c.fill_soft_shadow(0.50, 0.87, rx * 1.05, 0.055, 76);
    }

    // Cute bouncy crown droplet on top of slime
    let drop_y = cy - ry - 0.035;
    c.fill_outlined_ellipse(0.50, drop_y + 0.02, 0.065, 0.055, top_mint, top_mint, outline, 0.018);

    // Squishy mint-teal jelly body
    c.fill_slime_body(0.50, cy, rx, ry, top_mint, bot_teal, outline, sw);

    // Translucent jelly highlight & glossy shine droplet
    c.fill_ellipse(0.50, cy - ry * 0.22, rx * 0.72, ry * 0.46, inner_glow);
    c.fill_ellipse_rot(
        0.34,
        cy - ry * 0.45,
        0.065,
        0.032,
        -0.45,
        Color::rgba(255, 255, 255, 225),
    );
    c.fill_circle(0.28, cy - ry * 0.16, 0.018, Color::rgba(255, 255, 255, 210));

    // Cute jelly bubbles floating beside slime when happy/walking
    if matches!(state, PetState::Walking | PetState::Speaking) {
        let b_y = 0.42 + phase.sin() * 0.03;
        c.fill_circle(0.18, b_y, 0.032, outline);
        c.fill_circle(0.18, b_y, 0.020, top_mint);
        c.fill_circle(0.174, b_y - 0.007, 0.007, Color::rgb(255, 255, 255));
    }

    // Face features
    let face_y = cy + 0.01;
    draw_cute_eyes(&mut c, 0.39, 0.61, face_y, 0.043, eye_col, state, frame_idx);
    c.fill_ellipse(0.30, face_y + 0.055, 0.048, 0.026, cheek);
    c.fill_ellipse(0.70, face_y + 0.055, 0.048, 0.026, cheek);

    match state {
        PetState::Dragged | PetState::Falling => {
            c.fill_circle(0.50, face_y + 0.072, 0.028, eye_col);
            c.fill_circle(0.50, face_y + 0.072, 0.016, Color::rgb(255, 138, 168));
        }
        PetState::Sleeping => {
            // Peaceful tiny smile
            c.draw_quad_bezier(
                (0.47, face_y + 0.060),
                (0.50, face_y + 0.082),
                (0.53, face_y + 0.060),
                0.010,
                eye_col,
            );
            draw_floating_zzz(&mut c, frame_idx);
        }
        PetState::Speaking => {
            c.fill_ellipse(0.50, face_y + 0.072, 0.036, 0.026, eye_col);
            c.fill_ellipse(0.50, face_y + 0.076, 0.024, 0.016, Color::rgb(255, 138, 168));
            draw_speaking_sparkles(&mut c, frame_idx);
        }
        _ => {
            c.draw_quad_bezier(
                (0.455, face_y + 0.055),
                (0.50, face_y + 0.095),
                (0.545, face_y + 0.055),
                0.012,
                eye_col,
            );
            if state == PetState::Thinking {
                draw_thinking_props(&mut c, frame_idx);
            }
        }
    }

    let img = c.into_image();
    if state == PetState::Ghost {
        apply_alpha_scale(&img, 0.62)
    } else {
        img
    }
}

// ----------------------------------------------------------------------------
// Dedicated High-Contrast 32x32 Tray Cat Icon
// ----------------------------------------------------------------------------

fn render_tray_cat_icon(render_size: u32) -> RgbaImage {
    let mut c = Canvas::new(render_size);
    let outline = Color::rgb(54, 36, 46);
    let cream = Color::rgb(255, 250, 240);
    let peach = Color::rgb(248, 232, 212);
    let pink = Color::rgb(255, 164, 192);
    let eye = Color::rgb(46, 30, 38);

    // Soft violet badge circle backdrop for legibility on any taskbar
    c.fill_circle(0.50, 0.50, 0.47, Color::rgb(124, 92, 238));
    c.fill_circle(0.50, 0.50, 0.42, Color::rgb(154, 126, 250));

    // Cute cat ears + round mochi face
    draw_cat_ear(&mut c, (0.28, 0.16), (0.20, 0.42), (0.43, 0.30), outline, cream, pink);
    draw_cat_ear(&mut c, (0.72, 0.16), (0.57, 0.30), (0.80, 0.42), outline, cream, pink);
    c.fill_outlined_ellipse(0.50, 0.56, 0.33, 0.28, cream, peach, outline, 0.032);

    // Eyes, cheeks, nose
    c.fill_circle(0.37, 0.54, 0.056, eye);
    c.fill_circle(0.63, 0.54, 0.056, eye);
    c.fill_circle(0.352, 0.520, 0.022, Color::rgb(255, 255, 255));
    c.fill_circle(0.612, 0.520, 0.022, Color::rgb(255, 255, 255));
    c.fill_ellipse(0.28, 0.62, 0.062, 0.035, Color::rgba(255, 134, 164, 195));
    c.fill_ellipse(0.72, 0.62, 0.062, 0.035, Color::rgba(255, 134, 164, 195));
    c.fill_ellipse(0.50, 0.61, 0.030, 0.020, Color::rgb(255, 114, 148));
    c.into_image()
}

// ----------------------------------------------------------------------------
// Embedded WLOP Starry Portrait Circular Medallion Renderer
// ----------------------------------------------------------------------------

fn generate_wlop_skin(skin_name: &str, size: u32) -> HashMap<PetState, Vec<RgbaImage>> {
    let bytes = WLOP_AVATARS
        .iter()
        .find(|(id, _, _)| *id == skin_name)
        .map(|(_, _, b)| *b)
        .unwrap_or(WLOP_AVATARS[0].2);

    // Leave subtle outer room (radius 0.455) inside the quad so animated 60fps halos sit flush.
    let active_img = render_circular_wlop_avatar(bytes, size, 0.455, PetState::Idle);
    let sleep_img = render_circular_wlop_avatar(bytes, size, 0.455, PetState::Sleeping);
    let ghost_img = apply_alpha_scale(&active_img, 0.58);

    let mut map = HashMap::with_capacity(PetState::all().len());
    for &state in PetState::all() {
        let base = match state {
            PetState::Sleeping => &sleep_img,
            PetState::Ghost => &ghost_img,
            _ => &active_img,
        };
        // Two crisp frames keep frame_count >= 2 while live 60fps GPU halos animate smoothly.
        map.insert(state, vec![base.clone(), base.clone()]);
    }
    map
}

fn render_circular_wlop_avatar(
    jpeg_bytes: &[u8],
    target_size: u32,
    radius_frac: f32,
    state: PetState,
) -> RgbaImage {
    let hi = (target_size * 2).max(128);
    let mut img = match image::load_from_memory(jpeg_bytes) {
        Ok(decoded) => decoded
            .resize_exact(hi, hi, FilterType::Lanczos3)
            .to_rgba8(),
        Err(_) => RgbaImage::from_pixel(hi, hi, Rgba([32, 46, 82, 255])),
    };

    let center = hi as f32 * 0.5;
    let radius = hi as f32 * radius_frac.clamp(0.30, 0.49);
    let rim_width = (hi as f32 * 0.022).max(1.8);
    let is_sleeping = state == PetState::Sleeping;

    for y in 0..hi {
        let dy = (y as f32 + 0.5) - center;
        let norm_y = dy / radius;
        for x in 0..hi {
            let dx = (x as f32 + 0.5) - center;
            let dist = (dx * dx + dy * dy).sqrt() - radius;
            let cov = smooth_edge(-dist);
            let px = img.get_pixel_mut(x, y);
            if cov <= 0.001 {
                *px = Rgba([0, 0, 0, 0]);
                continue;
            }

            let mut r = px[0] as f32;
            let mut g = px[1] as f32;
            let mut b = px[2] as f32;

            // Subtle serene midnight tint when sleeping
            if is_sleeping {
                r = r * 0.72 + 18.0 * 0.28;
                g = g * 0.74 + 28.0 * 0.26;
                b = b * 0.80 + 56.0 * 0.20;
            }

            // Soft glassy inner rim highlight so the circular portrait pops on dark & light desktops
            let inner_edge = -dist;
            if inner_edge < rim_width {
                let rim_t = (1.0 - (inner_edge / rim_width).clamp(0.0, 1.0)).powf(1.3);
                // Top-left picks up delicate starlight gold-silver; bottom-right cool sapphire
                let warm = ((-norm_y - (dx / radius) * 0.4) * 0.5 + 0.5).clamp(0.0, 1.0);
                let rim_r = 128.0 + 122.0 * warm;
                let rim_g = 172.0 + 62.0 * warm;
                let rim_b = 255.0 - 45.0 * warm;
                let blend = rim_t * 0.52;
                r = r * (1.0 - blend) + rim_r * blend;
                g = g * (1.0 - blend) + rim_g * blend;
                b = b * (1.0 - blend) + rim_b * blend;
            }

            px[0] = r.clamp(0.0, 255.0).round() as u8;
            px[1] = g.clamp(0.0, 255.0).round() as u8;
            px[2] = b.clamp(0.0, 255.0).round() as u8;
            px[3] = (cov * 255.0).clamp(0.0, 255.0).round() as u8;
        }
    }

    downsample_rgba_clean(&img, target_size, target_size)
}
