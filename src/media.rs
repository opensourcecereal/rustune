use crate::player::Player;
use gpui::{AsyncApp, Context, Image, WeakEntity};
use mpris_server::{PlaybackStatus, Player as MediaPlayer, Time, TrackId};
use std::{
    hash::{Hash, Hasher},
    path::{Path, PathBuf},
    sync::{Arc, mpsc},
    time::Duration,
};

enum Command {
    Play,
    Pause,
    Toggle,
    Next,
    Previous,
    Stop,
    Seek(i64),
    SetPosition(TrackId, i64),
    Volume(f64),
}

#[derive(PartialEq, Eq)]
struct Track {
    path: PathBuf,
    title: String,
    artist: String,
    album: String,
    duration: Duration,
    cover: Option<Arc<Image>>,
}

fn track_id(path: &Path) -> TrackId {
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    path.hash(&mut hash);
    TrackId::try_from(format!("/local/mp3_player/track/{:016x}", hash.finish()))
        .expect("valid track object path")
}

pub(crate) fn start(cx: &Context<Player>) {
    cx.spawn(async move |this, cx| {
        if let Err(error) = run(this, cx).await {
            eprintln!("Desktop media controls: {error}");
        }
    })
    .detach();
}

async fn run(this: WeakEntity<Player>, cx: &mut AsyncApp) -> mpris_server::zbus::Result<()> {
    let media = MediaPlayer::builder("mp3_player")
        .identity("Local MP3 Player")
        .build()
        .await?;
    let (tx, rx) = mpsc::sync_channel(32);

    macro_rules! button {
        ($method:ident, $command:expr) => {{
            let tx = tx.clone();
            media.$method(move |_| {
                let _ = tx.try_send($command);
            });
        }};
    }
    button!(connect_play, Command::Play);
    button!(connect_pause, Command::Pause);
    button!(connect_play_pause, Command::Toggle);
    button!(connect_next, Command::Next);
    button!(connect_previous, Command::Previous);
    button!(connect_stop, Command::Stop);
    let seek = tx.clone();
    media.connect_seek(move |_, time| {
        let _ = seek.try_send(Command::Seek(time.as_micros()));
    });
    let position = tx.clone();
    media.connect_set_position(move |_, id, time| {
        let _ = position.try_send(Command::SetPosition(id.clone(), time.as_micros()));
    });
    media.connect_set_volume(move |_, volume| {
        let _ = tx.try_send(Command::Volume(volume));
    });
    let _server = cx.foreground_executor().spawn(media.run());

    let art = tempfile::Builder::new()
        .prefix("mp3-player-cover-")
        .tempdir_in("/tmp")
        .ok();
    let mut previous = None;
    let mut generation = 0;
    let mut artwork_number = 0;
    loop {
        let Ok((track, status, elapsed, sink_generation, can_play, has_sink, volume)) = this
            .update(cx, |player, cx| {
                for command in rx.try_iter().take(32) {
                    apply(player, command, cx);
                    cx.notify();
                }
                let track = player
                    .current
                    .and_then(|i| player.songs.get(i))
                    .map(|song| Track {
                        path: song.path.clone(),
                        title: song.title.clone(),
                        artist: song.artist.clone(),
                        album: song.album.clone(),
                        duration: song.duration,
                        cover: song.cover.clone(),
                    });
                let status = match &player.sink {
                    Some(sink) if !sink.empty() && sink.is_paused() => PlaybackStatus::Paused,
                    Some(sink) if !sink.empty() => PlaybackStatus::Playing,
                    _ => PlaybackStatus::Stopped,
                };
                (
                    track,
                    status,
                    player.position(),
                    player.sink_gen,
                    !player.songs.is_empty(),
                    player.sink.is_some(),
                    player.volume,
                )
            })
        else {
            break;
        };

        let elapsed = Time::from_micros(elapsed.as_micros() as i64);
        media.set_position(elapsed);
        if track != previous {
            artwork_number += 1;
            let metadata = media_metadata(
                track.as_ref(),
                art.as_ref().map(|dir| dir.path()),
                artwork_number,
            );
            media.set_metadata(metadata).await?;
            if let Some(dir) = &art {
                let _ = std::fs::remove_file(dir.path().join((artwork_number - 1).to_string()));
            }
        } else if has_sink && sink_generation != generation {
            media.seeked(elapsed).await?;
        }
        media.set_playback_status(status).await?;
        media.set_can_play(can_play).await?;
        media.set_can_pause(has_sink).await?;
        media
            .set_can_seek(has_sink && track.as_ref().is_some_and(|t| !t.duration.is_zero()))
            .await?;
        media.set_can_go_next(track.is_some()).await?;
        media.set_can_go_previous(track.is_some()).await?;
        media.set_volume(f64::from(volume)).await?;
        previous = track;
        generation = sink_generation;
        cx.background_executor()
            .timer(Duration::from_millis(200))
            .await;
    }
    Ok(())
}

fn apply(player: &mut Player, command: Command, cx: &mut Context<Player>) {
    let active = player
        .sink
        .as_ref()
        .is_some_and(|sink| !sink.is_paused() && !sink.empty());
    match command {
        Command::Play if !active => player.toggle(),
        Command::Pause if active => player.toggle(),
        Command::Toggle => player.toggle(),
        Command::Next => player.next(),
        Command::Previous => player.prev(),
        Command::Stop => player.stop_from_media_controls(),
        Command::Seek(offset) if player.sink.is_some() => {
            let delta = Duration::from_micros(offset.unsigned_abs());
            player.seek_relative(delta, offset < 0, cx);
        }
        Command::SetPosition(id, micros) if player.sink.is_some() && micros >= 0 => {
            player.invalidate_gapless();
            if let Some(song) = player.current.and_then(|i| player.songs.get(i)) {
                let position = Duration::from_micros(micros as u64);
                if id == track_id(&song.path) && position <= song.duration {
                    player.queue_seek(position, cx);
                }
            }
        }
        Command::Volume(volume) if volume.is_finite() => {
            player.set_volume(volume.clamp(0.0, 1.0) as f32);
            player.save_state();
        }
        _ => {}
    }
}

fn media_metadata(
    track: Option<&Track>,
    art_dir: Option<&Path>,
    number: u64,
) -> mpris_server::Metadata {
    let Some(track) = track else {
        return mpris_server::Metadata::new();
    };
    let mut details = mpris_server::Metadata::builder()
        .trackid(track_id(&track.path))
        .title(track.title.clone())
        .artist([track.artist.clone()])
        .album(track.album.clone())
        .length(Time::from_micros(track.duration.as_micros() as i64));

    if let (Some(dir), Some(cover)) = (art_dir, &track.cover) {
        let file = dir.join(number.to_string());
        if std::fs::write(&file, &cover.bytes).is_ok() {
            details = details.art_url(format!("file://{}", file.display()));
        }
    }
    details.build()
}
