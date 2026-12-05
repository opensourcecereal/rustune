use crate::song::Song;
use discord_rich_presence::{
    DiscordIpc, DiscordIpcClient,
    activity::{Activity, ActivityType, Assets, Timestamps},
};
use std::{
    collections::HashMap,
    sync::mpsc,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const APP_ID: &str = "1577045373606694922";

#[derive(Default)]
pub(crate) struct Presence {
    sender: Option<mpsc::Sender<Option<Playing>>>,
    last_track: Option<(String, String, u32, bool)>,
}

struct Playing {
    title: String,
    artist: String,
    start: i64,
    duration: i64,
    lookup_cover: bool,
}

impl Presence {
    pub(crate) fn update(
        &mut self,
        song: Option<&Song>,
        revision: u32,
        position: Duration,
        lookup_cover: bool,
    ) {
        let track = song.map(|s| (s.title.clone(), s.artist.clone(), revision, lookup_cover));
        if track == self.last_track {
            return;
        }

        if self.sender.is_none() {
            let (sender, receiver) = mpsc::channel();
            if std::thread::Builder::new()
                .name("discord-presence".into())
                .spawn(move || run(receiver))
                .is_err()
            {
                return;
            }
            self.sender = Some(sender);
        }

        let activity = song.map(|s| {
            let now = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default();
            Playing {
                title: s.title.clone(),
                artist: s.artist.clone(),
                start: now.saturating_sub(position).as_secs() as i64,
                duration: s.duration.as_secs() as i64,
                lookup_cover,
            }
        });
        if self
            .sender
            .as_ref()
            .is_some_and(|sender| sender.send(activity).is_ok())
        {
            self.last_track = track;
        } else {
            self.sender = None;
            self.last_track = None;
        }
    }
}

fn label(value: &str, fallback: &str) -> String {
    let value = value.trim();
    let value = if value.is_empty() { fallback } else { value };
    let mut end = value.len().min(128);
    while !value.is_char_boundary(end) {
        end -= 1;
    }
    value[..end].to_owned()
}

fn run(updates: mpsc::Receiver<Option<Playing>>) {
    let mut client: Option<DiscordIpcClient> = None;
    let mut playing: Option<Playing> = None;
    let mut pending = None;
    let mut covers = HashMap::<(String, String), (Instant, Option<String>)>::new();
    let mut next_lookup = Instant::now();

    loop {
        if let Some(update) = pending.take() {
            playing = update;
        } else if playing.is_none() {
            let Ok(update) = updates.recv() else { break };
            playing = update;
        } else {
            match updates.recv_timeout(Duration::from_secs(15)) {
                Ok(update) => playing = update,
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
        }
        if let Some(update) = updates.try_iter().last() {
            playing = update;
        }

        let Some(track) = &playing else {
            if let Some(mut connection) = client.take() {
                let _ = connection.clear_activity();
                let _ = connection.close();
            }
            continue;
        };

        if client.is_none()
            && let Ok(mut connection) = DiscordIpcClient::new(APP_ID)
            && connection.connect().is_ok()
        {
            client = Some(connection);
        }

        if let Some(connection) = &mut client {
            let mut timestamps = Timestamps::new().start(track.start);
            if track.duration > 0 {
                timestamps = timestamps.end(track.start + track.duration);
            }
            let title = label(&track.title, "Unknown track");
            let artist = label(&track.artist, "Unknown artist");
            let mut artwork = None;
            if track.lookup_cover {
                let key = (track.artist.clone(), track.title.clone());
                let cached = covers.get(&key).filter(|(checked, url)| {
                    url.is_some() || checked.elapsed() < Duration::from_secs(60)
                });
                if let Some((_, url)) = cached {
                    artwork = url.clone();
                } else if Instant::now() >= next_lookup {
                    next_lookup = Instant::now() + Duration::from_secs(1);
                    artwork = find_cover(&track.artist, &track.title);
                    if std::env::var_os("RUSTUNE_DISCORD_ART_DEBUG").is_some() {
                        eprintln!(
                            "Discord artwork lookup: {}",
                            artwork.as_deref().unwrap_or("no image found")
                        );
                    }
                    if covers.len() >= 256 {
                        covers.clear();
                    }
                    covers.insert(key, (Instant::now(), artwork.clone()));
                }
            }
            if let Some(update) = updates.try_iter().last() {
                pending = Some(update);
                continue;
            }
            let mut activity = Activity::new()
                .activity_type(ActivityType::Listening)
                .details(&title)
                .state(&artist)
                .timestamps(timestamps);
            if let Some(key) = &artwork {
                activity = activity.assets(Assets::new().large_image(key));
            }
            match connection
                .set_activity(activity)
                .and_then(|_| connection.recv())
            {
                Ok((_, reply))
                    if artwork.is_some()
                        && std::env::var_os("RUSTUNE_DISCORD_ART_DEBUG").is_some() =>
                {
                    if reply["evt"].as_str() == Some("ERROR") {
                        eprintln!("Discord artwork rejected: {}", reply["data"]["message"]);
                    } else {
                        eprintln!(
                            "Discord artwork reply: {}",
                            reply["data"]["assets"]["large_image"]
                        );
                    }
                }
                Ok(_) => {}
                Err(_) => client = None,
            }
        }
    }

    if let Some(mut connection) = client {
        let _ = connection.clear_activity();
        let _ = connection.close();
    }
}

fn find_cover(artist: &str, title: &str) -> Option<String> {
    fn quoted(text: &str) -> String {
        text.replace('\\', "\\\\").replace('"', "\\\"")
    }

    fn same(value: &serde_json::Value, expected: &str) -> bool {
        value
            .as_str()
            .is_some_and(|text| text.trim().to_lowercase() == expected.trim().to_lowercase())
    }

    let artist = artist.trim();
    let title = title.trim();
    if artist.is_empty() || title.is_empty() || artist == "Unknown artist" {
        return None;
    }

    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(3))
        .build();
    let query = format!(
        r#"recording:"{}" AND artist:"{}""#,
        quoted(title),
        quoted(artist)
    );
    let debug = std::env::var_os("RUSTUNE_DISCORD_ART_DEBUG").is_some();
    let search = || {
        agent
            .get("https://musicbrainz.org/ws/2/recording")
            .set("User-Agent", concat!("Rustune/", env!("CARGO_PKG_VERSION")))
            .query("query", &query)
            .query("fmt", "json")
            .query("limit", "6")
            .call()
    };
    let response = match search() {
        Err(ureq::Error::Status(503, _)) => {
            std::thread::sleep(Duration::from_secs(1));
            search()
        }
        result => result,
    }
    .map_err(|error| {
        if debug {
            eprintln!("Discord artwork MusicBrainz request failed: {error}");
        }
    })
    .ok()?;
    let data: serde_json::Value = serde_json::from_reader(response.into_reader()).ok()?;

    let deadline = Instant::now() + Duration::from_secs(10);
    let mut checked = std::collections::HashSet::new();
    for recording in data["recordings"].as_array()? {
        if !same(&recording["title"], title) {
            continue;
        }
        let Some(credits) = recording["artist-credit"].as_array() else {
            continue;
        };
        if !credits
            .iter()
            .any(|credit| same(&credit["name"], artist) || same(&credit["artist"]["name"], artist))
        {
            continue;
        }

        let Some(releases) = recording["releases"].as_array() else {
            continue;
        };
        for release in releases {
            let Some(id) = release["id"].as_str() else {
                continue;
            };
            if id.len() != 36 || !id.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-') {
                continue;
            }
            if checked.contains(id) {
                continue;
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            if checked.len() >= 6 || remaining.is_zero() {
                return None;
            }
            checked.insert(id);
            let url = format!("https://coverartarchive.org/release/{id}/front-250");
            let result = agent
                .head(&url)
                .timeout(remaining.min(Duration::from_secs(5)))
                .call();
            if debug && let Err(error) = &result {
                eprintln!("Discord artwork release {id} failed: {error}");
            }
            if let Ok(image) = result {
                let direct_url = image.get_url();
                if direct_url.starts_with("https://")
                    && image
                        .header("Content-Type")
                        .is_some_and(|kind| kind.starts_with("image/"))
                {
                    return Some(direct_url.to_owned());
                }
            }
        }
    }
    None
}
