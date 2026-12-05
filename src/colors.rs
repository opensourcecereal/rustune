fn lum(c: [f32; 3]) -> f32 {
    0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
}

fn pack(c: [f32; 3]) -> u32 {
    let f = |v: f32| v.clamp(0.0, 255.0) as u32;
    (f(c[0]) << 16) | (f(c[1]) << 8) | f(c[2])
}

// returns (top color, bottom color) of the background gradient
pub fn cover_colors(bytes: &[u8]) -> Option<(u32, u32)> {
    let img = image::load_from_memory(bytes).ok()?;
    let small = img.thumbnail(24, 24).to_rgb8();
    let n = (small.width() * small.height()) as usize;
    if n == 0 {
        return None;
    }

    let mut sum = [0f32; 3];
    let mut scored: Vec<(f32, [f32; 3])> = Vec::with_capacity(n);
    for p in small.pixels() {
        let c = [p[0] as f32, p[1] as f32, p[2] as f32];
        for k in 0..3 {
            sum[k] += c[k];
        }
        let mx = c[0].max(c[1]).max(c[2]);
        let mn = c[0].min(c[1]).min(c[2]);
        let sat = if mx > 0.0 { (mx - mn) / mx } else { 0.0 };
        scored.push((sat * mx / 255.0, c));
    }
    let avg = [sum[0] / n as f32, sum[1] / n as f32, sum[2] / n as f32];

    scored.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
    let take = (n / 4).max(1);
    let mut vib = [0f32; 3];
    for (_, c) in scored.iter().take(take) {
        for k in 0..3 {
            vib[k] += c[k];
        }
    }
    for k in 0..3 {
        vib[k] /= take as f32;
    }

    let mut top = [vib[0] * 0.8, vib[1] * 0.8, vib[2] * 0.8];
    let l = lum(top);
    if l > 105.0 {
        let f = 105.0 / l;
        top = [top[0] * f, top[1] * f, top[2] * f];
    }
    let bottom = [avg[0] * 0.28, avg[1] * 0.28, avg[2] * 0.28];
    Some((pack(top), pack(bottom)))
}

pub fn darken_color(color: u32, darkness: u32) -> u32 {
    let scale = (100 - darkness.min(100)) as f32 / 100.0;
    pack([16, 8, 0].map(|shift| ((color >> shift) & 255) as f32 * scale))
}

pub fn fixed_background(hue: u32, intensity: u32, brightness: u32) -> u32 {
    hue_color(
        hue,
        intensity,
        0.06 + 0.39 * brightness.min(100) as f32 / 100.0,
    )
}

pub(crate) fn hue_color(hue: u32, intensity: u32, value: f32) -> u32 {
    let hue = (hue % 360) as f32 / 60.0;
    let saturation = intensity.min(100) as f32 / 100.0;
    let chroma = value * saturation;
    let middle = chroma * (1.0 - (hue % 2.0 - 1.0).abs());
    let channels = match hue as u32 {
        0 => [chroma, middle, 0.0],
        1 => [middle, chroma, 0.0],
        2 => [0.0, chroma, middle],
        3 => [0.0, middle, chroma],
        4 => [middle, 0.0, chroma],
        _ => [chroma, 0.0, middle],
    };
    pack(channels.map(|channel| (channel + value - chroma) * 255.0))
}
