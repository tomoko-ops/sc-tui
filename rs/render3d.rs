use image::{DynamicImage, RgbImage, imageops::FilterType};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Color;

use crate::models::{Axis3D, QualityMode};

/// Pre-filtered multi-resolution cover texture ready for high-speed 3D software rendering.
#[derive(Clone)]
pub struct CoverTexture {
    /// High-resolution crisp square texture (384x384, micro-sharpened for terminal subpixel clarity)
    hi: RgbImage,
    /// Medium mip level (192x192) for anti-aliased rendering on smaller panels
    mid: RgbImage,
    /// Average edge color used for the physical 3D sleeve thickness
    edge_color: [f32; 3],
}

impl CoverTexture {
    /// Build a crisp square texture with Lanczos3 mip levels and gentle micro-sharpening.
    pub fn from_dynamic(img: &DynamicImage) -> Self {
        let w = img.width();
        let h = img.height();
        let side = w.min(h).max(1);
        let x0 = (w.saturating_sub(side)) / 2;
        let y0 = (h.saturating_sub(side)) / 2;
        let cropped = img.crop_imm(x0, y0, side, side);

        let hi_raw = cropped
            .resize_exact(384, 384, FilterType::Lanczos3)
            .to_rgb8();
        let hi = micro_sharpen(&hi_raw, 0.32);
        let mid_raw = cropped
            .resize_exact(192, 192, FilterType::Lanczos3)
            .to_rgb8();
        let mid = micro_sharpen(&mid_raw, 0.28);

        let edge_color = compute_edge_color(&mid);
        Self {
            hi,
            mid,
            edge_color,
        }
    }

    /// Generate a sleek SoundCloud golden-amber vinyl artwork placeholder as a `DynamicImage`.
    pub fn placeholder_image() -> DynamicImage {
        let size = 256u32;
        let mut img = RgbImage::new(size, size);
        let cx = size as f32 * 0.5;
        let cy = size as f32 * 0.5;

        for y in 0..size {
            for x in 0..size {
                let dx = (x as f32 - cx) / cx;
                let dy = (y as f32 - cy) / cy;
                let dist = (dx * dx + dy * dy).sqrt();

                let mut r = 28.0 + (1.0 - (y as f32 / size as f32)) * 22.0;
                let mut g = 24.0 + (1.0 - (y as f32 / size as f32)) * 14.0;
                let mut b = 26.0 + (x as f32 / size as f32) * 12.0;

                if dist < 0.86 {
                    let groove = ((dist * 62.0).sin() * 0.5 + 0.5) * 10.0;
                    let sheen = (dx * 0.7 - dy * 0.7).abs().powf(3.0) * 28.0;
                    r = 22.0 + groove + sheen * 1.1;
                    g = 21.0 + groove + sheen * 0.8;
                    b = 23.0 + groove + sheen * 0.6;
                }
                if dist < 0.34 {
                    let t = (dist / 0.34).clamp(0.0, 1.0);
                    r = 242.0 - t * 32.0;
                    g = 156.0 - t * 44.0;
                    b = 62.0 - t * 20.0;
                }
                if dist < 0.06 {
                    r = 20.0;
                    g = 20.0;
                    b = 22.0;
                }

                if x < 5 || y < 5 || x >= size - 5 || y >= size - 5 {
                    r = 218.0;
                    g = 155.0;
                    b = 92.0;
                }

                img.put_pixel(
                    x,
                    y,
                    image::Rgb([
                        r.clamp(0.0, 255.0) as u8,
                        g.clamp(0.0, 255.0) as u8,
                        b.clamp(0.0, 255.0) as u8,
                    ]),
                );
            }
        }

        DynamicImage::ImageRgb8(img)
    }

    #[cfg(test)]
    pub fn placeholder() -> Self {
        Self::from_dynamic(&Self::placeholder_image())
    }

    #[inline]
    fn sample_bilinear(&self, use_hi: bool, u: f32, v: f32) -> [f32; 3] {
        let tex = if use_hi { &self.hi } else { &self.mid };
        let w = tex.width();
        let h = tex.height();

        let fx = (u.clamp(0.0, 1.0) * (w - 1) as f32).clamp(0.0, (w - 1) as f32);
        let fy = (v.clamp(0.0, 1.0) * (h - 1) as f32).clamp(0.0, (h - 1) as f32);

        let x0 = fx.floor() as u32;
        let y0 = fy.floor() as u32;
        let x1 = (x0 + 1).min(w - 1);
        let y1 = (y0 + 1).min(h - 1);

        let tx = fx - x0 as f32;
        let ty = fy - y0 as f32;

        let p00 = tex.get_pixel(x0, y0).0;
        let p10 = tex.get_pixel(x1, y0).0;
        let p01 = tex.get_pixel(x0, y1).0;
        let p11 = tex.get_pixel(x1, y1).0;

        let mut out = [0.0f32; 3];
        for c in 0..3 {
            let top = p00[c] as f32 + (p10[c] as f32 - p00[c] as f32) * tx;
            let bot = p01[c] as f32 + (p11[c] as f32 - p01[c] as f32) * tx;
            out[c] = top + (bot - top) * ty;
        }
        out
    }
}

/// Gentle 3x3 unsharp mask so cover details, typography, and edges pop in terminal subpixels.
fn micro_sharpen(src: &RgbImage, amount: f32) -> RgbImage {
    let w = src.width();
    let h = src.height();
    if w < 3 || h < 3 {
        return src.clone();
    }
    let mut dst = src.clone();
    for y in 1..h - 1 {
        for x in 1..w - 1 {
            let c = src.get_pixel(x, y).0;
            let n = src.get_pixel(x, y - 1).0;
            let s = src.get_pixel(x, y + 1).0;
            let l = src.get_pixel(x - 1, y).0;
            let r = src.get_pixel(x + 1, y).0;
            let mut out = [0u8; 3];
            for ch in 0..3 {
                let center = c[ch] as f32;
                let avg = (n[ch] as f32 + s[ch] as f32 + l[ch] as f32 + r[ch] as f32) * 0.25;
                let sharp = center + (center - avg) * amount;
                out[ch] = sharp.clamp(0.0, 255.0) as u8;
            }
            dst.put_pixel(x, y, image::Rgb(out));
        }
    }
    dst
}

fn compute_edge_color(img: &RgbImage) -> [f32; 3] {
    let w = img.width();
    let h = img.height();
    let mut sum = [0.0f64; 3];
    let mut count = 0.0f64;

    for x in 0..w {
        for &y in &[0, h - 1] {
            let p = img.get_pixel(x, y).0;
            for c in 0..3 {
                sum[c] += p[c] as f64;
            }
            count += 1.0;
        }
    }
    for y in 0..h {
        for &x in &[0, w - 1] {
            let p = img.get_pixel(x, y).0;
            for c in 0..3 {
                sum[c] += p[c] as f64;
            }
            count += 1.0;
        }
    }

    if count <= 0.0 {
        return [180.0, 140.0, 100.0];
    }
    [
        (sum[0] / count) as f32,
        (sum[1] / count) as f32,
        (sum[2] / count) as f32,
    ]
}

/// 3D orientation state for the spinning album cover.
#[derive(Debug, Clone, Copy)]
pub struct Cover3DAnim {
    pub elapsed: f32,
    pub speed: f32,
}

impl Cover3DAnim {
    pub fn new(speed: f32) -> Self {
        Self {
            elapsed: 0.45,
            speed: speed.clamp(0.1, 4.0),
        }
    }

    pub fn advance(&mut self, dt: f32, is_playing: bool, is_paused: bool) {
        let rate = if is_playing && !is_paused {
            self.speed
        } else {
            self.speed * 0.25
        };
        self.elapsed += dt * rate;
    }

    /// Compute `(yaw, pitch, roll)` Euler angles in radians for the active 3D axis preset.
    pub fn angles(&self, axis: Axis3D) -> (f32, f32, f32) {
        let t = self.elapsed;
        match axis {
            Axis3D::Orbit3D => (
                t * 0.70,
                (t * 0.82).sin() * 0.13,
                (t * 0.52).cos() * 0.04,
            ),
            Axis3D::SpinY => (t * 0.88, 0.07, 0.0),
            Axis3D::TiltXY => (
                (t * 0.92).sin() * 0.48,
                (t * 0.70).cos() * 0.20,
                (t * 0.42).sin() * 0.05,
            ),
            Axis3D::Static => (0.0, 0.0, 0.0),
        }
    }
}

/// Render a high-resolution perspective-projected 3D rotating album cover into a Ratatui `Buffer`.
///
/// Supports:
/// - `UltraSextant3D`: 2x3 Unicode Sextants (`U+1FB00..U+1FB3B`, 6 subpixels/cell, natively GPU-drawn
///   by Alacritty `builtin_box_drawing`) with exact optimal 2-color partitioning across all 64 bitmasks
/// - `Quadrant3D`: 2x2 Unicode Quadrants (`U+2596..U+259F`, 4 subpixels/cell) with optimal 16-mask partitioning
/// - `Halfblock3D`: 1x2 Unicode Halfblocks (`▀`/`▄`, 2 subpixels/cell)
///
/// Every uncovered subpixel stays 100% transparent (`Color::Reset`).
pub fn render_3d_cover(
    texture: &CoverTexture,
    area: Rect,
    buf: &mut Buffer,
    angles: (f32, f32, f32),
    quality: QualityMode,
    font_size: (u16, u16),
) {
    if area.width < 4 || area.height < 3 {
        return;
    }

    let (sub_cols, sub_rows, use_msaa) = match quality {
        QualityMode::UltraSextant3D => (2usize, 3usize, true),
        QualityMode::Quadrant3D => (2usize, 2usize, true),
        QualityMode::Halfblock3D | QualityMode::RatatuiImage => (1usize, 2usize, true),
    };

    let (yaw, pitch, roll) = angles;
    let rot = build_rotation_matrix(yaw, pitch, roll);

    let sub_w = (area.width as usize) * sub_cols;
    let sub_h = (area.height as usize) * sub_rows;

    // Exact physical aspect ratio (height / width) of ONE subpixel in Alacritty's font cell grid
    let fw = (font_size.0.max(4)) as f32;
    let fh = (font_size.1.max(8)) as f32;
    let sub_aspect = (fh / sub_rows as f32) / (fw / sub_cols as f32);

    let phys_w = sub_w as f32;
    let phys_h = sub_h as f32 * sub_aspect;
    let half_scale = phys_w.min(phys_h) * 0.5;
    let cx = sub_w as f32 * 0.5;
    let cy = sub_h as f32 * 0.5;

    // Tuned FOV so the 3D cover maximizes pixel resolution without clipping rotating corners
    let cam_dist: f32 = 3.85;
    let tan_half_fov: f32 = 0.335;

    // Camera position in local box coordinates: R^T * (0, 0, -cam_dist)
    let ro = [
        rot[2][0] * (-cam_dist),
        rot[2][1] * (-cam_dist),
        rot[2][2] * (-cam_dist),
    ];

    let light_dir = normalize3([-0.32, -0.44, -0.84]);
    let view_dir = [0.0f32, 0.0, -1.0];
    let half_vec = normalize3([
        light_dir[0] + view_dir[0],
        light_dir[1] + view_dir[1],
        light_dir[2] + view_dir[2],
    ]);

    let use_hi_mip = sub_w.min(sub_h) >= 40;

    // 2x2 Rotated-Grid MSAA for sharp diagonal 3D edges & crisp texture filtering
    const RGSS: [(f32, f32); 4] = [
        (-0.375, -0.125),
        (0.125, -0.375),
        (-0.125, 0.375),
        (0.375, 0.125),
    ];
    const SINGLE: [(f32, f32); 1] = [(0.0, 0.0)];

    let mut subpixels: Vec<Option<[f32; 3]>> = vec![None; sub_w * sub_h];

    for py in 0..sub_h {
        let row_off = py * sub_w;
        for px in 0..sub_w {
            let samples: &[(f32, f32)] = if use_msaa { &RGSS } else { &SINGLE };
            let mut acc = [0.0f32; 3];
            let mut hits = 0u32;

            for &(ox, oy) in samples {
                let nx = ((px as f32 + 0.5 + ox) - cx) / half_scale;
                let ny = (((py as f32 + 0.5 + oy) - cy) * sub_aspect) / half_scale;

                let d_world = normalize3([nx * tan_half_fov, ny * tan_half_fov, 1.0]);
                let rd = [
                    rot[0][0] * d_world[0] + rot[1][0] * d_world[1] + rot[2][0] * d_world[2],
                    rot[0][1] * d_world[0] + rot[1][1] * d_world[1] + rot[2][1] * d_world[2],
                    rot[0][2] * d_world[0] + rot[1][2] * d_world[1] + rot[2][2] * d_world[2],
                ];

                if let Some(col) = trace_cover_slab(
                    texture,
                    use_hi_mip,
                    ro,
                    rd,
                    &rot,
                    light_dir,
                    half_vec,
                ) {
                    acc[0] += col[0];
                    acc[1] += col[1];
                    acc[2] += col[2];
                    hits += 1;
                }
            }

            let threshold = if use_msaa { 2 } else { 1 };
            if hits >= threshold {
                let inv = 1.0 / hits as f32;
                subpixels[row_off + px] = Some([
                    (acc[0] * inv).clamp(0.0, 255.0),
                    (acc[1] * inv).clamp(0.0, 255.0),
                    (acc[2] * inv).clamp(0.0, 255.0),
                ]);
            }
        }
    }

    match (sub_cols, sub_rows) {
        (2, 3) => blit_sextants(&subpixels, sub_w, area, buf),
        (2, 2) => blit_quadrants(&subpixels, sub_w, area, buf),
        _ => blit_halfblocks(&subpixels, sub_w, area, buf),
    }
}

/// Blit 2x3 subpixels into Ratatui `Buffer` using Unicode 13.0 Sextants (`U+1FB00..U+1FB3B`)
/// with exact global minimum perceptual-RGB error 2-color partitioning per cell.
fn blit_sextants(subpixels: &[Option<[f32; 3]>], sub_w: usize, area: Rect, buf: &mut Buffer) {
    let mut char_buf = [0u8; 4];

    for row in 0..area.height as usize {
        let r0 = (row * 3) * sub_w;
        let r1 = (row * 3 + 1) * sub_w;
        let r2 = (row * 3 + 2) * sub_w;
        let y = area.y + row as u16;

        for col in 0..area.width as usize {
            let c0 = col * 2;
            let c1 = c0 + 1;
            let x = area.x + col as u16;

            let p = [
                subpixels[r0 + c0], // bit 0: top-left
                subpixels[r0 + c1], // bit 1: top-right
                subpixels[r1 + c0], // bit 2: mid-left
                subpixels[r1 + c1], // bit 3: mid-right
                subpixels[r2 + c0], // bit 4: bot-left
                subpixels[r2 + c1], // bit 5: bot-right
            ];

            let mut opaque_mask = 0u8;
            let mut sum_all = [0.0f32; 3];
            let mut opaque_count = 0usize;

            for (i, pix) in p.iter().enumerate() {
                if let Some(rgb) = pix {
                    opaque_mask |= 1 << i;
                    sum_all[0] += rgb[0];
                    sum_all[1] += rgb[1];
                    sum_all[2] += rgb[2];
                    opaque_count += 1;
                }
            }

            let cell = &mut buf[(x, y)];
            if opaque_count == 0 {
                cell.set_symbol(" ")
                    .set_fg(Color::Reset)
                    .set_bg(Color::Reset);
                continue;
            }

            // Boundary cell: mix of 3D cover & transparent Alacritty background!
            if opaque_count < 6 {
                let inv = 1.0 / opaque_count as f32;
                let ch = sextant_char(opaque_mask);
                let sym = ch.encode_utf8(&mut char_buf);
                cell.set_symbol(sym)
                    .set_fg(rgb_to_color([
                        sum_all[0] * inv,
                        sum_all[1] * inv,
                        sum_all[2] * inv,
                    ]))
                    .set_bg(Color::Reset);
                continue;
            }

            // Fully opaque interior cell: find exact optimal 2-color sextant partition
            let colors = [
                p[0].unwrap(),
                p[1].unwrap(),
                p[2].unwrap(),
                p[3].unwrap(),
                p[4].unwrap(),
                p[5].unwrap(),
            ];
            let (best_mask, fg, bg) = solve_optimal_2color_6(&colors, sum_all);
            let ch = sextant_char(best_mask);
            let sym = ch.encode_utf8(&mut char_buf);
            cell.set_symbol(sym).set_fg(fg).set_bg(bg);
        }
    }
}

/// Exact global minimum perceptual-RGB squared error 2-color partition for 6 sextant subpixels.
/// Tests all 31 unique bi-partitions (`m = 1..=31`, since `m` and `63^m` are symmetric).
#[inline]
fn solve_optimal_2color_6(c: &[[f32; 3]; 6], total: [f32; 3]) -> (u8, Color, Color) {
    // Fast check for nearly uniform cells
    let mut min_c = c[0];
    let mut max_c = c[0];
    for pix in &c[1..] {
        for ch in 0..3 {
            min_c[ch] = min_c[ch].min(pix[ch]);
            max_c[ch] = max_c[ch].max(pix[ch]);
        }
    }
    if (max_c[0] - min_c[0]).max(max_c[1] - min_c[1]).max(max_c[2] - min_c[2]) < 3.5 {
        let avg = rgb_to_color([total[0] / 6.0, total[1] / 6.0, total[2] / 6.0]);
        return (63, avg, avg);
    }

    // Perceptual channel weights (green/luma highest, then red, then blue)
    const WR: f32 = 2.0;
    const WG: f32 = 4.0;
    const WB: f32 = 1.5;

    let mut best_score = -1.0f32;
    let mut best_mask = 63u8;
    let mut best_fg_sum = total;
    let mut best_n1 = 6.0f32;

    for m in 1u8..=31u8 {
        let mut s1 = [0.0f32; 3];
        let mut n1 = 0u32;
        for i in 0..6 {
            if (m & (1 << i)) != 0 {
                s1[0] += c[i][0];
                s1[1] += c[i][1];
                s1[2] += c[i][2];
                n1 += 1;
            }
        }
        let s0 = [total[0] - s1[0], total[1] - s1[1], total[2] - s1[2]];
        let nf1 = n1 as f32;
        let nf0 = (6 - n1) as f32;

        // Maximizing between-group weighted energy == minimizing exact weighted SSE
        let e1 = (WR * s1[0] * s1[0] + WG * s1[1] * s1[1] + WB * s1[2] * s1[2]) / nf1;
        let e0 = (WR * s0[0] * s0[0] + WG * s0[1] * s0[1] + WB * s0[2] * s0[2]) / nf0;
        let score = e1 + e0;

        if score > best_score {
            best_score = score;
            best_mask = m;
            best_fg_sum = s1;
            best_n1 = nf1;
        }
    }

    let bg_sum = [
        total[0] - best_fg_sum[0],
        total[1] - best_fg_sum[1],
        total[2] - best_fg_sum[2],
    ];
    let n0 = (6.0 - best_n1).max(1.0);
    let fg = rgb_to_color([
        best_fg_sum[0] / best_n1,
        best_fg_sum[1] / best_n1,
        best_fg_sum[2] / best_n1,
    ]);
    let bg = rgb_to_color([bg_sum[0] / n0, bg_sum[1] / n0, bg_sum[2] / n0]);
    (best_mask, fg, bg)
}

/// Maps 6-bit sextant mask (0..=63) to exact Unicode 13.0 Sextant character (`U+1FB00..U+1FB3B`).
#[inline]
pub fn sextant_char(mask: u8) -> char {
    match mask & 63 {
        0 => ' ',
        63 => '█',
        21 => '▌', // bits 0,2,4 = left half
        42 => '▐', // bits 1,3,5 = right half
        m => {
            let mut idx = (m as u32) - 1;
            if m > 21 {
                idx -= 1;
            }
            if m > 42 {
                idx -= 1;
            }
            char::from_u32(0x1FB00 + idx).unwrap_or('█')
        }
    }
}

/// Blit 2x2 subpixels into Ratatui `Buffer` using Unicode Quadrants (`U+2596..U+259F`).
fn blit_quadrants(subpixels: &[Option<[f32; 3]>], sub_w: usize, area: Rect, buf: &mut Buffer) {
    const QUADS: [&str; 16] = [
        " ", "▘", "▝", "▀", "▖", "▌", "▞", "▛", "▗", "▚", "▐", "▜", "▄", "▙", "▟", "█",
    ];

    for row in 0..area.height as usize {
        let r0 = (row * 2) * sub_w;
        let r1 = (row * 2 + 1) * sub_w;
        let y = area.y + row as u16;

        for col in 0..area.width as usize {
            let c0 = col * 2;
            let c1 = c0 + 1;
            let x = area.x + col as u16;

            let p = [
                subpixels[r0 + c0], // bit 0: top-left
                subpixels[r0 + c1], // bit 1: top-right
                subpixels[r1 + c0], // bit 2: bot-left
                subpixels[r1 + c1], // bit 3: bot-right
            ];

            let mut opaque_mask = 0usize;
            let mut sum_all = [0.0f32; 3];
            let mut opaque_count = 0usize;
            for (i, pix) in p.iter().enumerate() {
                if let Some(rgb) = pix {
                    opaque_mask |= 1 << i;
                    sum_all[0] += rgb[0];
                    sum_all[1] += rgb[1];
                    sum_all[2] += rgb[2];
                    opaque_count += 1;
                }
            }

            let cell = &mut buf[(x, y)];
            if opaque_count == 0 {
                cell.set_symbol(" ")
                    .set_fg(Color::Reset)
                    .set_bg(Color::Reset);
            } else if opaque_count < 4 {
                let inv = 1.0 / opaque_count as f32;
                cell.set_symbol(QUADS[opaque_mask])
                    .set_fg(rgb_to_color([
                        sum_all[0] * inv,
                        sum_all[1] * inv,
                        sum_all[2] * inv,
                    ]))
                    .set_bg(Color::Reset);
            } else {
                let c = [p[0].unwrap(), p[1].unwrap(), p[2].unwrap(), p[3].unwrap()];
                const WR: f32 = 2.0;
                const WG: f32 = 4.0;
                const WB: f32 = 1.5;

                let mut best_score = -1.0f32;
                let mut best_m = 15usize;
                let mut best_s1 = sum_all;
                let mut best_n1 = 4.0f32;

                for m in 1usize..=7usize {
                    let mut s1 = [0.0f32; 3];
                    let mut n1 = 0u32;
                    for i in 0..4 {
                        if (m & (1 << i)) != 0 {
                            s1[0] += c[i][0];
                            s1[1] += c[i][1];
                            s1[2] += c[i][2];
                            n1 += 1;
                        }
                    }
                    let s0 = [sum_all[0] - s1[0], sum_all[1] - s1[1], sum_all[2] - s1[2]];
                    let nf1 = n1 as f32;
                    let nf0 = (4 - n1) as f32;
                    let score = (WR * s1[0] * s1[0] + WG * s1[1] * s1[1] + WB * s1[2] * s1[2])
                        / nf1
                        + (WR * s0[0] * s0[0] + WG * s0[1] * s0[1] + WB * s0[2] * s0[2]) / nf0;
                    if score > best_score {
                        best_score = score;
                        best_m = m;
                        best_s1 = s1;
                        best_n1 = nf1;
                    }
                }
                let s0 = [
                    sum_all[0] - best_s1[0],
                    sum_all[1] - best_s1[1],
                    sum_all[2] - best_s1[2],
                ];
                let n0 = (4.0 - best_n1).max(1.0);
                cell.set_symbol(QUADS[best_m])
                    .set_fg(rgb_to_color([
                        best_s1[0] / best_n1,
                        best_s1[1] / best_n1,
                        best_s1[2] / best_n1,
                    ]))
                    .set_bg(rgb_to_color([s0[0] / n0, s0[1] / n0, s0[2] / n0]));
            }
        }
    }
}

/// Blit 1x2 subpixels into Ratatui `Buffer` using classic Halfblocks (`▀` / `▄`).
fn blit_halfblocks(subpixels: &[Option<[f32; 3]>], sub_w: usize, area: Rect, buf: &mut Buffer) {
    for row in 0..area.height as usize {
        let top_row = (row * 2) * sub_w;
        let bot_row = (row * 2 + 1) * sub_w;
        let y = area.y + row as u16;

        for col in 0..sub_w {
            let x = area.x + col as u16;
            let top = subpixels[top_row + col];
            let bot = subpixels[bot_row + col];

            let cell = &mut buf[(x, y)];
            match (top, bot) {
                (Some(c1), Some(c2)) => {
                    cell.set_symbol("▀")
                        .set_fg(rgb_to_color(c1))
                        .set_bg(rgb_to_color(c2));
                }
                (Some(c1), None) => {
                    cell.set_symbol("▀")
                        .set_fg(rgb_to_color(c1))
                        .set_bg(Color::Reset);
                }
                (None, Some(c2)) => {
                    cell.set_symbol("▄")
                        .set_fg(rgb_to_color(c2))
                        .set_bg(Color::Reset);
                }
                (None, None) => {
                    cell.set_symbol(" ")
                        .set_fg(Color::Reset)
                        .set_bg(Color::Reset);
                }
            }
        }
    }
}

#[inline]
fn rgb_to_color(c: [f32; 3]) -> Color {
    Color::Rgb(
        c[0].round().clamp(0.0, 255.0) as u8,
        c[1].round().clamp(0.0, 255.0) as u8,
        c[2].round().clamp(0.0, 255.0) as u8,
    )
}

/// Ray-OBB intersection against the 3D album sleeve `[-1, 1] x [-1, 1] x [-D, D]`.
#[inline]
fn trace_cover_slab(
    texture: &CoverTexture,
    use_hi_mip: bool,
    ro: [f32; 3],
    rd: [f32; 3],
    rot: &[[f32; 3]; 3],
    light_dir: [f32; 3],
    half_vec: [f32; 3],
) -> Option<[f32; 3]> {
    const HALF_DEPTH: f32 = 0.068;
    let bounds = [1.0f32, 1.0f32, HALF_DEPTH];

    let mut tmin = f32::NEG_INFINITY;
    let mut tmax = f32::INFINITY;
    let mut hit_axis = 2usize;
    let mut hit_sign = -1.0f32;

    for axis in 0..3 {
        let d = rd[axis];
        if d.abs() < 1e-6 {
            if ro[axis] < -bounds[axis] || ro[axis] > bounds[axis] {
                return None;
            }
            continue;
        }
        let inv = 1.0 / d;
        let mut t1 = (-bounds[axis] - ro[axis]) * inv;
        let mut t2 = (bounds[axis] - ro[axis]) * inv;
        let mut sign = -1.0f32;
        if t1 > t2 {
            std::mem::swap(&mut t1, &mut t2);
            sign = 1.0;
        }
        if t1 > tmin {
            tmin = t1;
            hit_axis = axis;
            hit_sign = sign;
        }
        if t2 < tmax {
            tmax = t2;
        }
        if tmin > tmax {
            return None;
        }
    }

    if tmax < 0.0 {
        return None;
    }
    let t = if tmin > 0.0 { tmin } else { tmax };
    let hx = ro[0] + rd[0] * t;
    let hy = ro[1] + rd[1] * t;

    let mut n_local = [0.0f32; 3];
    n_local[hit_axis] = hit_sign;

    let base_rgb = if hit_axis == 2 {
        let u = if hit_sign < 0.0 {
            (hx + 1.0) * 0.5
        } else {
            (1.0 - hx) * 0.5
        };
        let v = (hy + 1.0) * 0.5;
        let mut col = texture.sample_bilinear(use_hi_mip, u, v);

        let border_dist = u.min(1.0 - u).min(v).min(1.0 - v);
        if border_dist < 0.015 {
            let rim = 1.0 - (border_dist / 0.015);
            for c in 0..3 {
                col[c] = col[c] * (1.0 - rim * 0.30) + 235.0 * (rim * 0.30);
            }
        }
        col
    } else {
        let edge_sample = if hit_axis == 0 {
            let u = if hit_sign < 0.0 { 0.01 } else { 0.99 };
            let v = (hy + 1.0) * 0.5;
            texture.sample_bilinear(false, u, v)
        } else {
            let u = (hx + 1.0) * 0.5;
            let v = if hit_sign < 0.0 { 0.01 } else { 0.99 };
            texture.sample_bilinear(false, u, v)
        };
        [
            edge_sample[0] * 0.55 + texture.edge_color[0] * 0.2 + 56.0,
            edge_sample[1] * 0.55 + texture.edge_color[1] * 0.2 + 52.0,
            edge_sample[2] * 0.55 + texture.edge_color[2] * 0.2 + 48.0,
        ]
    };

    let n_world = [
        rot[0][0] * n_local[0] + rot[0][1] * n_local[1] + rot[0][2] * n_local[2],
        rot[1][0] * n_local[0] + rot[1][1] * n_local[1] + rot[1][2] * n_local[2],
        rot[2][0] * n_local[0] + rot[2][1] * n_local[1] + rot[2][2] * n_local[2],
    ];

    let ndotl = dot3(n_world, light_dir).max(0.0);
    let ndoth = dot3(n_world, half_vec).max(0.0);
    let spec = ndoth.powf(32.0) * 32.0;

    let shade = if hit_axis == 2 {
        0.78 + 0.25 * ndotl
    } else {
        0.66 + 0.42 * ndotl
    };

    Some([
        (base_rgb[0] * shade + spec).clamp(0.0, 255.0),
        (base_rgb[1] * shade + spec * 0.96).clamp(0.0, 255.0),
        (base_rgb[2] * shade + spec * 0.90).clamp(0.0, 255.0),
    ])
}

/// Build orthonormal 3x3 rotation matrix `Rz(roll) * Rx(pitch) * Ry(yaw)`.
fn build_rotation_matrix(yaw: f32, pitch: f32, roll: f32) -> [[f32; 3]; 3] {
    let (sy, cy) = yaw.sin_cos();
    let (sp, cp) = pitch.sin_cos();
    let (sr, cr) = roll.sin_cos();

    let ry = [[cy, 0.0, sy], [0.0, 1.0, 0.0], [-sy, 0.0, cy]];
    let rx = [[1.0, 0.0, 0.0], [0.0, cp, -sp], [0.0, sp, cp]];
    let rz = [[cr, -sr, 0.0], [sr, cr, 0.0], [0.0, 0.0, 1.0]];

    mul_mat3(rz, mul_mat3(rx, ry))
}

#[inline]
fn mul_mat3(a: [[f32; 3]; 3], b: [[f32; 3]; 3]) -> [[f32; 3]; 3] {
    let mut out = [[0.0f32; 3]; 3];
    for i in 0..3 {
        for j in 0..3 {
            out[i][j] = a[i][0] * b[0][j] + a[i][1] * b[1][j] + a[i][2] * b[2][j];
        }
    }
    out
}

#[inline]
fn dot3(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

#[inline]
fn normalize3(v: [f32; 3]) -> [f32; 3] {
    let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt().max(1e-6);
    [v[0] / len, v[1] / len, v[2] / len]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sextant_mapping_matches_unicode_table() {
        assert_eq!(sextant_char(0), ' ');
        assert_eq!(sextant_char(1), '\u{1FB00}');
        assert_eq!(sextant_char(21), '▌');
        assert_eq!(sextant_char(42), '▐');
        assert_eq!(sextant_char(62), '\u{1FB3B}');
        assert_eq!(sextant_char(63), '█');
    }

    #[test]
    fn renders_3d_cover_in_all_modes_preserving_transparent_corners() {
        let tex = CoverTexture::placeholder();
        let area = Rect::new(0, 0, 28, 14);
        for mode in [
            QualityMode::UltraSextant3D,
            QualityMode::Quadrant3D,
            QualityMode::Halfblock3D,
        ] {
            let mut buf = Buffer::empty(area);
            render_3d_cover(&tex, area, &mut buf, (0.4, 0.12, 0.04), mode, (9, 18));

            let center = &buf[(14, 7)];
            assert_ne!(center.symbol(), " ");
            let corner = &buf[(0, 0)];
            assert_eq!(corner.bg, Color::Reset);
        }
    }
}
