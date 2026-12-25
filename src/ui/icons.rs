//! Razor-sharp geometric vector icon painter (`PiliIcon`) and Sakura Atelier blossom charm
//! rendered directly via `egui::Painter` (Lucide / SF-Symbols optical proportions, zero tofu,
//! zero raster blur at any DPI).

use std::f32::consts::{PI, TAU};

use egui::epaint::{Mesh, PathShape, Vertex, WHITE_UV};
use egui::{Color32, CornerRadius, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, Vec2};

/// Flagship geometric icon set shared across floating pet dock, translation popovers,
/// quick lookup spotlight, live subtitle bar, and settings studio.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PiliIcon {
    Crop,
    Search,
    Clipboard,
    Waveform,
    Gear,
    Copy,
    Speaker,
    Pin,
    PinFilled,
    Star,
    StarFilled,
    Heart,
    HeartFilled,
    Close,
    Swap,
    Sparkles,
    Pause,
    Play,
    Sliders,
    Languages,
    UserAvatar,
    Keyboard,
    Plus,
    Check,
    SakuraFlower,
    BrandCube,
    History,
    Eye,
    EyeOff,
    Trash,
    Layers,
}

/// Helper converting normalized icon coordinates `[-0.5, +0.5]` to screen coordinates.
#[inline]
fn pt(center: Pos2, size: f32, u: f32, v: f32) -> Pos2 {
    Pos2::new(center.x + u * size, center.y + v * size)
}

/// Paints an open polyline smoothly with crisp round endcaps (safe for opaque & translucent).
fn paint_polyline(painter: &Painter, points: Vec<Pos2>, stroke: Stroke) {
    if points.len() < 2 {
        return;
    }
    let first = points[0];
    let last = *points.last().unwrap_or(&first);
    painter.add(Shape::Path(PathShape::line(points, stroke)));
    // Soft round endcaps on opaque/near-opaque strokes for SF-Symbols finish.
    if stroke.color.a() >= 210 {
        let cap_r = stroke.width * 0.48;
        painter.circle_filled(first, cap_r, stroke.color);
        painter.circle_filled(last, cap_r, stroke.color);
    }
}

/// Paints a single round-capped segment.
fn paint_segment(painter: &Painter, a: Pos2, b: Pos2, stroke: Stroke) {
    painter.line_segment([a, b], stroke);
    if stroke.color.a() >= 210 {
        let cap_r = stroke.width * 0.46;
        painter.circle_filled(a, cap_r, stroke.color);
        painter.circle_filled(b, cap_r, stroke.color);
    }
}

/// Paints a circular arc from `start_rad` to `end_rad` (standard screen coords: 0 = right, +PI/2 = down).
fn paint_arc(
    painter: &Painter,
    arc_center: Pos2,
    radius: f32,
    start_rad: f32,
    end_rad: f32,
    steps: usize,
    stroke: Stroke,
) {
    let n = steps.max(4);
    let mut pts = Vec::with_capacity(n + 1);
    for i in 0..=n {
        let t = i as f32 / n as f32;
        let a = start_rad + (end_rad - start_rad) * t;
        pts.push(Pos2::new(
            arc_center.x + radius * a.cos(),
            arc_center.y + radius * a.sin(),
        ));
    }
    paint_polyline(painter, pts, stroke);
}

/// Builds a star-shaped filled `Mesh` fan from `origin` to every consecutive pair of `ring` vertices.
/// Works cleanly for concave star-shaped silhouettes (stars, hearts, sakura petals).
fn fan_fill_mesh(origin: Pos2, ring: &[Pos2], origin_color: Color32, edge_color: Color32) -> Shape {
    if ring.len() < 3 {
        return Shape::Noop;
    }
    let mut mesh = Mesh::default();
    mesh.vertices.reserve(ring.len() + 1);
    mesh.vertices.push(Vertex {
        pos: origin,
        uv: WHITE_UV,
        color: origin_color,
    });
    for &p in ring {
        mesh.vertices.push(Vertex {
            pos: p,
            uv: WHITE_UV,
            color: edge_color,
        });
    }
    let count = ring.len() as u32;
    for i in 0..count {
        let a = 1 + i;
        let b = 1 + ((i + 1) % count);
        mesh.add_triangle(0, a, b);
    }
    Shape::mesh(mesh)
}

/// Computes a smooth, non-cusp 18-point symmetric heart contour around `center`
/// (~85° top cleft and ~105° bottom tip so `PathShape::closed_line` never shoots miter spikes).
fn heart_points(center: Pos2, size: f32) -> Vec<Pos2> {
    const CONTOUR: [(f32, f32); 18] = [
        (0.00, -0.19),  // top cleft (~85° opening)
        (0.11, -0.31),  // right lobe rise
        (0.22, -0.37),  // right lobe crown
        (0.33, -0.35),  // right lobe outer top
        (0.41, -0.25),  // right shoulder
        (0.42, -0.11),  // right widest
        (0.37, 0.03),   // right mid-lower
        (0.26, 0.17),   // right taper
        (0.13, 0.29),   // right lower taper
        (0.00, 0.39),   // bottom V-tip (~105° opening)
        (-0.13, 0.29),  // left lower taper
        (-0.26, 0.17),  // left taper
        (-0.37, 0.03),  // left mid-lower
        (-0.42, -0.11), // left widest
        (-0.41, -0.25), // left shoulder
        (-0.33, -0.35), // left lobe outer top
        (-0.22, -0.37), // left lobe crown
        (-0.11, -0.31), // left lobe rise
    ];
    CONTOUR
        .iter()
        .map(|&(u, v)| pt(center, size, u, v))
        .collect()
}

/// Computes a crisp 10-vertex 5-point star around `center`.
fn star_points(center: Pos2, size: f32) -> Vec<Pos2> {
    let outer = 0.42 * size;
    let inner = 0.185 * size;
    let mut pts = Vec::with_capacity(10);
    for i in 0..10 {
        let angle = -PI * 0.5 + (i as f32) * (PI / 5.0);
        let r = if i % 2 == 0 { outer } else { inner };
        pts.push(Pos2::new(
            center.x + r * angle.cos(),
            center.y + r * angle.sin() + size * 0.02,
        ));
    }
    pts
}

/// Computes a single notched cherry-blossom petal contour radiating along `angle`.
fn sakura_petal_points(center: Pos2, radius: f32, angle: f32) -> Vec<Pos2> {
    let cos_a = angle.cos();
    let sin_a = angle.sin();
    let local = |along: f32, across: f32| -> Pos2 {
        let lx = along * radius;
        let ly = across * radius;
        Pos2::new(
            center.x + lx * cos_a - ly * sin_a,
            center.y + lx * sin_a + ly * cos_a,
        )
    };
    // Smooth teardrop cherry-blossom silhouette with a delicate V-notch at the tip
    vec![
        local(0.06, 0.0),
        local(0.24, -0.17),
        local(0.48, -0.31),
        local(0.73, -0.33),
        local(0.92, -0.22),
        local(0.99, -0.09),
        local(0.84, 0.0), // Cute sakura tip V-notch
        local(0.99, 0.09),
        local(0.92, 0.22),
        local(0.73, 0.33),
        local(0.48, 0.31),
        local(0.24, 0.17),
    ]
}

/// Scales an existing color's alpha channel cleanly without premultiplied overflow.
#[inline]
fn with_alpha(c: Color32, alpha_mul: f32) -> Color32 {
    let [r, g, b, a] = c.to_srgba_unmultiplied();
    let na = ((a as f32) * alpha_mul.clamp(0.0, 1.0)).round() as u8;
    Color32::from_rgba_unmultiplied(r, g, b, na)
}

/// Paints any `PiliIcon` centered at `center` within a `size × size` optical bounding box.
pub fn paint_icon(painter: &Painter, center: Pos2, size: f32, icon: PiliIcon, color: Color32) {
    if size <= 1.0 || color.a() == 0 {
        return;
    }
    let sw = (size * 0.092).clamp(1.35, 1.85);
    let stroke = Stroke::new(sw, color);
    let p = |u: f32, v: f32| pt(center, size, u, v);

    match icon {
        PiliIcon::Crop => {
            // Left vertical + bottom horizontal L-bracket
            paint_polyline(
                painter,
                vec![p(-0.22, -0.42), p(-0.22, 0.22), p(0.42, 0.22)],
                stroke,
            );
            // Top horizontal + right vertical L-bracket (subtle crisp over-pass gap)
            paint_segment(painter, p(-0.42, -0.22), p(-0.32, -0.22), stroke);
            paint_polyline(
                painter,
                vec![p(-0.11, -0.22), p(0.22, -0.22), p(0.22, 0.11)],
                stroke,
            );
            paint_segment(painter, p(0.22, 0.32), p(0.22, 0.42), stroke);
        }

        PiliIcon::Search => {
            let lens_c = p(-0.07, -0.07);
            let r = size * 0.285;
            painter.circle_stroke(lens_c, r, stroke);
            let d = r * 0.72;
            paint_segment(
                painter,
                Pos2::new(lens_c.x + d, lens_c.y + d),
                p(0.39, 0.39),
                stroke,
            );
        }

        PiliIcon::Clipboard => {
            // Top clip pill
            let clip_rect = Rect::from_min_max(p(-0.145, -0.42), p(0.145, -0.22));
            painter.rect_stroke(
                clip_rect,
                CornerRadius::same((size * 0.06).round() as u8),
                stroke,
                StrokeKind::Middle,
            );
            // Open-top clipboard body so clip integrates seamlessly
            let cr = 0.08_f32;
            paint_polyline(
                painter,
                vec![
                    p(-0.16, -0.32),
                    p(-0.30 + cr, -0.32),
                    p(-0.30, -0.32 + cr),
                    p(-0.30, 0.42 - cr),
                    p(-0.30 + cr, 0.42),
                    p(0.30 - cr, 0.42),
                    p(0.30, 0.42 - cr),
                    p(0.30, -0.32 + cr),
                    p(0.30 - cr, -0.32),
                    p(0.16, -0.32),
                ],
                stroke,
            );
            // Subtle inner document lines
            let inner_s = Stroke::new((sw * 0.88).max(1.2), with_alpha(color, 0.85));
            paint_segment(painter, p(-0.14, 0.02), p(0.14, 0.02), inner_s);
            paint_segment(painter, p(-0.14, 0.20), p(0.08, 0.20), inner_s);
        }

        PiliIcon::Waveform => {
            let bars: [(f32, f32); 5] = [
                (-0.34, 0.11),
                (-0.17, 0.25),
                (0.0, 0.39),
                (0.17, 0.25),
                (0.34, 0.11),
            ];
            let bar_w = sw.clamp(1.4, 2.0);
            let cr = CornerRadius::same((bar_w * 0.5).ceil() as u8);
            for (ux, half_h) in bars {
                let cx = center.x + ux * size;
                let hh = half_h * size;
                let rect = Rect::from_center_size(Pos2::new(cx, center.y), Vec2::new(bar_w, hh * 2.0));
                painter.rect_filled(rect, cr, color);
            }
        }

        PiliIcon::Gear => {
            painter.circle_stroke(center, size * 0.145, stroke);
            let teeth = 8usize;
            let r_in = size * 0.275;
            let r_out = size * 0.41;
            let mut pts = Vec::with_capacity(teeth * 4);
            for i in 0..teeth {
                let base = (i as f32 / teeth as f32) * TAU;
                let step = TAU / teeth as f32;
                let samples = [
                    (base + step * 0.08, r_in),
                    (base + step * 0.22, r_out),
                    (base + step * 0.44, r_out),
                    (base + step * 0.58, r_in),
                ];
                for (ang, r) in samples {
                    pts.push(Pos2::new(center.x + r * ang.cos(), center.y + r * ang.sin()));
                }
            }
            painter.add(Shape::Path(PathShape::closed_line(pts, stroke)));
        }

        PiliIcon::Copy => {
            // Front rounded square (bottom-right)
            let front = Rect::from_min_max(p(-0.11, -0.11), p(0.38, 0.38));
            painter.rect_stroke(
                front,
                CornerRadius::same((size * 0.09).round() as u8),
                stroke,
                StrokeKind::Middle,
            );
            // Back square L-silhouette (top-left)
            let cr = 0.08_f32;
            paint_polyline(
                painter,
                vec![
                    p(-0.20, 0.14),
                    p(-0.36 + cr, 0.14),
                    p(-0.36, 0.14 - cr),
                    p(-0.36, -0.36 + cr),
                    p(-0.36 + cr, -0.36),
                    p(0.14 - cr, -0.36),
                    p(0.14, -0.36 + cr),
                    p(0.14, -0.20),
                ],
                stroke,
            );
        }

        PiliIcon::Speaker => {
            let body = vec![
                p(-0.40, -0.12),
                p(-0.21, -0.12),
                p(-0.02, -0.31),
                p(-0.02, 0.31),
                p(-0.21, 0.12),
                p(-0.40, 0.12),
            ];
            painter.add(Shape::Path(PathShape::closed_line(body, stroke)));
            let wave_origin = p(-0.02, 0.0);
            paint_arc(painter, wave_origin, size * 0.21, -0.74, 0.74, 10, stroke);
            paint_arc(painter, wave_origin, size * 0.37, -0.82, 0.82, 12, stroke);
        }

        PiliIcon::Pin | PiliIcon::PinFilled => {
            let filled = matches!(icon, PiliIcon::PinFilled);
            // Crisp 45-degree diagonal pushpin (matches Concept C & Lucide `pin`)
            let head = vec![
                p(0.05, -0.39),
                p(0.39, -0.05),
                p(0.28, 0.04),
                p(0.13, -0.01),
                p(0.04, 0.11),
                p(0.13, 0.22),
                p(0.03, 0.31),
                p(-0.31, -0.03),
                p(-0.22, -0.13),
                p(-0.11, -0.04),
                p(0.01, -0.13),
                p(-0.04, -0.28),
            ];
            if filled {
                let centroid = p(0.04, -0.04);
                painter.add(fan_fill_mesh(centroid, &head, color, color));
            }
            painter.add(Shape::Path(PathShape::closed_line(head, stroke)));
            // Pin needle pointing down-left
            paint_segment(painter, p(-0.14, 0.14), p(-0.40, 0.40), stroke);
        }

        PiliIcon::Star | PiliIcon::StarFilled => {
            let pts = star_points(center, size);
            if matches!(icon, PiliIcon::StarFilled) {
                let origin = Pos2::new(center.x, center.y + size * 0.02);
                painter.add(fan_fill_mesh(origin, &pts, color, color));
            }
            painter.add(Shape::Path(PathShape::closed_line(pts, stroke)));
        }

        PiliIcon::Heart | PiliIcon::HeartFilled => {
            let pts = heart_points(center, size);
            if matches!(icon, PiliIcon::HeartFilled) {
                let origin = p(0.0, 0.02);
                painter.add(fan_fill_mesh(origin, &pts, color, color));
            }
            painter.add(Shape::Path(PathShape::closed_line(pts, stroke)));
        }

        PiliIcon::Close => {
            paint_segment(painter, p(-0.29, -0.29), p(0.29, 0.29), stroke);
            paint_segment(painter, p(0.29, -0.29), p(-0.29, 0.29), stroke);
        }

        PiliIcon::Swap => {
            // Top right-pointing arrow
            paint_segment(painter, p(-0.36, -0.15), p(0.35, -0.15), stroke);
            paint_polyline(
                painter,
                vec![p(0.18, -0.32), p(0.36, -0.15), p(0.18, 0.02)],
                stroke,
            );
            // Bottom left-pointing arrow
            paint_segment(painter, p(0.36, 0.17), p(-0.35, 0.17), stroke);
            paint_polyline(
                painter,
                vec![p(-0.18, 0.00), p(-0.36, 0.17), p(-0.18, 0.34)],
                stroke,
            );
        }

        PiliIcon::Sparkles => {
            // Main 4-point star centered slightly bottom-left
            let main_c = p(-0.07, 0.05);
            let outer = size * 0.35;
            let waist = size * 0.095;
            let main_pts = vec![
                Pos2::new(main_c.x, main_c.y - outer),
                Pos2::new(main_c.x + waist, main_c.y - waist),
                Pos2::new(main_c.x + outer, main_c.y),
                Pos2::new(main_c.x + waist, main_c.y + waist),
                Pos2::new(main_c.x, main_c.y + outer),
                Pos2::new(main_c.x - waist, main_c.y + waist),
                Pos2::new(main_c.x - outer, main_c.y),
                Pos2::new(main_c.x - waist, main_c.y - waist),
            ];
            painter.add(fan_fill_mesh(main_c, &main_pts, color, color));
            // Satellite mini sparkle at top-right
            let sat_c = p(0.29, -0.27);
            let s_out = size * 0.145;
            let s_in = size * 0.042;
            let sat_pts = vec![
                Pos2::new(sat_c.x, sat_c.y - s_out),
                Pos2::new(sat_c.x + s_in, sat_c.y - s_in),
                Pos2::new(sat_c.x + s_out, sat_c.y),
                Pos2::new(sat_c.x + s_in, sat_c.y + s_in),
                Pos2::new(sat_c.x, sat_c.y + s_out),
                Pos2::new(sat_c.x - s_in, sat_c.y + s_in),
                Pos2::new(sat_c.x - s_out, sat_c.y),
                Pos2::new(sat_c.x - s_in, sat_c.y - s_in),
            ];
            painter.add(fan_fill_mesh(sat_c, &sat_pts, color, color));
        }

        PiliIcon::Pause => {
            let bw = (size * 0.14).clamp(2.0, 3.2);
            let bh = size * 0.62;
            let cr = CornerRadius::same((bw * 0.45).round() as u8);
            painter.rect_filled(Rect::from_center_size(p(-0.16, 0.0), Vec2::new(bw, bh)), cr, color);
            painter.rect_filled(Rect::from_center_size(p(0.16, 0.0), Vec2::new(bw, bh)), cr, color);
        }

        PiliIcon::Play => {
            let tri = vec![p(-0.22, -0.34), p(0.35, 0.0), p(-0.22, 0.34)];
            painter.add(Shape::convex_polygon(tri, color, stroke));
        }

        PiliIcon::Sliders => {
            let rows: [(f32, f32); 3] = [(-0.27, -0.11), (0.0, 0.16), (0.27, -0.05)];
            let knob_r = size * 0.085;
            for (uy, knob_x) in rows {
                let left_end = knob_x - 0.11;
                let right_start = knob_x + 0.11;
                if left_end > -0.40 {
                    paint_segment(painter, p(-0.40, uy), p(left_end, uy), stroke);
                }
                if right_start < 0.40 {
                    paint_segment(painter, p(right_start, uy), p(0.40, uy), stroke);
                }
                painter.circle_stroke(p(knob_x, uy), knob_r, stroke);
            }
        }

        PiliIcon::Languages => {
            // Left top glyph (`文` minimalist Lucide geometry)
            paint_segment(painter, p(-0.40, -0.22), p(-0.02, -0.22), stroke);
            paint_segment(painter, p(-0.21, -0.36), p(-0.21, -0.22), stroke);
            paint_polyline(
                painter,
                vec![p(-0.10, -0.22), p(-0.18, -0.02), p(-0.36, 0.12)],
                stroke,
            );
            paint_polyline(
                painter,
                vec![p(-0.31, -0.10), p(-0.18, 0.04), p(-0.04, 0.12)],
                stroke,
            );
            // Bottom-right crisp `A`
            paint_polyline(
                painter,
                vec![p(0.04, 0.38), p(0.22, -0.06), p(0.40, 0.38)],
                stroke,
            );
            paint_segment(painter, p(0.10, 0.24), p(0.34, 0.24), stroke);
        }

        PiliIcon::UserAvatar => {
            painter.circle_stroke(center, size * 0.42, stroke);
            painter.circle_stroke(p(0.0, -0.12), size * 0.145, stroke);
            // Smooth shoulders curve clipped naturally inside outer ring
            paint_arc(
                painter,
                p(0.0, 0.44),
                size * 0.30,
                -PI * 0.80,
                -PI * 0.20,
                12,
                stroke,
            );
        }

        PiliIcon::Keyboard => {
            let body = Rect::from_min_max(p(-0.42, -0.27), p(0.42, 0.27));
            painter.rect_stroke(
                body,
                CornerRadius::same((size * 0.09).round() as u8),
                stroke,
                StrokeKind::Middle,
            );
            let dot_r = (size * 0.036).max(0.85);
            for ux in [-0.24, -0.08, 0.08, 0.24] {
                painter.circle_filled(p(ux, -0.10), dot_r, color);
            }
            for ux in [-0.18, 0.0, 0.18] {
                painter.circle_filled(p(ux, 0.02), dot_r, color);
            }
            let space_s = Stroke::new((sw * 0.85).max(1.2), color);
            paint_segment(painter, p(-0.18, 0.14), p(0.18, 0.14), space_s);
        }

        PiliIcon::Plus => {
            paint_segment(painter, p(-0.33, 0.0), p(0.33, 0.0), stroke);
            paint_segment(painter, p(0.0, -0.33), p(0.0, 0.33), stroke);
        }

        PiliIcon::Check => {
            paint_polyline(
                painter,
                vec![p(-0.31, 0.02), p(-0.08, 0.25), p(0.35, -0.25)],
                Stroke::new((sw * 1.08).clamp(1.5, 2.2), color),
            );
        }

        PiliIcon::SakuraFlower => {
            let r = size * 0.46;
            let inner = with_alpha(color, 0.95);
            let outer = with_alpha(color, 0.72);
            for i in 0..5 {
                let ang = -PI * 0.5 + (i as f32) * (TAU / 5.0);
                let petal = sakura_petal_points(center, r, ang);
                painter.add(fan_fill_mesh(center, &petal, inner, outer));
            }
            painter.circle_filled(
                center,
                size * 0.095,
                Color32::from_rgba_unmultiplied(255, 248, 246, color.a()),
            );
        }

        PiliIcon::BrandCube => {
            // Sleek isometric hexagon cube badge (matches Concept A header emblem)
            let top = p(0.0, -0.42);
            let tr = p(0.37, -0.21);
            let br = p(0.37, 0.21);
            let bot = p(0.0, 0.42);
            let bl = p(-0.37, 0.21);
            let tl = p(-0.37, -0.21);

            // Subtle faceted top-face fill for crisp isometric depth
            painter.add(Shape::convex_polygon(
                vec![top, tr, center, tl],
                with_alpha(color, 0.22),
                Stroke::NONE,
            ));
            painter.add(Shape::convex_polygon(
                vec![center, tr, br, bot],
                with_alpha(color, 0.11),
                Stroke::NONE,
            ));
            // Outer hexagon contour
            painter.add(Shape::Path(PathShape::closed_line(
                vec![top, tr, br, bot, bl, tl],
                stroke,
            )));
            // Inner isometric Y-edges
            paint_segment(painter, tl, center, stroke);
            paint_segment(painter, tr, center, stroke);
            paint_segment(painter, center, bot, stroke);
        }

        PiliIcon::History => {
            // 285-degree clockwise circular arrow
            paint_arc(
                painter,
                center,
                size * 0.37,
                -PI * 0.78,
                PI * 0.80,
                20,
                stroke,
            );
            // Counter-clockwise arrowhead at top-left
            let tip = Pos2::new(
                center.x + size * 0.37 * (-PI * 0.78).cos(),
                center.y + size * 0.37 * (-PI * 0.78).sin(),
            );
            paint_polyline(
                painter,
                vec![
                    Pos2::new(tip.x - size * 0.03, tip.y - size * 0.16),
                    tip,
                    Pos2::new(tip.x + size * 0.16, tip.y - size * 0.03),
                ],
                stroke,
            );
            // Clock hands inside
            paint_polyline(painter, vec![p(0.0, -0.17), center, p(0.14, 0.09)], stroke);
        }

        PiliIcon::Eye | PiliIcon::EyeOff => {
            let steps = 12usize;
            let mut top_arc = Vec::with_capacity(steps + 1);
            let mut bot_arc = Vec::with_capacity(steps + 1);
            for i in 0..=steps {
                let t = i as f32 / steps as f32;
                let u = -0.42 + 0.84 * t;
                let arch = (t * PI).sin() * 0.25;
                top_arc.push(p(u, -arch));
                bot_arc.push(p(u, arch));
            }
            paint_polyline(painter, top_arc, stroke);
            paint_polyline(painter, bot_arc, stroke);
            painter.circle_stroke(center, size * 0.125, stroke);
            if matches!(icon, PiliIcon::EyeOff) {
                paint_segment(painter, p(-0.36, -0.36), p(0.36, 0.36), stroke);
            }
        }

        PiliIcon::Trash => {
            // Lid bar & top handle
            paint_segment(painter, p(-0.34, -0.22), p(0.34, -0.22), stroke);
            paint_polyline(
                painter,
                vec![
                    p(-0.13, -0.22),
                    p(-0.13, -0.36),
                    p(0.13, -0.36),
                    p(0.13, -0.22),
                ],
                stroke,
            );
            // Bin body
            paint_polyline(
                painter,
                vec![
                    p(-0.26, -0.22),
                    p(-0.21, 0.38),
                    p(0.21, 0.38),
                    p(0.26, -0.22),
                ],
                stroke,
            );
            // Vertical inner ribs
            let rib = Stroke::new((sw * 0.85).max(1.2), color);
            paint_segment(painter, p(-0.08, -0.05), p(-0.07, 0.22), rib);
            paint_segment(painter, p(0.08, -0.05), p(0.07, 0.22), rib);
        }

        PiliIcon::Layers => {
            // Top isometric diamond
            painter.add(Shape::Path(PathShape::closed_line(
                vec![p(0.0, -0.38), p(0.39, -0.17), p(0.0, 0.04), p(-0.39, -0.17)],
                stroke,
            )));
            // Middle layer chevron
            paint_polyline(
                painter,
                vec![p(-0.39, 0.03), p(0.0, 0.24), p(0.39, 0.03)],
                stroke,
            );
            // Bottom layer chevron
            paint_polyline(
                painter,
                vec![p(-0.39, 0.19), p(0.0, 0.40), p(0.39, 0.19)],
                stroke,
            );
        }
    }
}

/// Paints the adorable layered 5-petal **Sakura Atelier** blossom charm for the avatar rim
/// (matches `concept_c_pet_and_snip_popover.png`):
/// - Soft rose-cocoa drop shadow underneath
/// - 5 notched cherry-blossom petals with smooth radial blush-to-pearl gradient mesh
/// - Delicate sakura-rose contour & inner stamen core
pub fn draw_sakura_charm(painter: &Painter, center: Pos2, radius: f32, alpha: f32) {
    let a = alpha.clamp(0.0, 1.0);
    if radius <= 1.5 || a <= 0.01 {
        return;
    }

    // 1. Soft 2-layer ambient rose-cocoa shadow
    let shadow_c = Pos2::new(center.x, center.y + radius * 0.14);
    painter.circle_filled(
        shadow_c,
        radius * 0.92,
        Color32::from_rgba_unmultiplied(78, 38, 52, (28.0 * a).round() as u8),
    );
    painter.circle_filled(
        Pos2::new(center.x, center.y + radius * 0.07),
        radius * 0.78,
        Color32::from_rgba_unmultiplied(78, 38, 52, (38.0 * a).round() as u8),
    );

    // 2. Five cherry-blossom petals with silky inner-rose to outer-blush gradient
    let inner_rose = Color32::from_rgba_unmultiplied(235, 138, 160, (252.0 * a).round() as u8);
    let outer_blush = Color32::from_rgba_unmultiplied(253, 224, 230, (255.0 * a).round() as u8);
    let petal_rim = Stroke::new(
        (radius * 0.075).clamp(0.65, 1.15),
        Color32::from_rgba_unmultiplied(214, 120, 144, (190.0 * a).round() as u8),
    );

    let rot_offset = -PI * 0.5 + 0.14;
    for i in 0..5 {
        let ang = rot_offset + (i as f32) * (TAU / 5.0);
        let petal = sakura_petal_points(center, radius, ang);
        painter.add(fan_fill_mesh(center, &petal, inner_rose, outer_blush));
        painter.add(Shape::Path(PathShape::closed_line(petal, petal_rim)));
    }

    // 3. Delicate pink-rose inner star glow & crisp stamen dots
    painter.circle_filled(
        center,
        radius * 0.24,
        Color32::from_rgba_unmultiplied(226, 118, 145, (235.0 * a).round() as u8),
    );

    let stamen_stroke = Stroke::new(
        (radius * 0.06).clamp(0.55, 0.95),
        Color32::from_rgba_unmultiplied(255, 240, 242, (220.0 * a).round() as u8),
    );
    let anther_col = Color32::from_rgba_unmultiplied(255, 247, 234, (248.0 * a).round() as u8);
    for i in 0..5 {
        let ang = rot_offset + (i as f32) * (TAU / 5.0);
        let tip = Pos2::new(
            center.x + radius * 0.34 * ang.cos(),
            center.y + radius * 0.34 * ang.sin(),
        );
        painter.line_segment([center, tip], stamen_stroke);
        painter.circle_filled(tip, (radius * 0.065).clamp(0.75, 1.4), anther_col);
    }

    // 4. Luminous creamy pearl center
    painter.circle_filled(
        center,
        radius * 0.13,
        Color32::from_rgba_unmultiplied(255, 250, 248, (255.0 * a).round() as u8),
    );
}
