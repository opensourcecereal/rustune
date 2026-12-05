use serde_json::Value;
use std::time::Duration;

#[derive(Clone)]
pub enum Lyrics {
    Idle,
    Loading,
    Synced(Vec<(Duration, String)>),
    Plain(Vec<String>),
    NotFound,
    Instrumental,
    Failed,
    Off,
}

fn parse_stamp(tag: &str) -> Option<Duration> {
    let (m, s) = tag.split_once(':')?;
    let m: u64 = m.trim().parse().ok()?;
    let s: f64 = s.trim().parse().ok()?;
    if s < 0.0 {
        return None;
    }
    Some(Duration::from_secs_f64(m as f64 * 60.0 + s))
}

fn parse_lrc(src: &str) -> Vec<(Duration, String)> {
    let mut out = Vec::new();
    for line in src.lines() {
        let mut rest = line.trim();
        let mut stamps = Vec::new();
        let mut bad = false;
        while rest.starts_with('[') {
            let Some(end) = rest.find(']') else {
                bad = true;
                break;
            };
            match parse_stamp(&rest[1..end]) {
                Some(t) => stamps.push(t),
                None => {
                    bad = true;
                    break;
                }
            }
            rest = rest[end + 1..].trim_start();
        }
        if bad || stamps.is_empty() {
            continue;
        }
        let text = rest.trim().to_string();
        for t in stamps {
            out.push((t, text.clone()));
        }
    }
    out.sort_by_key(|(t, _)| *t);
    out
}

fn parse_lyrics(v: &Value) -> Option<Lyrics> {
    if v["instrumental"].as_bool() == Some(true) {
        return Some(Lyrics::Instrumental);
    }
    if let Some(s) = v["syncedLyrics"].as_str() {
        let lines = parse_lrc(s);
        if !lines.is_empty() {
            return Some(Lyrics::Synced(lines));
        }
    }
    if let Some(s) = v["plainLyrics"].as_str() {
        let lines: Vec<String> = s.lines().map(|l| l.trim().to_string()).collect();
        if lines.iter().any(|l| !l.is_empty()) {
            return Some(Lyrics::Plain(lines));
        }
    }
    None
}

pub fn fetch_lyrics(artist: &str, title: &str, album: &str, dur_secs: u64) -> Lyrics {
    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(8))
        .user_agent("mp3-player-gpui/0.1 (personal hobby project)")
        .build();

    let mut first: Option<Lyrics> = None;
    let r = agent
        .get("https://lrclib.net/api/get")
        .query("track_name", title)
        .query("artist_name", artist)
        .query("album_name", album)
        .query("duration", &dur_secs.to_string())
        .call();
    match r {
        Ok(resp) => {
            if let Some(v) = resp
                .into_string()
                .ok()
                .and_then(|b| serde_json::from_str::<Value>(&b).ok())
            {
                if let Some(l) = parse_lyrics(&v) {
                    if matches!(l, Lyrics::Synced(_) | Lyrics::Instrumental) {
                        return l;
                    }
                    first = Some(l);
                }
            }
        }
        Err(ureq::Error::Status(_, _)) => {}
        Err(_) => return Lyrics::Failed,
    }

    let r = agent
        .get("https://lrclib.net/api/search")
        .query("track_name", title)
        .query("artist_name", artist)
        .call();
    match r {
        Ok(resp) => {
            let v = resp
                .into_string()
                .ok()
                .and_then(|b| serde_json::from_str::<Value>(&b).ok());
            if let Some(arr) = v.as_ref().and_then(|v| v.as_array()) {
                let mut best: Option<Lyrics> = None;
                for item in arr {
                    let d = item["duration"].as_f64().unwrap_or(0.0);
                    if dur_secs > 0 && (d - dur_secs as f64).abs() > 3.0 {
                        continue;
                    }
                    if let Some(l) = parse_lyrics(item) {
                        if matches!(l, Lyrics::Synced(_)) {
                            return l;
                        }
                        if best.is_none() {
                            best = Some(l);
                        }
                    }
                }
                return best.or(first).unwrap_or(Lyrics::NotFound);
            }
            first.unwrap_or(Lyrics::NotFound)
        }
        Err(ureq::Error::Status(_, _)) => first.unwrap_or(Lyrics::NotFound),
        Err(_) => first.unwrap_or(Lyrics::Failed),
    }
}
