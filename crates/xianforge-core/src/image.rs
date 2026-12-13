//! Pure-memory RGBA8 image buffer with procedural drawing, compositing, crisp pixel text,
//! and optional PNG encode/decode behind the `png-io` feature (disabled on WASM).

use crate::core::math3d::Vec3;

/// Compact RGBA8 image buffer with drawing, compositing, crisp pixel text, and PNG/GIF export.
#[derive(Debug, Clone)]
pub struct RgbaImage {
    pub width: u32,
    pub height: u32,
    pub data: Vec<u8>,
}

impl RgbaImage {
    pub fn new(width: u32, height: u32) -> Self {
        Self {
            width,
            height,
            data: vec![0u8; (width as usize) * (height as usize) * 4],
        }
    }

    pub fn filled(width: u32, height: u32, rgba: [u8; 4]) -> Self {
        let mut img = Self::new(width, height);
        for px in img.data.as_chunks_mut::<4>().0 {
            px.copy_from_slice(&rgba);
        }
        img
    }

    #[inline]
    pub fn get_pixel(&self, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * self.width + x) as usize) * 4;
        [self.data[i], self.data[i + 1], self.data[i + 2], self.data[i + 3]]
    }

    #[inline]
    pub fn set_pixel(&mut self, x: i32, y: i32, rgba: [u8; 4]) {
        if x < 0 || y < 0 || x >= self.width as i32 || y >= self.height as i32 {
            return;
        }
        let i = ((y as u32 * self.width + x as u32) as usize) * 4;
        self.data[i] = rgba[0];
        self.data[i + 1] = rgba[1];
        self.data[i + 2] = rgba[2];
        self.data[i + 3] = rgba[3];
    }

    #[inline]
    pub fn blend_pixel(&mut self, x: i32, y: i32, src: [u8; 4]) {
        if x < 0 || y < 0 || x >= self.width as i32 || y >= self.height as i32 || src[3] == 0 {
            return;
        }
        let i = ((y as u32 * self.width + x as u32) as usize) * 4;
        let sa = src[3] as f32 / 255.0;
        let da = self.data[i + 3] as f32 / 255.0;
        let out_a = sa + da * (1.0 - sa);
        if out_a <= 1e-6 {
            return;
        }
        for c in 0..3 {
            let sc = src[c] as f32 / 255.0;
            let dc = self.data[i + c] as f32 / 255.0;
            let oc = (sc * sa + dc * da * (1.0 - sa)) / out_a;
            self.data[i + c] = (oc.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
        }
        self.data[i + 3] = (out_a.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
    }

    pub fn blit(&mut self, src: &RgbaImage, dst_x: i32, dst_y: i32) {
        for sy in 0..src.height {
            let dy = dst_y + sy as i32;
            if dy < 0 || dy >= self.height as i32 {
                continue;
            }
            for sx in 0..src.width {
                let dx = dst_x + sx as i32;
                if dx < 0 || dx >= self.width as i32 {
                    continue;
                }
                let p = src.get_pixel(sx, sy);
                if p[3] == 255 {
                    self.set_pixel(dx, dy, p);
                } else if p[3] > 0 {
                    self.blend_pixel(dx, dy, p);
                }
            }
        }
    }

    pub fn fill_rect(&mut self, x: i32, y: i32, w: i32, h: i32, rgba: [u8; 4]) {
        let x0 = x.max(0);
        let y0 = y.max(0);
        let x1 = (x + w).min(self.width as i32);
        let y1 = (y + h).min(self.height as i32);
        for py in y0..y1 {
            for px in x0..x1 {
                if rgba[3] == 255 {
                    self.set_pixel(px, py, rgba);
                } else {
                    self.blend_pixel(px, py, rgba);
                }
            }
        }
    }

    pub fn stroke_rect(&mut self, x: i32, y: i32, w: i32, h: i32, thickness: i32, rgba: [u8; 4]) {
        self.fill_rect(x, y, w, thickness, rgba);
        self.fill_rect(x, y + h - thickness, w, thickness, rgba);
        self.fill_rect(x, y, thickness, h, rgba);
        self.fill_rect(x + w - thickness, y, thickness, h, rgba);
    }

    pub fn fill_vertical_gradient(&mut self, top: Vec3, bot: Vec3, radial_glow: Option<Vec3>) {
        let w = self.width as f32;
        let h = self.height as f32;
        for y in 0..self.height {
            let ty = y as f32 / (h - 1.0).max(1.0);
            let base = top.lerp(bot, ty);
            for x in 0..self.width {
                let mut col = base;
                if let Some(g) = radial_glow {
                    let nx = (x as f32 / w - 0.5) * 2.0;
                    let ny = (y as f32 / h - 0.44) * 2.0;
                    let d2 = nx * nx + ny * ny;
                    let glow = (-d2 * 1.9).exp() * 0.34;
                    col = col + g * glow;
                }
                // Soft dark vignette on corners
                let vx = (x as f32 / w - 0.5) * 2.0;
                let vy = (y as f32 / h - 0.5) * 2.0;
                let vig = (1.0 - 0.22 * (vx * vx + vy * vy)).clamp(0.68, 1.0);
                col = (col * vig).clamp01();
                self.set_pixel(
                    x as i32,
                    y as i32,
                    [(col.x * 255.0) as u8, (col.y * 255.0) as u8, (col.z * 255.0) as u8, 255],
                );
            }
        }
    }

    /// Premultiplied-alpha area/bilinear resizer (clean anti-aliased scaling with zero dark fringe).
    pub fn resize_smooth(&self, dst_w: u32, dst_h: u32) -> RgbaImage {
        if dst_w == self.width && dst_h == self.height {
            return self.clone();
        }
        let mut out = RgbaImage::new(dst_w, dst_h);
        let sx_scale = self.width as f32 / dst_w.max(1) as f32;
        let sy_scale = self.height as f32 / dst_h.max(1) as f32;

        if sx_scale >= 1.0 && sy_scale >= 1.0 {
            // Supersampling / downsampling with Mitchell-like tent kernel
            let rad_x = (sx_scale * 0.65).max(0.75);
            let rad_y = (sy_scale * 0.65).max(0.75);
            for dy in 0..dst_h {
                let cy = (dy as f32 + 0.5) * sy_scale;
                let y0 = ((cy - rad_y).floor() as i32).max(0) as u32;
                let y1 = ((cy + rad_y).ceil() as i32).min(self.height as i32 - 1).max(0) as u32;
                for dx in 0..dst_w {
                    let cx = (dx as f32 + 0.5) * sx_scale;
                    let x0 = ((cx - rad_x).floor() as i32).max(0) as u32;
                    let x1 = ((cx + rad_x).ceil() as i32).min(self.width as i32 - 1).max(0) as u32;
                    let (mut pr, mut pg, mut pb, mut pa, mut wsum) = (0.0f32, 0.0f32, 0.0f32, 0.0f32, 0.0f32);
                    for sy in y0..=y1 {
                        let wy = (1.0 - ((sy as f32 + 0.5 - cy).abs() / rad_y)).max(0.0);
                        for sx in x0..=x1 {
                            let wx = (1.0 - ((sx as f32 + 0.5 - cx).abs() / rad_x)).max(0.0);
                            let w = wx * wy;
                            if w <= 0.0 {
                                continue;
                            }
                            let p = self.get_pixel(sx, sy);
                            let a = p[3] as f32 / 255.0;
                            pr += (p[0] as f32 / 255.0) * a * w;
                            pg += (p[1] as f32 / 255.0) * a * w;
                            pb += (p[2] as f32 / 255.0) * a * w;
                            pa += a * w;
                            wsum += w;
                        }
                    }
                    if wsum > 1e-6 && pa > 1e-6 {
                        let a = (pa / wsum).clamp(0.0, 1.0);
                        let r = (pr / pa).clamp(0.0, 1.0);
                        let g = (pg / pa).clamp(0.0, 1.0);
                        let b = (pb / pa).clamp(0.0, 1.0);
                        out.set_pixel(
                            dx as i32,
                            dy as i32,
                            [(r * 255.0 + 0.5) as u8, (g * 255.0 + 0.5) as u8, (b * 255.0 + 0.5) as u8, (a * 255.0 + 0.5) as u8],
                        );
                    }
                }
            }
        } else {
            // Bilinear upsampling (premultiplied alpha)
            for dy in 0..dst_h {
                let fy = ((dy as f32 + 0.5) * sy_scale - 0.5).clamp(0.0, (self.height - 1) as f32);
                let y0 = fy.floor() as u32;
                let y1 = (y0 + 1).min(self.height - 1);
                let ty = fy - y0 as f32;
                for dx in 0..dst_w {
                    let fx = ((dx as f32 + 0.5) * sx_scale - 0.5).clamp(0.0, (self.width - 1) as f32);
                    let x0 = fx.floor() as u32;
                    let x1 = (x0 + 1).min(self.width - 1);
                    let tx = fx - x0 as f32;
                    let p00 = self.get_pixel(x0, y0);
                    let p10 = self.get_pixel(x1, y0);
                    let p01 = self.get_pixel(x0, y1);
                    let p11 = self.get_pixel(x1, y1);
                    let ws = [(1.0 - tx) * (1.0 - ty), tx * (1.0 - ty), (1.0 - tx) * ty, tx * ty];
                    let ps = [p00, p10, p01, p11];
                    let (mut pr, mut pg, mut pb, mut pa) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
                    for k in 0..4 {
                        let a = ps[k][3] as f32 / 255.0;
                        pr += (ps[k][0] as f32 / 255.0) * a * ws[k];
                        pg += (ps[k][1] as f32 / 255.0) * a * ws[k];
                        pb += (ps[k][2] as f32 / 255.0) * a * ws[k];
                        pa += a * ws[k];
                    }
                    if pa > 1e-6 {
                        out.set_pixel(
                            dx as i32,
                            dy as i32,
                            [
                                ((pr / pa).clamp(0.0, 1.0) * 255.0 + 0.5) as u8,
                                ((pg / pa).clamp(0.0, 1.0) * 255.0 + 0.5) as u8,
                                ((pb / pa).clamp(0.0, 1.0) * 255.0 + 0.5) as u8,
                                (pa.clamp(0.0, 1.0) * 255.0 + 0.5) as u8,
                            ],
                        );
                    }
                }
            }
        }
        out
    }

    pub fn non_transparent_pixels(&self) -> usize {
        self.data.as_chunks::<4>().0.iter().filter(|p| p[3] > 8).count()
    }

    #[cfg(feature = "png-io")]
    pub fn to_png_bytes(&self) -> Result<Vec<u8>, String> {
        let mut buf = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut buf, self.width, self.height);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
            writer.write_image_data(&self.data).map_err(|e| e.to_string())?;
        }
        Ok(buf)
    }

    #[cfg(feature = "png-io")]
    pub fn save_png(&self, path: &std::path::Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("mkdir {}: {e}", parent.display()))?;
        }
        let file = std::fs::File::create(path).map_err(|e| format!("create {}: {e}", path.display()))?;
        let w = std::io::BufWriter::new(file);
        let mut encoder = png::Encoder::new(w, self.width, self.height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
        writer.write_image_data(&self.data).map_err(|e| e.to_string())?;
        Ok(())
    }

    #[cfg(feature = "png-io")]
    pub fn load_png(path: &std::path::Path) -> Result<Self, String> {
        let file = std::fs::File::open(path).map_err(|e| format!("open {}: {e}", path.display()))?;
        let mut decoder = png::Decoder::new(std::io::BufReader::new(file));
        decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
        let mut reader = decoder.read_info().map_err(|e| format!("decode {}: {e}", path.display()))?;
        let mut buf = vec![0u8; reader.output_buffer_size().unwrap_or(0)];
        let info = reader.next_frame(&mut buf).map_err(|e| format!("frame {}: {e}", path.display()))?;
        let bytes = &buf[..info.buffer_size()];
        let w = info.width;
        let h = info.height;
        let rgba = match info.color_type {
            png::ColorType::Rgba => bytes.to_vec(),
            png::ColorType::Rgb => {
                let mut out = Vec::with_capacity((w * h * 4) as usize);
                for ch in bytes.as_chunks::<3>().0 {
                    out.extend_from_slice(&[ch[0], ch[1], ch[2], 255]);
                }
                out
            }
            png::ColorType::GrayscaleAlpha => {
                let mut out = Vec::with_capacity((w * h * 4) as usize);
                for ch in bytes.as_chunks::<2>().0 {
                    out.extend_from_slice(&[ch[0], ch[0], ch[0], ch[1]]);
                }
                out
            }
            png::ColorType::Grayscale => {
                let mut out = Vec::with_capacity((w * h * 4) as usize);
                for &g in bytes {
                    out.extend_from_slice(&[g, g, g, 255]);
                }
                out
            }
            other => return Err(format!("Unsupported PNG color type: {other:?}")),
        };
        Ok(Self { width: w, height: h, data: rgba })
    }

    /// Draw crisp built-in 5x7 ASCII bitmap text (zero external font dependency!).
    pub fn draw_text(&mut self, x: i32, y: i32, text: &str, scale: i32, rgba: [u8; 4]) {
        let mut cx = x;
        for ch in text.chars() {
            if let Some(rows) = glyph_5x7(ch.to_ascii_uppercase()) {
                for (ry, &bits) in rows.iter().enumerate() {
                    for rx in 0..5 {
                        if (bits >> (4 - rx)) & 1 == 1 {
                            self.fill_rect(cx + rx * scale, y + (ry as i32) * scale, scale, scale, rgba);
                        }
                    }
                }
            }
            cx += 6 * scale;
        }
    }
}


fn glyph_5x7(ch: char) -> Option<[u8; 7]> {
    Some(match ch {
        'A' => [0b01110, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
        'B' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10001, 0b10001, 0b11110],
        'C' => [0b01110, 0b10001, 0b10000, 0b10000, 0b10000, 0b10001, 0b01110],
        'D' => [0b11110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b11110],
        'E' => [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b11111],
        'F' => [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b10000],
        'G' => [0b01110, 0b10001, 0b10000, 0b10111, 0b10001, 0b10001, 0b01110],
        'H' => [0b10001, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
        'I' => [0b01110, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        'J' => [0b00111, 0b00010, 0b00010, 0b00010, 0b10010, 0b10010, 0b01100],
        'K' => [0b10001, 0b10010, 0b10100, 0b11000, 0b10100, 0b10010, 0b10001],
        'L' => [0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b11111],
        'M' => [0b10001, 0b11011, 0b10101, 0b10101, 0b10001, 0b10001, 0b10001],
        'N' => [0b10001, 0b11001, 0b10101, 0b10011, 0b10001, 0b10001, 0b10001],
        'O' => [0b01110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        'P' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10000, 0b10000, 0b10000],
        'Q' => [0b01110, 0b10001, 0b10001, 0b10001, 0b10101, 0b10010, 0b01101],
        'R' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10100, 0b10010, 0b10001],
        'S' => [0b01111, 0b10000, 0b10000, 0b01110, 0b00001, 0b00001, 0b11110],
        'T' => [0b11111, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100],
        'U' => [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        'V' => [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01010, 0b00100],
        'W' => [0b10001, 0b10001, 0b10001, 0b10101, 0b10101, 0b11011, 0b10001],
        'X' => [0b10001, 0b10001, 0b01010, 0b00100, 0b01010, 0b10001, 0b10001],
        'Y' => [0b10001, 0b10001, 0b01010, 0b00100, 0b00100, 0b00100, 0b00100],
        'Z' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b10000, 0b11111],
        '0' => [0b01110, 0b10011, 0b10101, 0b10101, 0b11001, 0b10001, 0b01110],
        '1' => [0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        '2' => [0b01110, 0b10001, 0b00001, 0b00110, 0b01000, 0b10000, 0b11111],
        '3' => [0b11110, 0b00001, 0b00001, 0b01110, 0b00001, 0b00001, 0b11110],
        '4' => [0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010],
        '5' => [0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110],
        '6' => [0b01110, 0b10000, 0b11110, 0b10001, 0b10001, 0b10001, 0b01110],
        '7' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000],
        '8' => [0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110],
        '9' => [0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00001, 0b01110],
        '_' => [0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b11111],
        '-' => [0b00000, 0b00000, 0b00000, 0b11111, 0b00000, 0b00000, 0b00000],
        '.' => [0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b01100, 0b01100],
        ':' => [0b00000, 0b01100, 0b01100, 0b00000, 0b01100, 0b01100, 0b00000],
        '/' => [0b00001, 0b00010, 0b00100, 0b00100, 0b01000, 0b10000, 0b00000],
        '|' => [0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100],
        '(' => [0b00010, 0b00100, 0b01000, 0b01000, 0b01000, 0b00100, 0b00010],
        ')' => [0b01000, 0b00100, 0b00010, 0b00010, 0b00010, 0b00100, 0b01000],
        '+' => [0b00000, 0b00100, 0b00100, 0b11111, 0b00100, 0b00100, 0b00000],
        ' ' => [0, 0, 0, 0, 0, 0, 0],
        _ => return None,
    })
}

