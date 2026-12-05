use rodio::{Decoder, Source};
use std::{fs::File, io::BufReader, path::Path};

pub const BARS: usize = 90;

// decodes the whole song and returns BARS loudness values (0.0 to 1.0)
pub fn compute(path: &Path) -> Vec<f32> {
    let Ok(file) = File::open(path) else {
        return vec![];
    };
    let Ok(source) = Decoder::new(BufReader::new(file)) else {
        return vec![];
    };
    let channels = source.channels().max(1) as usize;
    let chunk = 1024 * channels;

    let mut chunks: Vec<f32> = Vec::new();
    let mut acc = 0f32;
    let mut n = 0usize;
    for s in source {
        let v = s as f32 / 32768.0;
        acc += v * v;
        n += 1;
        if n == chunk {
            chunks.push(acc / n as f32);
            acc = 0.0;
            n = 0;
        }
    }
    if n > 0 {
        chunks.push(acc / n as f32);
    }
    if chunks.is_empty() {
        return vec![];
    }

    let mut bars = Vec::with_capacity(BARS);
    for b in 0..BARS {
        let z = ((b + 1) * chunks.len() / BARS).clamp(1, chunks.len());
        let a = (b * chunks.len() / BARS).min(z - 1);
        let mean = chunks[a..z].iter().sum::<f32>() / (z - a) as f32;
        bars.push(mean.sqrt());
    }
    let max = bars.iter().cloned().fold(0.0f32, f32::max);
    if max <= 0.0 {
        return vec![0.1; BARS];
    }
    bars.iter().map(|v| (v / max).powf(0.7)).collect()
}

static CACHE_EPOCH: std::sync::Mutex<u64> = std::sync::Mutex::new(0);

pub(crate) fn cache_epoch() -> u64 {
    *CACHE_EPOCH.lock().unwrap()
}

fn cache_dir() -> Option<std::path::PathBuf> {
    let base = std::env::var_os("XDG_CACHE_HOME")
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".cache")))?;
    Some(base.join("mp3-player").join("wave"))
}

pub(crate) fn clear_cache() -> std::io::Result<()> {
    let mut epoch = CACHE_EPOCH.lock().unwrap();
    if let Some(dir) = cache_dir() {
        match std::fs::remove_dir_all(dir) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
    }
    *epoch = epoch.wrapping_add(1);
    Ok(())
}

fn cache_file(path: &Path) -> Option<std::path::PathBuf> {
    use std::hash::{Hash, Hasher};
    let meta = std::fs::metadata(path).ok()?;
    let mtime = meta
        .modified()
        .ok()?
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_secs();
    let mut h = std::collections::hash_map::DefaultHasher::new();
    path.hash(&mut h);
    meta.len().hash(&mut h);
    mtime.hash(&mut h);
    BARS.hash(&mut h);
    Some(cache_dir()?.join(format!("{:x}.json", h.finish())))
}

// like compute(), but reads/writes a small file on disk so it only runs once per song
pub fn compute_cached(path: &Path, generation: u64) -> Vec<f32> {
    if cache_epoch() != generation {
        return Vec::new();
    }
    let file = cache_file(path);
    if let Some(f) = &file {
        if let Ok(t) = std::fs::read_to_string(f) {
            if let Ok(v) = serde_json::from_str::<Vec<f32>>(&t) {
                if v.len() == BARS {
                    return v;
                }
            }
        }
    }
    let v = compute(path);
    let epoch = CACHE_EPOCH.lock().unwrap();
    if *epoch == generation && v.len() == BARS {
        if let Some(f) = &file {
            if let Some(d) = f.parent() {
                let _ = std::fs::create_dir_all(d);
            }
            let _ = std::fs::write(f, serde_json::to_string(&v).unwrap_or_default());
        }
    }
    v
}
