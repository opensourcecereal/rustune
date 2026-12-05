#[cfg(windows)]
const FILE_MANAGER: &str = "explorer.exe";
#[cfg(not(windows))]
const FILE_MANAGER: &str = "xdg-open";

use crate::lyrics::{Lyrics, fetch_lyrics};
use crate::song::{Song, is_audio, read_cover_bytes};
use crate::{colors::cover_colors, gapless::Preset};
use gpui::{Bounds, Context, FocusHandle, Pixels, ScrollHandle};
use rodio::{OutputStream, OutputStreamHandle, Sink};
use serde_json::Value;
use std::{cell::Cell, rc::Rc};
use std::{
    collections::HashMap,
    fs::File,
    io::BufReader,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

const DEFAULT_COLORS: (u32, u32) = (0x6b4d94, 0x2a2142);

#[derive(Clone, Copy, PartialEq)]
pub enum Repeat {
    Off,
    Forever,
    Once,
    ReplayingOnce,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Tab {
    Queue,
    Playlists,
    Recent,
}

#[derive(Clone, Copy, PartialEq)]
pub enum CreateStep {
    Closed,
    Choose,
    Pick,
    Name,
}

// collects every audio file inside a folder (and its subfolders)
fn collect_audio(
    path: &std::path::Path,
    out: &mut Vec<PathBuf>,
    depth: usize,
    excluded: &[PathBuf],
) {
    if excluded.iter().any(|folder| path.starts_with(folder)) {
        return;
    }
    if path.is_dir() {
        if depth > 8 {
            return;
        }
        if let Ok(rd) = std::fs::read_dir(path) {
            for e in rd.flatten() {
                collect_audio(&e.path(), out, depth + 1, excluded);
            }
        }
    } else if is_audio(path) {
        out.push(path.to_path_buf());
    }
}

// where the saved playlist lives: ~/.config/mp3-player/state.json
fn state_file() -> Option<PathBuf> {
    #[cfg(windows)]
    let base = std::env::var_os("APPDATA").map(PathBuf::from)?;
    #[cfg(not(windows))]
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;
    Some(base.join("mp3-player").join("state.json"))
}

#[derive(Clone, Default)]
pub struct Edit {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub cover: Option<PathBuf>,
    pub no_cover: bool,
}

// reads a cover image file the user picked (png, jpg, gif or bmp)
fn load_cover_file(path: &std::path::Path) -> Option<std::sync::Arc<gpui::Image>> {
    let bytes = std::fs::read(path).ok()?;
    let ext = path.extension()?.to_str()?.to_lowercase();
    let fmt = match ext.as_str() {
        "png" => gpui::ImageFormat::Png,
        "jpg" | "jpeg" => gpui::ImageFormat::Jpeg,
        "gif" => gpui::ImageFormat::Gif,
        "bmp" => gpui::ImageFormat::Bmp,
        _ => return None,
    };
    Some(std::sync::Arc::new(gpui::Image::from_bytes(fmt, bytes)))
}

#[derive(Clone)]
pub struct ContextMenu {
    pub path: PathBuf,
    pub x: f32,
    pub y: f32,
    pub sub: bool,
}

#[derive(Clone)]
pub struct Settings {
    pub sidebar_on_start: bool,
    pub wayland_titlebar: bool,
    pub start_home: bool,
    pub waveform: bool,
    pub compact: bool,
    pub animations: bool,
    pub discord_rich_presence: bool,
    pub discord_cover_art: bool,
    pub replaygain: bool,
    pub seek_step: u32,
    pub count_after: u32,
    pub resume_last: bool,
    pub lyrics_online: bool,
    pub sync_note: bool,
    pub fixed_background: bool,
    pub warm_background: bool,
    pub theme_hue: u32,
    pub theme_intensity: u32,
    pub theme_brightness: u32,
    pub cover_darkness: u32,
    pub image_dimming: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            sidebar_on_start: true,
            wayland_titlebar: false,
            start_home: false,
            waveform: true,
            compact: false,
            animations: true,
            discord_rich_presence: false,
            discord_cover_art: false,
            replaygain: true,
            seek_step: 5,
            count_after: 30,
            resume_last: false,
            lyrics_online: true,
            sync_note: true,
            fixed_background: false,
            warm_background: true,
            theme_hue: 265,
            theme_intensity: 55,
            theme_brightness: 70,
            cover_darkness: 0,
            image_dimming: 50,
        }
    }
}

pub struct Player {
    pub(crate) added: HashMap<PathBuf, u64>,
    _stream: OutputStream,
    handle: OutputStreamHandle,
    pub sink: Option<Sink>,
    pub songs: Vec<Song>,
    pub(crate) removed_from_queue: Option<(usize, Song)>,
    pub current: Option<usize>,
    pub volume: f32,
    pub shuffle: bool,
    pub repeat: Repeat,
    pub show_sidebar: bool,
    pub seed: u64,
    pub colors: (u32, u32),
    pub pos_base: Duration,
    pub play_start: Option<Instant>,
    pub last_secs: u64,
    pub seek_drag: Option<f32>,
    pending_seek: Option<crate::seek::Request>,
    audio: Option<crate::gapless::Playback>,
    next_audio_request: Option<Arc<()>>,
    audio_replaygain: Arc<AtomicBool>,
    pub vol_drag: bool,
    pub query: String,
    pub focus_handle: FocusHandle,
    pub root_focus: FocusHandle,
    pub seek_bounds: Rc<Cell<Bounds<Pixels>>>,
    pub vol_bounds: Rc<Cell<Bounds<Pixels>>>,
    pub wave: Vec<f32>,
    pub wave_path: Option<PathBuf>,
    pub wave_prefetched: usize,
    pub lyric_scroll: ScrollHandle,
    pub lyric_last: Cell<Option<usize>>,
    pub lyric_anim: Cell<Option<(Instant, f32, f32)>>,
    pub tab: Tab,
    pub recent: Vec<PathBuf>,
    pub ctx: Option<Vec<PathBuf>>,
    pub favorites: Vec<PathBuf>,
    pub playlists: Vec<(String, Vec<PathBuf>)>,
    pub open_pl: Option<usize>,
    pub create: CreateStep,
    pub draft_songs: Vec<PathBuf>,
    pub draft_name: String,
    pub name_focus: FocusHandle,
    pub name_pending: bool,
    pub plays: HashMap<PathBuf, u32>,
    pub counted: bool,
    played_before_sink: Duration,
    pub show_home: bool,
    sidebar_motion: Option<(Instant, f32)>,
    pub edits: HashMap<PathBuf, Edit>,
    pub edit_path: Option<PathBuf>,
    pub edit_fields: [String; 7],
    pub(crate) edit_note: &'static str,
    pub(crate) track_options: HashMap<PathBuf, ([String; 4], Vec<(String, u64)>)>,
    pub edit_idx: usize,
    pub edit_caret: usize,
    pub edit_anchor: usize,
    pub edit_cover: Option<PathBuf>,
    pub edit_no_cover: bool,
    pub edit_preview: Option<std::sync::Arc<gpui::Image>>,
    pub edit_focus: FocusHandle,
    pub edit_pending: bool,
    pub menu: Option<ContextMenu>,
    pub settings_open: bool,
    pub(crate) setup: Option<crate::setup::Setup>,
    pub(crate) setup_complete: bool,
    pub(crate) music_folders: Vec<PathBuf>,
    pub(crate) excluded_folders: Vec<PathBuf>,
    pub(crate) storage_note: String,
    pub(crate) storage_scanning: bool,
    scan_on_start: bool,
    pub(crate) wallpaper_path: Option<PathBuf>,
    pub(crate) wallpaper: Option<crate::wallpaper::Wallpaper>,
    pub(crate) retired_video_frames: Vec<std::sync::Arc<gpui::RenderImage>>,
    pub(crate) theme_slider_preview: Option<(&'static str, f32)>,
    pub(crate) theme_drag: Option<(&'static str, Bounds<Pixels>)>,
    pub settings_section: usize,
    pub settings_query: String,
    pub settings_focus: FocusHandle,
    pub settings_pending: bool,
    pub show_shortcuts: bool,
    pub settings_note: String,
    pub cfg: Settings,
    pub last_song: Option<PathBuf>,
    pub(crate) audio_output: Option<String>,
    pause_on_disconnect: bool,
    headphones_active: bool,
    audio_check_after: Instant,
    audio_check_running: bool,
    remember_position: bool,
    restored_position: Duration,
    sleep_mode: usize,
    sleep_minutes: u32,
    pub(crate) timing_input: Option<(&'static str, String)>,
    sleep_deadline: Option<Instant>,
    pub sink_gen: u32,
    discord_presence: crate::discord_presence::Presence,
    pub stall_ref: Option<(Instant, Duration, u32)>,
    pub last_recover: Option<Instant>,
    pub wave_cache: HashMap<PathBuf, Vec<f32>>,
    pub show_lyrics: bool,
    pub lyrics: Lyrics,
    pub lyrics_path: Option<PathBuf>,
    pub lyrics_cache: HashMap<PathBuf, Lyrics>,
    lyrics_cache_epoch: u64,
    pub last_line: Option<usize>,
}

impl Player {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let (stream, handle) = OutputStream::try_default().expect("no audio device");
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(12345)
            | 1;
        let mut player = Self {
            added: HashMap::new(),
            _stream: stream,
            handle,
            sink: None,
            songs: vec![],
            removed_from_queue: None,
            current: None,
            volume: 0.7,
            shuffle: false,
            repeat: Repeat::Off,
            show_sidebar: true,
            seed,
            colors: DEFAULT_COLORS,
            pos_base: Duration::ZERO,
            play_start: None,
            last_secs: 0,
            seek_drag: None,
            pending_seek: None,
            audio: None,
            next_audio_request: None,
            audio_replaygain: Arc::default(),
            vol_drag: false,
            query: String::new(),
            focus_handle: cx.focus_handle(),
            root_focus: cx.focus_handle(),
            seek_bounds: Rc::new(Cell::new(Bounds::default())),
            vol_bounds: Rc::new(Cell::new(Bounds::default())),
            wave: vec![],
            wave_path: None,
            wave_prefetched: 0,
            lyric_scroll: ScrollHandle::new(),
            lyric_last: Cell::new(None),
            lyric_anim: Cell::new(None),
            tab: Tab::Queue,
            recent: vec![],
            ctx: None,
            favorites: vec![],
            playlists: vec![],
            open_pl: None,
            create: CreateStep::Closed,
            draft_songs: vec![],
            draft_name: String::new(),
            name_focus: cx.focus_handle(),
            name_pending: false,
            plays: HashMap::new(),
            counted: false,
            played_before_sink: Duration::ZERO,
            show_home: false,
            sidebar_motion: None,
            edits: HashMap::new(),
            edit_path: None,
            edit_fields: Default::default(),
            edit_note: "",
            track_options: HashMap::new(),
            edit_idx: 0,
            edit_caret: 0,
            edit_anchor: 0,
            edit_cover: None,
            edit_no_cover: false,
            edit_preview: None,
            edit_focus: cx.focus_handle(),
            edit_pending: false,
            menu: None,
            settings_open: false,
            setup: Some(crate::setup::Setup::default()),
            setup_complete: false,
            music_folders: Vec::new(),
            excluded_folders: Vec::new(),
            storage_note: String::new(),
            storage_scanning: false,
            scan_on_start: true,
            wallpaper_path: None,
            wallpaper: None,
            retired_video_frames: Vec::new(),
            theme_drag: None,
            theme_slider_preview: None,
            settings_section: 0,
            settings_query: String::new(),
            settings_focus: cx.focus_handle(),
            settings_pending: false,
            show_shortcuts: false,
            settings_note: String::new(),
            cfg: Settings::default(),
            last_song: None,
            audio_output: None,
            pause_on_disconnect: false,
            headphones_active: false,
            audio_check_after: Instant::now(),
            audio_check_running: false,
            remember_position: false,
            restored_position: Duration::ZERO,
            sleep_mode: 0,
            sleep_minutes: 15,
            timing_input: None,
            sleep_deadline: None,
            sink_gen: 0,
            discord_presence: crate::discord_presence::Presence::default(),
            stall_ref: None,
            last_recover: None,
            wave_cache: HashMap::new(),
            show_lyrics: false,
            lyrics: Lyrics::Idle,
            lyrics_path: None,
            lyrics_cache: HashMap::new(),
            lyrics_cache_epoch: 0,
            last_line: None,
        };
        player.load_state();
        if player.setup_complete {
            player.setup = None;
        }
        player.apply_startup();
        if player.scan_on_start && !player.music_folders.is_empty() {
            player.scan_music_folders(cx);
        }
        player
    }

    // ---------- automatic saving / loading ----------

    pub fn save_state(&self) {
        let Some(file) = state_file() else { return };
        if let Some(dir) = file.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let paths: Vec<String> = self
            .songs
            .iter()
            .map(|s| s.path.to_string_lossy().to_string())
            .collect();
        let repeat = match self.repeat {
            Repeat::Off => 0,
            Repeat::Forever => 1,
            Repeat::Once => 2,
            Repeat::ReplayingOnce => 3,
        };
        let recent: Vec<String> = self
            .recent
            .iter()
            .map(|p| p.to_string_lossy().to_string())
            .collect();
        let favs: Vec<String> = self
            .favorites
            .iter()
            .map(|p| p.to_string_lossy().to_string())
            .collect();
        let pls: Vec<Value> = self
            .playlists
            .iter()
            .map(|(n, ps)| {
                let songs: Vec<String> =
                    ps.iter().map(|p| p.to_string_lossy().to_string()).collect();
                serde_json::json!({ "name": n, "songs": songs })
            })
            .collect();
        let plays: HashMap<String, u32> = self
            .plays
            .iter()
            .map(|(p, c)| (p.to_string_lossy().to_string(), *c))
            .collect();
        let edits_json: serde_json::Map<String, Value> = self
            .edits
            .iter()
            .map(|(p, e)| {
                (
                    p.to_string_lossy().to_string(),
                    serde_json::json!({
                        "title": e.title,
                        "artist": e.artist,
                        "album": e.album,
                        "cover": e.cover.as_ref().map(|c| c.to_string_lossy().to_string()),
                        "no_cover": e.no_cover,
                    }),
                )
            })
            .collect();
        let c = &self.cfg;
        let settings_json = serde_json::json!({
            "sidebar_on_start": c.sidebar_on_start,
            "wayland_titlebar": c.wayland_titlebar,
            "start_home": c.start_home,
            "waveform": c.waveform,
            "compact": c.compact,
            "animations": c.animations,
            "discord_rich_presence": c.discord_rich_presence,
            "discord_cover_art": c.discord_cover_art,
            "replaygain": c.replaygain,
            "seek_step": c.seek_step,
            "count_after": c.count_after,
            "sleep_minutes": self.sleep_minutes,
            "resume_last": c.resume_last,
            "lyrics_online": c.lyrics_online,
            "sync_note": c.sync_note,
            "fixed_background": c.fixed_background,
            "warm_background": c.warm_background,
            "theme_hue": c.theme_hue,
            "theme_intensity": c.theme_intensity,
            "theme_brightness": c.theme_brightness,
            "cover_darkness": c.cover_darkness,
            "image_dimming": c.image_dimming,
        });
        let last_song: Option<String> = self
            .last_song
            .as_ref()
            .map(|p| p.to_string_lossy().to_string());
        let v = serde_json::json!({
            "songs": paths,
            "volume": self.volume,
            "shuffle": self.shuffle,
            "repeat": repeat,
            "recent": recent,
            "favorites": favs,
            "playlists": pls,
            "plays": plays,
            "added": self.added.iter().map(|(path, index)| (path.to_string_lossy(), *index))
                .collect::<HashMap<_, _>>(),
            "edits": edits_json,
            "track_options": self.track_options.iter()
                .map(|(path, options)| (path.to_string_lossy(), options)).collect::<HashMap<_, _>>(),
            "settings": settings_json,
            "last_song": last_song,
            "setup_complete": self.setup_complete,
            "audio_output": self.audio_output,
            "pause_on_disconnect": self.pause_on_disconnect,
            "remember_position": self.remember_position,
            "last_position_ms": if self.current.is_some() {
                self.position().as_millis() as u64
            } else {
                self.restored_position.as_millis() as u64
            },
            "music_folders": self.music_folders.iter()
                .map(|path| path.to_string_lossy()).collect::<Vec<_>>(),
            "scan_music_at_start": self.scan_on_start,
            "excluded_folders": self.excluded_folders.iter()
                .map(|path| path.to_string_lossy()).collect::<Vec<_>>(),
            "wallpaper": self.wallpaper_path.as_ref().map(|path| path.to_string_lossy()),
        });
        let _ = std::fs::write(file, serde_json::to_string_pretty(&v).unwrap_or_default());
    }

    fn load_state(&mut self) {
        let Some(file) = state_file() else { return };
        let Ok(text) = std::fs::read_to_string(file) else {
            return;
        };
        let Ok(v) = serde_json::from_str::<Value>(&text) else {
            return;
        };
        if let Some(options) = v["track_options"].as_object() {
            self.track_options
                .extend(options.iter().filter_map(|(path, options)| {
                    Some((
                        PathBuf::from(path),
                        serde_json::from_value(options.clone()).ok()?,
                    ))
                }));
        }
        self.cfg.warm_background = false;
        self.setup_complete = v["setup_complete"].as_bool().unwrap_or(true);
        if let Some(obj) = v["edits"].as_object() {
            for (k, e) in obj {
                let ed = Edit {
                    title: e["title"].as_str().unwrap_or("").to_string(),
                    artist: e["artist"].as_str().unwrap_or("").to_string(),
                    album: e["album"].as_str().unwrap_or("").to_string(),
                    cover: e["cover"]
                        .as_str()
                        .map(PathBuf::from)
                        .filter(|p| p.exists()),
                    no_cover: e["no_cover"].as_bool().unwrap_or(false),
                };
                self.edits.insert(PathBuf::from(k), ed);
            }
        }
        if let Some(o) = v["settings"].as_object() {
            let d = Settings::default();
            let b = |k: &str, def: bool| o.get(k).and_then(|x| x.as_bool()).unwrap_or(def);
            let n = |k: &str, def: u32| {
                o.get(k)
                    .and_then(|x| x.as_u64())
                    .map(|x| x as u32)
                    .unwrap_or(def)
            };
            self.cfg = Settings {
                sidebar_on_start: b("sidebar_on_start", d.sidebar_on_start),
                wayland_titlebar: b("wayland_titlebar", d.wayland_titlebar),
                start_home: b("start_home", d.start_home),
                waveform: b("waveform", d.waveform),
                compact: b("compact", d.compact),
                animations: b("animations", d.animations),
                discord_rich_presence: b("discord_rich_presence", d.discord_rich_presence),
                discord_cover_art: b("discord_cover_art", d.discord_cover_art),
                replaygain: b("replaygain", d.replaygain),
                seek_step: n("seek_step", d.seek_step).clamp(1, 60),
                count_after: n("count_after", d.count_after).clamp(1, 180),
                resume_last: b("resume_last", d.resume_last),
                lyrics_online: b("lyrics_online", d.lyrics_online),
                sync_note: b("sync_note", d.sync_note),
                fixed_background: b("fixed_background", d.fixed_background),
                warm_background: b("warm_background", false),
                theme_hue: n("theme_hue", d.theme_hue).min(359),
                theme_intensity: n("theme_intensity", d.theme_intensity).min(100),
                theme_brightness: n("theme_brightness", d.theme_brightness).min(100),
                cover_darkness: n("cover_darkness", d.cover_darkness).min(100),
                image_dimming: n("image_dimming", d.image_dimming).min(100),
            };
        }
        self.sleep_minutes = v["settings"]["sleep_minutes"]
            .as_u64()
            .unwrap_or(15)
            .clamp(1, 180) as u32;
        self.last_song = v["last_song"].as_str().map(PathBuf::from);
        self.audio_output = v["audio_output"].as_str().map(str::to_owned);
        self.pause_on_disconnect = v["pause_on_disconnect"].as_bool().unwrap_or(false);
        self.remember_position = v["remember_position"].as_bool().unwrap_or(false);
        self.restored_position = Duration::from_millis(v["last_position_ms"].as_u64().unwrap_or(0));
        self.scan_on_start = v["scan_music_at_start"].as_bool().unwrap_or(true);
        if let Some(folders) = v["excluded_folders"].as_array() {
            self.excluded_folders = folders
                .iter()
                .filter_map(Value::as_str)
                .map(PathBuf::from)
                .collect();
        }
        if let Some(folders) = v["music_folders"].as_array() {
            self.music_folders = folders
                .iter()
                .filter_map(Value::as_str)
                .map(PathBuf::from)
                .collect();
        }
        self.wallpaper_path = v["wallpaper"].as_str().map(PathBuf::from);
        self.wallpaper = self
            .wallpaper_path
            .as_deref()
            .and_then(crate::wallpaper::Wallpaper::load);
        if let Some(added) = v["added"].as_object() {
            self.added.extend(
                added
                    .iter()
                    .filter_map(|(path, index)| Some((PathBuf::from(path), index.as_u64()?))),
            );
        }
        if let Some(arr) = v["songs"].as_array() {
            for p in arr.iter().filter_map(|x| x.as_str()) {
                let pb = PathBuf::from(p);
                if pb.exists() {
                    let song = self.make_song(pb);
                    self.songs.push(song);
                }
            }
        }
        if let Some(vol) = v["volume"].as_f64() {
            self.volume = (vol as f32).clamp(0.0, 1.0);
        }
        self.shuffle = v["shuffle"].as_bool().unwrap_or(false);
        if let Some(arr) = v["recent"].as_array() {
            self.recent = arr
                .iter()
                .filter_map(|x| x.as_str())
                .map(PathBuf::from)
                .filter(|p| p.exists())
                .collect();
        }
        if let Some(arr) = v["favorites"].as_array() {
            self.favorites = arr
                .iter()
                .filter_map(|x| x.as_str())
                .map(PathBuf::from)
                .filter(|p| p.exists())
                .collect();
        }
        if let Some(arr) = v["playlists"].as_array() {
            for item in arr {
                let name = item["name"].as_str().unwrap_or("Playlist").to_string();
                let songs: Vec<PathBuf> = item["songs"]
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .filter_map(|x| x.as_str())
                            .map(PathBuf::from)
                            .filter(|p| p.exists())
                            .collect()
                    })
                    .unwrap_or_default();
                self.playlists.push((name, songs));
            }
        }
        if let Some(obj) = v["plays"].as_object() {
            for (k, c) in obj {
                if let Some(n) = c.as_u64() {
                    let p = PathBuf::from(k);
                    if p.exists() {
                        self.plays.insert(p, n as u32);
                    }
                }
            }
        }
        self.repeat = match v["repeat"].as_u64() {
            Some(1) => Repeat::Forever,
            Some(2) => Repeat::Once,
            Some(3) => Repeat::ReplayingOnce,
            _ => Repeat::Off,
        };
    }

    // ---------- playlist editing ----------

    fn current_path(&self) -> Option<PathBuf> {
        self.current
            .and_then(|i| self.songs.get(i))
            .map(|s| s.path.clone())
    }

    // after the list changed order, find the playing song again
    fn reindex(&mut self, cur: Option<PathBuf>) {
        self.current = cur.and_then(|p| self.songs.iter().position(|s| s.path == p));
    }

    fn record_import(&mut self, path: &std::path::Path) {
        if !self.added.contains_key(path) {
            let next = self
                .added
                .values()
                .copied()
                .max()
                .unwrap_or(0)
                .saturating_add(1);
            self.added.insert(path.to_path_buf(), next);
        }
    }

    pub fn add_songs(&mut self, paths: Vec<PathBuf>) {
        self.invalidate_gapless();
        for p in paths {
            if !is_audio(&p) || self.songs.iter().any(|s| s.path == p) {
                continue;
            }
            self.record_import(&p);
            let song = self.make_song(p);
            self.songs.push(song);
        }
        self.save_state();
    }

    pub(crate) fn scan_music_folders(&mut self, cx: &mut Context<Self>) {
        if self.storage_scanning {
            return;
        }
        if self.music_folders.is_empty() {
            self.storage_note = "Add a music folder first.".into();
            cx.notify();
            return;
        }
        self.storage_scanning = true;
        self.storage_note = "Scanning music folders…".into();
        cx.notify();

        let folders = self.music_folders.clone();
        let excluded = self.excluded_folders.clone();
        let known: std::collections::HashSet<_> =
            self.songs.iter().map(|song| song.path.clone()).collect();
        cx.spawn(async move |this, cx| {
            let songs = cx
                .background_executor()
                .spawn(async move {
                    let mut found = Vec::new();
                    for folder in folders {
                        collect_audio(&folder, &mut found, 0, &excluded);
                    }
                    found.sort();
                    found.dedup();
                    found
                        .into_iter()
                        .filter(|path| !known.contains(path) && path.is_file())
                        .map(Song::from_path)
                        .collect::<Vec<_>>()
                })
                .await;

            this.update(cx, |this, cx| {
                this.invalidate_gapless();
                let before = this.songs.len();
                for mut song in songs {
                    if this
                        .music_folders
                        .iter()
                        .any(|folder| song.path.starts_with(folder))
                        && !this
                            .excluded_folders
                            .iter()
                            .any(|folder| song.path.starts_with(folder))
                        && !this.songs.iter().any(|saved| saved.path == song.path)
                    {
                        this.apply_edit_to(&mut song);
                        this.record_import(&song.path);
                        this.songs.push(song);
                    }
                }
                let added = this.songs.len() - before;
                this.storage_scanning = false;
                this.storage_note = format!("Scan complete. New tracks added: {added}.");
                if added > 0 {
                    this.save_state();
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(crate) fn clear_storage_item(&mut self, key: &str) -> String {
        match key {
            "wave_cache" => {
                if let Err(error) = crate::waveform::clear_cache() {
                    return format!("Could not clear the waveform cache: {error}");
                }
                self.wave_cache.clear();
                if self.wave.is_empty() {
                    self.wave_path = None;
                }
                "Waveform cache cleared."
            }
            "lyrics_cache" => {
                self.lyrics_cache_epoch = self.lyrics_cache_epoch.wrapping_add(1);
                self.lyrics_cache.clear();
                if matches!(self.lyrics, Lyrics::Loading) {
                    self.lyrics_path = None;
                }
                "Lyrics cache cleared."
            }
            "play_counts" => {
                self.plays.clear();
                self.save_state();
                "Play counts cleared."
            }
            _ => {
                self.recent.clear();
                self.save_state();
                "Recently played cleared."
            }
        }
        .into()
    }

    pub(crate) fn export_library(&self, path: &std::path::Path) -> Result<(), String> {
        use std::io::Write;

        let paths = |songs: &[PathBuf]| {
            songs
                .iter()
                .map(|p| p.to_string_lossy().into_owned())
                .collect::<Vec<_>>()
        };
        let playlists: Vec<_> = self
            .playlists
            .iter()
            .map(|(name, songs)| serde_json::json!({ "name": name, "songs": paths(songs) }))
            .collect();
        let backup = serde_json::json!({
            "format": "mp3-player-library-v1",
            "playlists": playlists,
            "favorites": paths(&self.favorites),
        });
        let data = serde_json::to_vec_pretty(&backup).map_err(|e| e.to_string())?;
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)
            .map_err(|e| e.to_string())?;
        file.write_all(&data).map_err(|e| e.to_string())
    }

    pub(crate) fn import_library(&mut self, path: &std::path::Path) -> Result<(), String> {
        fn backup_paths(value: &Value) -> Option<Vec<PathBuf>> {
            let mut paths = value
                .as_array()?
                .iter()
                .map(|item| item.as_str().map(PathBuf::from))
                .collect::<Option<Vec<_>>>()?;
            paths.retain(|p| p.is_absolute() && is_audio(p) && p.is_file());
            Some(paths)
        }
        fn merge_paths(target: &mut Vec<PathBuf>, incoming: Vec<PathBuf>) {
            for path in incoming {
                if !target.contains(&path) {
                    target.push(path);
                }
            }
        }

        let file = File::open(path).map_err(|e| e.to_string())?;
        let backup: Value =
            serde_json::from_reader(BufReader::new(file)).map_err(|e| e.to_string())?;
        let invalid = || "This file isn’t a valid MP3 Player library backup.".to_string();
        if backup["format"].as_str() != Some("mp3-player-library-v1") {
            return Err(invalid());
        }
        let favorites = backup_paths(&backup["favorites"]).ok_or_else(invalid)?;
        let playlists = backup["playlists"]
            .as_array()
            .ok_or_else(invalid)?
            .iter()
            .map(|item| {
                Some((
                    item["name"].as_str()?.to_string(),
                    backup_paths(&item["songs"])?,
                ))
            })
            .collect::<Option<Vec<_>>>()
            .ok_or_else(invalid)?;

        merge_paths(&mut self.favorites, favorites);
        for (name, songs) in playlists {
            if let Some((_, existing)) = self.playlists.iter_mut().find(|(saved, _)| saved == &name)
            {
                merge_paths(existing, songs);
            } else {
                let mut tracks = Vec::new();
                merge_paths(&mut tracks, songs);
                self.playlists.push((name, tracks));
            }
        }
        self.save_state();
        Ok(())
    }

    pub(crate) fn open_app_folder(&mut self) {
        let opened = state_file().and_then(|file| {
            let dir = file.parent()?;
            std::fs::create_dir_all(dir).ok()?;
            std::process::Command::new(FILE_MANAGER)
                .arg(dir)
                .spawn()
                .ok()
        });
        if opened.is_none() {
            self.storage_note = "Could not open the app folder.".into();
        }
    }

    pub fn add_folders(&mut self, dirs: Vec<PathBuf>) {
        self.add_songs(Self::audio_paths_in_folders(dirs));
    }

    pub(crate) fn audio_paths_in_folders(dirs: Vec<PathBuf>) -> Vec<PathBuf> {
        let mut found = Vec::new();
        for d in dirs {
            collect_audio(&d, &mut found, 0, &[]);
        }
        found.sort();
        found
    }

    pub fn move_song(&mut self, from: usize, to: usize) {
        self.invalidate_gapless();
        let n = self.songs.len();
        if from == to || from >= n || to >= n {
            return;
        }
        if let Some(order) = &mut self.ctx {
            let from_path = &self.songs[from].path;
            let to_path = &self.songs[to].path;
            if let (Some(from), Some(to)) = (
                order.iter().position(|path| path == from_path),
                order.iter().position(|path| path == to_path),
            ) {
                let path = order.remove(from);
                order.insert(to, path);
                return;
            }
        }
        let cur = self.current_path();
        let song = self.songs.remove(from);
        self.songs.insert(to, song);
        self.reindex(cur);
        self.save_state();
    }

    pub fn remove_song(&mut self, i: usize) {
        self.invalidate_gapless();
        if i >= self.songs.len() {
            return;
        }
        let cur = self.current_path();
        if self.current == Some(i) {
            self.count_play_if_ready();
        }
        let removed = self.songs.remove(i);
        if cur.as_ref() == Some(&removed.path) {
            self.pending_seek = None;
            self.audio = None;
            if let Some(old) = self.sink.take() {
                old.stop();
            }
            self.current = None;
            self.pos_base = Duration::ZERO;
            self.play_start = None;
            self.colors = DEFAULT_COLORS;
        } else {
            self.reindex(cur);
        }
        self.removed_from_queue = Some((i, removed));
        self.save_state();
    }

    pub(crate) fn undo_queue_removal(&mut self) {
        let Some((index, song)) = self.removed_from_queue.take() else {
            return;
        };
        if self.songs.iter().any(|queued| queued.path == song.path) {
            return;
        }
        self.invalidate_gapless();
        let current = self.current_path();
        self.songs.insert(index.min(self.songs.len()), song);
        self.reindex(current);
        self.save_state();
    }

    // ---------- playback ----------

    fn random(&mut self, n: usize) -> usize {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 7;
        self.seed ^= self.seed << 17;
        (self.seed % n as u64) as usize
    }

    pub fn current_duration(&self) -> Duration {
        self.current
            .and_then(|i| self.songs.get(i))
            .map(|s| s.duration)
            .unwrap_or_default()
    }

    pub fn position(&self) -> Duration {
        let mut p = self.pos_base
            + self.audio.as_ref().map_or_else(
                || self.play_start.map(|t| t.elapsed()).unwrap_or_default(),
                |audio| audio.elapsed_on_timeline(),
            );
        let d = self.current_duration();
        if !d.is_zero() {
            p = p.min(d);
        }
        p
    }

    pub fn current_line(&self) -> Option<usize> {
        if let Lyrics::Synced(lines) = &self.lyrics {
            let pos = self.position();
            let n = lines.partition_point(|(t, _)| *t <= pos);
            if n == 0 { None } else { Some(n - 1) }
        } else {
            None
        }
    }

    pub fn play_index(&mut self, i: usize) {
        self.load_track(i, false);
    }

    fn load_track(&mut self, i: usize, paused: bool) {
        self.invalidate_gapless();
        self.pending_seek = None;
        let Some(song) = self.songs.get(i) else {
            return;
        };
        let path = song.path.clone();
        let gain = song.gain;
        let preset = self.preset(&path, song.duration);
        let pos = preset.start;
        let Some(source) = crate::gapless::open_at(&path, pos, preset, None) else {
            // A failed automatic advance must leave the finished sink cleared.
            if self.sink.as_ref().is_some_and(Sink::empty) {
                self.sink = None;
                self.audio = None;
                self.play_start = None;
            }
            return;
        };
        self.count_play_if_ready();
        if !self.install_audio(source, gain, pos, preset) {
            if self.sink.as_ref().is_some_and(Sink::empty) {
                self.sink = None;
                self.audio = None;
                self.play_start = None;
            }
            return;
        }
        if self.current != Some(i) && self.repeat == Repeat::ReplayingOnce {
            self.repeat = Repeat::Off;
        }
        self.activate_track(i, path, pos);
        if !paused && let Some(sink) = &self.sink {
            sink.play();
            self.play_start = Some(Instant::now());
        }
        self.save_state();
    }

    fn activate_track(&mut self, i: usize, path: PathBuf, offset: Duration) {
        self.current = Some(i);
        self.pos_base = offset;
        self.play_start = self
            .sink
            .as_ref()
            .filter(|sink| !sink.is_paused())
            .map(|_| Instant::now());
        self.sink_gen = self.sink_gen.wrapping_add(1);
        self.last_secs = 0;
        self.counted = false;
        self.played_before_sink = Duration::ZERO;
        self.colors = self
            .cover_bytes_for(&path)
            .and_then(|b| cover_colors(&b))
            .unwrap_or(DEFAULT_COLORS);
        self.last_song = Some(path.clone());
        self.recent.retain(|p| p != &path);
        self.recent.insert(0, path);
        self.recent.truncate(50);
    }

    // plays a song by its file path (adds it to the queue first if it isn't there)
    pub fn play_path(&mut self, path: PathBuf) {
        if self.songs.iter().all(|s| s.path != path) {
            self.add_songs(vec![path.clone()]);
        }
        if let Some(i) = self.songs.iter().position(|s| s.path == path) {
            self.play_index(i);
        }
    }

    fn preset(&self, path: &std::path::Path, duration: Duration) -> Preset {
        self.track_options
            .get(path)
            .and_then(|(fields, _)| Preset::from_fields(fields, duration))
            .unwrap_or_default()
    }

    fn seek_destination(&self, position: Duration) -> Option<(PathBuf, Duration, Preset)> {
        let song = self.songs.get(self.current?)?;
        let preset = self.preset(&song.path, song.duration);
        Some((
            song.path.clone(),
            preset.seek(position, song.duration),
            preset,
        ))
    }

    pub(crate) fn seek_target_position(&self) -> Duration {
        self.pending_seek
            .as_ref()
            .map_or_else(|| self.position(), |request| request.position)
    }

    pub fn seek_to(&mut self, pos: Duration) {
        self.invalidate_gapless();
        self.pending_seek = None;
        let Some((path, pos, preset)) = self.seek_destination(pos) else {
            return;
        };
        let paused = self.sink.as_ref().is_some_and(|sink| sink.is_paused());
        if let Some(source) = crate::gapless::open_at(&path, pos, preset, None) {
            self.install_seek(source, pos, paused, preset);
        }
    }

    pub(crate) fn seek_relative(
        &mut self,
        delta: Duration,
        backwards: bool,
        cx: &mut Context<Self>,
    ) {
        self.invalidate_gapless();
        if self.sink.is_none() {
            return;
        }
        let position = self.seek_target_position();
        let target = if backwards {
            position.saturating_sub(delta)
        } else {
            position.saturating_add(delta)
        };
        self.queue_seek(target, cx);
    }

    pub(crate) fn queue_seek(&mut self, pos: Duration, cx: &mut Context<Self>) {
        self.invalidate_gapless();
        let Some((path, pos, preset)) = self.seek_destination(pos) else {
            return;
        };
        let generation = self.sink_gen;
        let cancelled = Arc::new(AtomicBool::new(false));
        self.pending_seek = Some(crate::seek::Request {
            position: pos,
            cancelled: cancelled.clone(),
        });
        let worker_flag = cancelled.clone();
        let worker_path = path.clone();
        cx.notify();

        cx.spawn(async move |this, cx| {
            let source = cx
                .background_executor()
                .spawn(async move {
                    crate::gapless::open_at(&worker_path, pos, preset, Some(worker_flag))
                })
                .await;
            this.update(cx, |this, cx| {
                if !this
                    .pending_seek
                    .as_ref()
                    .is_some_and(|request| Arc::ptr_eq(&request.cancelled, &cancelled))
                {
                    return;
                }
                this.pending_seek = None;
                if this.sink_gen == generation && this.current_path().as_ref() == Some(&path) {
                    if let Some(source) = source {
                        let paused = this.sink.as_ref().is_some_and(|sink| sink.is_paused());
                        this.install_seek(source, pos, paused, preset);
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn install_seek(
        &mut self,
        source: crate::gapless::Opened,
        pos: Duration,
        paused: bool,
        preset: Preset,
    ) {
        let gain = self
            .current
            .and_then(|i| self.songs.get(i))
            .map_or(1.0, |song| song.gain);
        let played = self.audio_position();
        if !self.install_audio(source, gain, pos, preset) {
            return;
        }
        self.played_before_sink += played;
        self.sink_gen = self.sink_gen.wrapping_add(1);
        self.pos_base = pos;
        self.play_start = None;
        if !paused && let Some(sink) = &self.sink {
            sink.play();
            self.play_start = Some(Instant::now());
        }
        if self.remember_position {
            self.save_state();
        }
    }

    pub fn commit_seek(&mut self, cx: &mut Context<Self>) {
        if let Some(fraction) = self.seek_drag.take() {
            let duration = self.current_duration();
            if !duration.is_zero() {
                self.queue_seek(duration.mul_f32(fraction.clamp(0.0, 1.0)), cx);
            }
        }
    }

    fn install_audio(
        &mut self,
        source: crate::gapless::Opened,
        gain: f32,
        pos: Duration,
        preset: Preset,
    ) -> bool {
        use crate::gapless::{Format, Playback, Track};

        let (source, tail) = source;
        let format = Format::from_source(&source);
        let Some(track) = Track::new(source, format, gain) else {
            return false;
        };
        let track = track.with_preset(format, pos, preset, tail);
        let Ok(sink) = Sink::try_new(&self.handle) else {
            return false;
        };
        self.audio_replaygain
            .store(self.cfg.replaygain, Ordering::Relaxed);
        let (playback, source) = Playback::new(track, format, self.audio_replaygain.clone());
        sink.pause();
        sink.set_volume(self.volume);
        sink.append(source);
        if let Some(old) = self.sink.replace(sink) {
            old.stop();
        }
        self.audio = Some(playback);
        true
    }

    fn audio_position(&self) -> Duration {
        self.audio
            .as_ref()
            .map_or(Duration::ZERO, |audio| audio.position())
    }

    pub fn set_volume(&mut self, level: f32) {
        self.volume = level;
        self.audio_replaygain
            .store(self.cfg.replaygain, Ordering::Relaxed);
        if let Some(sink) = &self.sink {
            sink.set_volume(level);
        }
    }

    pub fn toggle(&mut self) {
        self.settle_gapless(false);
        let paused = self.sink.as_ref().map(|s| s.is_paused());
        match paused {
            Some(true) => {
                if let Some(s) = &self.sink {
                    s.play();
                }
                self.play_start = Some(Instant::now());
            }
            Some(false) => {
                let p = self.position();
                if let Some(s) = &self.sink {
                    s.pause();
                }
                if self.audio.is_none() {
                    self.pos_base = p;
                }
                self.play_start = None;
                if self.remember_position {
                    self.save_state();
                }
            }
            None => {
                if let Some(i) = self.current {
                    self.play_index(i);
                } else if !self.songs.is_empty() {
                    self.play_index(0);
                }
            }
        }
    }

    // when playing from the Recent tab: finds the neighbour in that saved order.
    // None = no Recent order active; Some(None) = reached the end; Some(Some(j)) = queue index to play
    fn ctx_step(&mut self, forward: bool) -> Option<Option<usize>> {
        let ctx = self.ctx.clone()?;
        let cur = self.current_path()?;
        let pos = ctx.iter().position(|p| *p == cur)?;
        let len = ctx.len();
        if self.shuffle && forward && len > 1 {
            let mut r = self.random(len);
            if r == pos {
                r = (r + 1) % len;
            }
            return Some(self.songs.iter().position(|s| s.path == ctx[r]));
        }
        let mut k = pos;
        for _ in 0..len {
            if forward {
                if k + 1 < len {
                    k += 1;
                } else {
                    return Some(None);
                }
            } else if k > 0 {
                k -= 1;
            } else {
                return Some(None);
            }
            if let Some(j) = self.songs.iter().position(|s| s.path == ctx[k]) {
                return Some(Some(j));
            }
        }
        Some(None)
    }

    pub fn is_favorite(&self) -> bool {
        self.current_path()
            .map(|p| self.favorites.contains(&p))
            .unwrap_or(false)
    }

    pub fn toggle_favorite(&mut self) {
        let Some(p) = self.current_path() else { return };
        if let Some(pos) = self.favorites.iter().position(|x| *x == p) {
            self.favorites.remove(pos);
        } else {
            self.favorites.push(p);
        }
        self.save_state();
    }

    // id 0 = Favorites, id k+1 = the k-th custom playlist
    pub fn pl_info(&self, id: usize) -> Option<(String, Vec<PathBuf>)> {
        if id == 0 {
            Some(("Favorites".to_string(), self.favorites.clone()))
        } else {
            self.playlists
                .get(id - 1)
                .map(|(n, s)| (n.clone(), s.clone()))
        }
    }

    pub fn remove_from_pl(&mut self, id: usize, path: &PathBuf) {
        if id == 0 {
            self.favorites.retain(|p| p != path);
        } else if let Some((_, songs)) = self.playlists.get_mut(id - 1) {
            songs.retain(|p| p != path);
        }
        self.save_state();
    }

    pub fn to_name(&mut self) {
        self.create = CreateStep::Name;
        self.name_pending = true;
    }

    pub fn toggle_draft(&mut self, path: PathBuf) {
        if let Some(pos) = self.draft_songs.iter().position(|p| *p == path) {
            self.draft_songs.remove(pos);
        } else {
            self.draft_songs.push(path);
        }
    }

    pub fn create_playlist(&mut self) {
        let typed = self.draft_name.trim().to_string();
        let name = if typed.is_empty() {
            format!("Playlist {}", self.playlists.len() + 1)
        } else {
            typed
        };
        let songs = std::mem::take(&mut self.draft_songs);
        self.playlists.push((name, songs));
        self.draft_name.clear();
        self.create = CreateStep::Closed;
        self.open_pl = Some(self.playlists.len());
        self.save_state();
    }

    pub fn cancel_create(&mut self) {
        self.create = CreateStep::Closed;
        self.draft_songs.clear();
        self.draft_name.clear();
    }

    pub fn delete_playlist(&mut self, id: usize) {
        if id >= 1 && id - 1 < self.playlists.len() {
            self.playlists.remove(id - 1);
            self.open_pl = None;
            self.save_state();
        }
    }

    // clicking a song on the Home screen: stay on Home, and never restart the playing song
    pub(crate) fn play_home_playlist(&mut self, order: Vec<PathBuf>, path: PathBuf) {
        let missing: Vec<_> = order
            .iter()
            .filter(|path| !self.songs.iter().any(|song| &song.path == *path))
            .cloned()
            .collect();
        if !missing.is_empty() {
            self.add_songs(missing);
        }
        self.play_from_home(order, path);
        self.show_home = true;
        self.set_sidebar_visible(true);
        self.tab = Tab::Queue;
        self.query.clear();
    }

    pub fn play_from_home(&mut self, order: Vec<PathBuf>, path: PathBuf) {
        self.invalidate_gapless();
        self.ctx = Some(order);
        if self.sink.is_some() && self.current_path().as_ref() == Some(&path) {
            self.show_home = false;
            return;
        }
        self.play_path(path);
        self.show_home = true;
    }

    // ---------- editing a song's name and image ----------

    pub fn open_edit(&mut self, path: PathBuf) {
        let found = self.songs.iter().find(|s| s.path == path);
        let (title, artist, album, preview) = match found {
            Some(s) => (
                s.title.clone(),
                s.artist.clone(),
                s.album.clone(),
                s.cover.clone(),
            ),
            None => (String::new(), String::new(), String::new(), None),
        };
        let e = self.edits.get(&path).cloned().unwrap_or_default();
        let (times, _) = self.track_options.get(&path).cloned().unwrap_or_default();
        let [start, end, skip_start, skip_end] = times;
        self.edit_fields = [title, artist, album, start, end, skip_start, skip_end];
        self.edit_note = "";
        self.edit_cover = e.cover.clone();
        self.edit_no_cover = e.no_cover;
        self.edit_preview = preview;
        self.edit_select_all_in(0);
        self.edit_path = Some(path);
        self.edit_pending = true;
    }

    // ---------- text editing inside the edit panel ----------

    pub fn edit_len(&self) -> usize {
        self.edit_fields[self.edit_idx.min(self.edit_fields.len() - 1)]
            .chars()
            .count()
    }

    pub fn edit_select_all_in(&mut self, idx: usize) {
        self.edit_idx = idx.min(self.edit_fields.len() - 1);
        self.edit_anchor = 0;
        self.edit_caret = self.edit_len();
    }

    pub fn edit_select_all(&mut self) {
        self.edit_anchor = 0;
        self.edit_caret = self.edit_len();
    }

    fn edit_sel_range(&self) -> (usize, usize) {
        let len = self.edit_len();
        let a = self.edit_anchor.min(len);
        let b = self.edit_caret.min(len);
        (a.min(b), a.max(b))
    }

    pub fn edit_selected_text(&self) -> String {
        let (a, b) = self.edit_sel_range();
        self.edit_fields[self.edit_idx.min(self.edit_fields.len() - 1)]
            .chars()
            .skip(a)
            .take(b - a)
            .collect()
    }

    // replaces the selection (or inserts at the cursor) with some text
    pub fn edit_replace(&mut self, text: &str) {
        let idx = self.edit_idx.min(self.edit_fields.len() - 1);
        let (a, b) = self.edit_sel_range();
        let chars: Vec<char> = self.edit_fields[idx].chars().collect();
        let mut out: String = chars[..a].iter().collect();
        out.push_str(text);
        out.extend(chars[b..].iter());
        let out: String = out.chars().take(120).collect();
        let caret = (a + text.chars().count()).min(out.chars().count());
        self.edit_fields[idx] = out;
        self.edit_caret = caret;
        self.edit_anchor = caret;
    }

    fn word_left(&self, from: usize) -> usize {
        let chars: Vec<char> = self.edit_fields[self.edit_idx.min(self.edit_fields.len() - 1)]
            .chars()
            .collect();
        let mut i = from.min(chars.len());
        while i > 0 && chars[i - 1].is_whitespace() {
            i -= 1;
        }
        while i > 0 && !chars[i - 1].is_whitespace() {
            i -= 1;
        }
        i
    }

    fn word_right(&self, from: usize) -> usize {
        let chars: Vec<char> = self.edit_fields[self.edit_idx.min(self.edit_fields.len() - 1)]
            .chars()
            .collect();
        let mut i = from.min(chars.len());
        while i < chars.len() && chars[i].is_whitespace() {
            i += 1;
        }
        while i < chars.len() && !chars[i].is_whitespace() {
            i += 1;
        }
        i
    }

    pub fn edit_move(&mut self, right: bool, word: bool, shift: bool) {
        let len = self.edit_len();
        let (a, b) = self.edit_sel_range();
        let target = if !shift && a != b && !word {
            if right { b } else { a }
        } else if right {
            if word {
                self.word_right(self.edit_caret)
            } else {
                (self.edit_caret + 1).min(len)
            }
        } else if word {
            self.word_left(self.edit_caret)
        } else {
            self.edit_caret.saturating_sub(1)
        };
        self.edit_caret = target;
        if !shift {
            self.edit_anchor = target;
        }
    }

    pub fn edit_home_end(&mut self, end: bool, shift: bool) {
        let target = if end { self.edit_len() } else { 0 };
        self.edit_caret = target;
        if !shift {
            self.edit_anchor = target;
        }
    }

    pub fn edit_backspace(&mut self, word: bool) {
        let (a, b) = self.edit_sel_range();
        if a == b {
            let from = if word {
                self.word_left(self.edit_caret)
            } else {
                self.edit_caret.saturating_sub(1)
            };
            self.edit_anchor = from;
        }
        self.edit_replace("");
    }

    pub fn edit_delete(&mut self, word: bool) {
        let (a, b) = self.edit_sel_range();
        if a == b {
            let len = self.edit_len();
            let to = if word {
                self.word_right(self.edit_caret)
            } else {
                (self.edit_caret + 1).min(len)
            };
            self.edit_anchor = self.edit_caret;
            self.edit_caret = to;
        }
        self.edit_replace("");
    }

    pub fn cancel_edit(&mut self) {
        self.edit_path = None;
    }

    pub fn set_edit_cover(&mut self, p: PathBuf) {
        if let Some(img) = load_cover_file(&p) {
            self.edit_cover = Some(p);
            self.edit_no_cover = false;
            self.edit_preview = Some(img);
        }
    }

    pub fn clear_edit_cover(&mut self) {
        self.edit_cover = None;
        self.edit_no_cover = true;
        self.edit_preview = None;
    }

    pub fn save_edit(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(path) = self.edit_path.clone() else {
            return false;
        };
        let duration = self
            .songs
            .iter()
            .find(|song| song.path == path)
            .map_or(Duration::ZERO, |song| song.duration);
        let times = std::array::from_fn(|i| self.edit_fields[i + 3].trim().to_owned());
        let Some(preset) = Preset::from_fields(&times, duration) else {
            self.edit_note =
                "Use seconds or m:ss. The skip section must fit inside the playback range.";
            return false;
        };
        self.invalidate_gapless();
        let changed = self.preset(&path, duration) != preset;
        self.track_options.entry(path.clone()).or_default().0 = times;
        self.edit_path = None;

        // a newly picked image is copied into the app's own folder
        let mut cover = self.edit_cover.clone();
        if let Some(c) = cover.clone() {
            let dir = state_file().and_then(|f| f.parent().map(|d| d.join("covers")));
            if let Some(dir) = dir {
                if !c.starts_with(&dir) {
                    let _ = std::fs::create_dir_all(&dir);
                    use std::hash::{Hash, Hasher};
                    let mut h = std::collections::hash_map::DefaultHasher::new();
                    path.hash(&mut h);
                    let ext = c
                        .extension()
                        .and_then(|e| e.to_str())
                        .unwrap_or("png")
                        .to_lowercase();
                    let dest = dir.join(format!("{:x}.{}", h.finish(), ext));
                    if std::fs::copy(&c, &dest).is_ok() {
                        cover = Some(dest);
                    }
                }
            }
        }

        let edit = Edit {
            title: self.edit_fields[0].trim().to_string(),
            artist: self.edit_fields[1].trim().to_string(),
            album: self.edit_fields[2].trim().to_string(),
            cover: if self.edit_no_cover { None } else { cover },
            no_cover: self.edit_no_cover,
        };
        self.edits.insert(path.clone(), edit);
        self.refresh_song(&path);
        self.save_state();
        if changed && self.current_path().as_ref() == Some(&path) && self.sink.is_some() {
            self.queue_seek(self.position(), cx);
        }
        true
    }

    pub fn reset_edit(&mut self, cx: &mut Context<Self>) {
        let Some(path) = self.edit_path.take() else {
            return;
        };
        self.invalidate_gapless();
        let cleared = self
            .track_options
            .get_mut(&path)
            .is_some_and(|(times, _)| std::mem::take(times).iter().any(|time| !time.is_empty()));
        self.edits.remove(&path);
        self.refresh_song(&path);
        self.save_state();
        if cleared && self.current_path().as_ref() == Some(&path) && self.sink.is_some() {
            self.queue_seek(self.position(), cx);
        }
    }

    // rebuild one song from its file plus its edits, so the change shows everywhere
    fn refresh_song(&mut self, path: &PathBuf) {
        if let Some(i) = self.songs.iter().position(|s| &s.path == path) {
            let song = self.make_song(path.clone());
            self.songs[i] = song;
            if self.current == Some(i) {
                self.colors = self
                    .cover_bytes_for(path)
                    .and_then(|b| cover_colors(&b))
                    .unwrap_or(DEFAULT_COLORS);
            }
        }
        // lyrics are looked up again with the new name
        self.lyrics_cache.remove(path);
        self.lyrics_path = None;
    }

    pub(crate) fn wayland_titlebar_available() -> bool {
        #[cfg(any(target_os = "linux", target_os = "freebsd"))]
        {
            gpui::guess_compositor() == "Wayland"
        }

        #[cfg(not(any(target_os = "linux", target_os = "freebsd")))]
        {
            false
        }
    }

    pub(crate) fn wayland_titlebar_height(&self, window: &gpui::Window) -> f32 {
        if self.cfg.wayland_titlebar
            && Self::wayland_titlebar_available()
            && !window.is_fullscreen()
        {
            34.0
        } else {
            0.0
        }
    }

    // ---------- right-click menu ----------

    pub fn open_menu(&mut self, path: PathBuf, pos: gpui::Point<Pixels>, window: &gpui::Window) {
        let vp = window.viewport_size();
        let vw: f32 = vp.width.into();
        let vh: f32 = vp.height.into();
        let px_: f32 = pos.x.into();
        let py: f32 = pos.y.into();
        let x = px_.min(vw - 244.0).max(8.0);
        let titlebar = self.wayland_titlebar_height(window);
        let y = (py - titlebar).min(vh - titlebar - 340.0).max(8.0);
        self.menu = Some(ContextMenu {
            path,
            x,
            y,
            sub: false,
        });
    }

    pub fn menu_play(&mut self, path: PathBuf) {
        self.invalidate_gapless();
        let on_home = self.show_home || self.current.is_none();
        self.ctx = None;
        if self.sink.is_some() && self.current_path().as_ref() == Some(&path) {
            self.show_home = on_home;
            return;
        }
        self.play_path(path);
        self.show_home = on_home;
    }

    pub fn play_next(&mut self, path: PathBuf) {
        self.queue_insert(path, false);
    }

    pub fn play_last(&mut self, path: PathBuf) {
        self.queue_insert(path, true);
    }

    fn queue_insert(&mut self, path: PathBuf, last: bool) {
        self.invalidate_gapless();
        if self.songs.iter().all(|s| s.path != path) {
            self.add_songs(vec![path.clone()]);
        }
        let cur = self.current_path();
        if cur.as_ref() == Some(&path) {
            return;
        }
        // the queue itself
        if let Some(from) = self.songs.iter().position(|s| s.path == path) {
            let song = self.songs.remove(from);
            let to = if last {
                self.songs.len()
            } else {
                match cur
                    .as_ref()
                    .and_then(|c| self.songs.iter().position(|s| &s.path == c))
                {
                    Some(i) => i + 1,
                    None => 0,
                }
            };
            self.songs.insert(to, song);
            self.reindex(cur.clone());
        }
        // the order that is playing right now (Home, Recent or a playlist)
        if let Some(order) = &mut self.ctx {
            order.retain(|p| *p != path);
            let to = if last {
                order.len()
            } else {
                match cur.as_ref().and_then(|c| order.iter().position(|p| p == c)) {
                    Some(i) => i + 1,
                    None => 0,
                }
            };
            order.insert(to, path);
        }
        self.save_state();
    }

    pub fn toggle_favorite_path(&mut self, path: PathBuf) {
        if let Some(pos) = self.favorites.iter().position(|x| *x == path) {
            self.favorites.remove(pos);
        } else {
            self.favorites.push(path);
        }
        self.save_state();
    }

    pub fn add_to_playlist(&mut self, k: usize, path: PathBuf) {
        if let Some((_, songs)) = self.playlists.get_mut(k) {
            if !songs.contains(&path) {
                songs.push(path);
            }
        }
        self.save_state();
    }

    pub fn show_in_files(&self, path: &PathBuf) {
        if let Some(dir) = path.parent() {
            let _ = std::process::Command::new(FILE_MANAGER).arg(dir).spawn();
        }
    }

    pub fn remove_path_from_queue(&mut self, path: &PathBuf) {
        if let Some(i) = self.songs.iter().position(|s| &s.path == path) {
            self.remove_song(i);
        }
    }

    // the sound device broke (sleep, unplugged, sound server restarted): open it again
    pub fn recover_audio(&mut self, lag: Duration) {
        self.invalidate_gapless();
        let Ok((stream, handle)) = OutputStream::try_default() else {
            return;
        };
        let was_paused = self.sink.as_ref().map(|s| s.is_paused()).unwrap_or(false);
        let pos = self.position().saturating_sub(lag);
        self.played_before_sink += self.audio_position();
        self.audio = None;
        if let Some(old) = self.sink.take() {
            old.stop();
        }
        self._stream = stream;
        self.handle = handle;
        self.stall_ref = None;
        if self.current.is_some() {
            self.seek_to(pos);
            if was_paused {
                if let Some(s) = &self.sink {
                    s.pause();
                }
                if self.audio.is_none() {
                    self.pos_base = pos.min(self.current_duration());
                }
                self.play_start = None;
            }
        }
    }

    // ---------- settings panel ----------

    pub fn open_settings(&mut self) {
        self.settings_open = true;
        self.settings_pending = true;
        self.settings_query.clear();
        self.settings_note.clear();
        self.menu = None;
    }

    pub fn close_settings(&mut self) {
        self.settings_open = false;
        self.commit_timing_input();
        self.finish_theme_drag();
    }

    pub fn diagnostics(&self) -> String {
        format!(
            "Local MP3 Player {}\nOS: {}\nSongs: {}\nPlaylists: {}\nFavorites: {}\nEdited songs: {}\nSongs with play counts: {}",
            env!("CARGO_PKG_VERSION"),
            std::env::consts::OS,
            self.songs.len(),
            self.playlists.len(),
            self.favorites.len(),
            self.edits.len(),
            self.plays.len()
        )
    }

    // ---------- user settings ----------

    pub fn anim(&self, ms: u64) -> Duration {
        Duration::from_millis(if self.cfg.animations { ms } else { 1 })
    }

    pub fn apply_startup(&mut self) {
        self.show_sidebar = self.cfg.sidebar_on_start;
        if self.cfg.resume_last {
            if let Some(p) = self.last_song.clone() {
                if let Some(i) = self.songs.iter().position(|s| s.path == p) {
                    let position = self.restored_position;
                    self.load_track(i, true);
                    if self.remember_position && self.current == Some(i) && !position.is_zero() {
                        self.seek_to(position);
                        self.save_state();
                    }
                    self.show_home = self.cfg.start_home;
                }
            }
        }
    }

    pub fn setting_bool(&self, key: &str) -> bool {
        match key {
            "sidebar_on_start" => self.cfg.sidebar_on_start,
            "wayland_titlebar" => self.cfg.wayland_titlebar,
            "scan_music_at_start" => self.scan_on_start,
            "waveform" => self.cfg.waveform,
            "compact" => self.cfg.compact,
            "animations" => self.cfg.animations,
            "discord_rich_presence" => self.cfg.discord_rich_presence,
            "discord_cover_art" => self.cfg.discord_cover_art,
            "replaygain" => self.cfg.replaygain,
            "resume_last" => self.cfg.resume_last,
            "pause_on_disconnect" => self.pause_on_disconnect,
            "remember_position" => self.remember_position,
            "lyrics_online" => self.cfg.lyrics_online,
            "sync_note" => self.cfg.sync_note,
            _ => false,
        }
    }

    pub fn toggle_setting(&mut self, key: &str) {
        match key {
            "sidebar_on_start" => self.cfg.sidebar_on_start = !self.cfg.sidebar_on_start,
            "wayland_titlebar" => self.cfg.wayland_titlebar = !self.cfg.wayland_titlebar,
            "scan_music_at_start" => self.scan_on_start = !self.scan_on_start,
            "waveform" => self.cfg.waveform = !self.cfg.waveform,
            "compact" => self.cfg.compact = !self.cfg.compact,
            "animations" => self.cfg.animations = !self.cfg.animations,
            "discord_cover_art" => self.cfg.discord_cover_art = !self.cfg.discord_cover_art,
            "discord_rich_presence" => {
                self.cfg.discord_rich_presence = !self.cfg.discord_rich_presence;
                if !self.cfg.discord_rich_presence {
                    self.discord_presence.update(None, 0, Duration::ZERO, false);
                }
            }
            "replaygain" => {
                self.cfg.replaygain = !self.cfg.replaygain;
                let v = self.volume;
                self.set_volume(v);
            }
            "resume_last" => self.cfg.resume_last = !self.cfg.resume_last,
            "pause_on_disconnect" => {
                self.pause_on_disconnect = !self.pause_on_disconnect;
                self.headphones_active = false;
            }
            "remember_position" => self.remember_position = !self.remember_position,
            "lyrics_online" => {
                self.cfg.lyrics_online = !self.cfg.lyrics_online;
                self.lyrics_path = None;
                if !self.cfg.lyrics_online {
                    self.lyrics = Lyrics::Off;
                }
            }
            "sync_note" => self.cfg.sync_note = !self.cfg.sync_note,
            _ => {}
        }
        self.save_state();
    }

    pub fn setting_choice(&self, key: &str) -> usize {
        match key {
            "start_page" => {
                if self.cfg.start_home {
                    0
                } else {
                    1
                }
            }
            "background" if self.wallpaper.is_some() => 3,
            "background" if self.cfg.warm_background => 2,
            "background" => self.cfg.fixed_background as usize,
            "sleep_timer" => self.sleep_mode,
            _ => 0,
        }
    }

    pub(crate) fn timing_limit(key: &str) -> Option<u32> {
        match key {
            "seek_step" => Some(60),
            "count_after" | "sleep_timer" => Some(180),
            _ => None,
        }
    }

    pub(crate) fn timing_value(&self, key: &str) -> u32 {
        match key {
            "seek_step" => self.cfg.seek_step,
            "count_after" => self.cfg.count_after,
            _ => self.sleep_minutes,
        }
    }

    pub(crate) fn apply_timing_value(&mut self, key: &str, value: u32) {
        let Some(max) = Self::timing_limit(key) else {
            return;
        };
        let value = value.clamp(1, max);
        match key {
            "seek_step" => self.cfg.seek_step = value,
            "count_after" => self.cfg.count_after = value,
            "sleep_timer" => {
                if self.sleep_mode != 1 || self.sleep_minutes != value {
                    self.sleep_minutes = value;
                    self.sleep_mode = 1;
                    self.sleep_deadline =
                        Some(Instant::now() + Duration::from_secs(u64::from(value) * 60));
                }
            }
            _ => {}
        }
    }

    pub(crate) fn commit_timing_input(&mut self) {
        if let Some((key, text)) = self.timing_input.take() {
            if let Ok(value) = text.parse::<u32>() {
                self.apply_timing_value(key, value);
                self.save_state();
            }
        }
    }

    pub fn set_choice(&mut self, key: &str, idx: usize) {
        match key {
            "start_page" => self.cfg.start_home = idx == 0,
            "background" => {
                self.clear_wallpaper();
                self.cfg.fixed_background = idx == 1;
                self.cfg.warm_background = idx == 2;
            }
            "sleep_timer" => {
                self.invalidate_gapless();
                self.sleep_mode = idx;
                self.sleep_deadline = None;
                return;
            }
            _ => {}
        }
        self.save_state();
    }

    pub(crate) fn sidebar_progress(&self) -> f32 {
        let target = if self.show_sidebar { 1.0 } else { 0.0 };
        if let Some((started, from)) = self.sidebar_motion.filter(|_| self.cfg.animations) {
            let time = (started.elapsed().as_secs_f32() / 0.28).min(1.0);
            let eased = time * time * (3.0 - 2.0 * time);
            from + (target - from) * eased
        } else {
            target
        }
    }

    pub(crate) fn set_sidebar_visible(&mut self, visible: bool) {
        if self.show_sidebar != visible {
            self.sidebar_motion = self
                .cfg
                .animations
                .then(|| (Instant::now(), self.sidebar_progress()));
            self.show_sidebar = visible;
        }
    }

    fn apply_edit_to(&self, s: &mut Song) {
        let Some(e) = self.edits.get(&s.path) else {
            return;
        };
        if !e.title.trim().is_empty() {
            s.title = e.title.clone();
        }
        if !e.artist.trim().is_empty() {
            s.artist = e.artist.clone();
        }
        if !e.album.trim().is_empty() {
            s.album = e.album.clone();
        }
        if e.no_cover {
            s.cover = None;
        } else if let Some(c) = &e.cover {
            if let Some(img) = load_cover_file(c) {
                s.cover = Some(img);
            }
        }
    }

    pub fn make_song(&self, p: PathBuf) -> Song {
        let mut s = Song::from_path(p);
        self.apply_edit_to(&mut s);
        s
    }

    pub fn cover_bytes_for(&self, path: &std::path::Path) -> Option<Vec<u8>> {
        if let Some(e) = self.edits.get(path) {
            if e.no_cover {
                return None;
            }
            if let Some(c) = &e.cover {
                if let Ok(b) = std::fs::read(c) {
                    return Some(b);
                }
            }
        }
        read_cover_bytes(path)
    }

    // play a song and keep following the given order (used by playlists)
    pub fn play_from_list(&mut self, order: Vec<PathBuf>, path: PathBuf) {
        self.invalidate_gapless();
        let on_home = self.show_home || self.current.is_none();
        self.ctx = Some(order);
        self.play_path(path);
        self.show_home = on_home;
    }

    // clicking a song in the Recent tab: remember the Recent order as it is right now
    pub fn play_from_recent(&mut self, path: PathBuf) {
        self.invalidate_gapless();
        let on_home = self.show_home || self.current.is_none();
        self.ctx = Some(self.recent.clone());
        self.play_path(path);
        self.show_home = on_home;
    }

    fn pick_next(&mut self, i: usize) -> Option<usize> {
        if let Some(r) = self.ctx_step(true) {
            return r;
        }
        let n = self.songs.len();
        if self.shuffle && n > 1 {
            let mut j = self.random(n);
            if j == i {
                j = (j + 1) % n;
            }
            Some(j)
        } else if i + 1 < n {
            Some(i + 1)
        } else {
            None
        }
    }

    pub(crate) fn stop_from_media_controls(&mut self) {
        self.invalidate_gapless();
        self.pending_seek = None;
        self.count_play_if_ready();
        if let Some(sink) = self.sink.take() {
            sink.stop();
        }
        self.audio = None;
        self.play_start = None;
        self.pos_base = Duration::ZERO;
        self.save_state();
    }

    pub fn next(&mut self) {
        self.invalidate_gapless();
        if let Some(i) = self.current {
            if let Some(j) = self.pick_next(i) {
                self.play_index(j);
            }
        }
    }

    pub fn prev(&mut self) {
        self.invalidate_gapless();
        if let Some(i) = self.current {
            let j = match self.ctx_step(false) {
                Some(Some(j)) => j,
                Some(None) => i,
                None => {
                    if i > 0 {
                        i - 1
                    } else {
                        0
                    }
                }
            };
            self.play_index(j);
        }
    }

    fn count_play_if_ready(&mut self) -> bool {
        if self.counted {
            return false;
        }
        if self.sink.is_none() {
            return false;
        }
        let threshold = Duration::from_secs(u64::from(self.cfg.count_after));
        if self.played_before_sink + self.audio_position() < threshold {
            return false;
        }
        let Some(path) = self.current_path() else {
            return false;
        };
        *self.plays.entry(path).or_insert(0) += 1;
        self.counted = true;
        self.save_state();
        true
    }

    pub(crate) fn invalidate_gapless(&mut self) {
        self.settle_gapless(true);
    }

    fn settle_gapless(&mut self, discard_next: bool) -> bool {
        if discard_next {
            self.next_audio_request = None;
        }
        let Some(audio) = &self.audio else {
            return false;
        };
        let (started, discarded) = {
            let mut slot = audio.slot.lock().unwrap();
            let discarded = if discard_next { slot.next.take() } else { None };
            (slot.started.take(), discarded)
        };
        drop(discarded);
        let Some((next, frames, timeline)) = started else {
            return false;
        };
        self.next_audio_request = None;
        self.count_play_if_ready();
        let Some(index) = self.songs.iter().position(|song| song.path == next.path) else {
            return false;
        };
        self.repeat = next.repeat;
        self.seed = next.seed;
        let audio = self.audio.as_mut().unwrap();
        audio.frames = frames;
        audio.timeline = timeline;
        self.activate_track(index, next.path, next.start);
        self.save_state();
        true
    }

    fn prepare_gapless(&mut self, cx: &mut Context<Self>) {
        use crate::gapless::{NextTrack, Track};

        if self.sleep_mode == 3
            || self.pending_seek.is_some()
            || self.next_audio_request.is_some()
            || !self.sink.as_ref().is_some_and(|sink| !sink.empty())
        {
            return;
        }
        let (Some(index), Some(audio)) = (self.current, &self.audio) else {
            return;
        };
        let format = audio.format;
        let saved_seed = self.seed;
        let (destination, repeat) = match self.repeat {
            Repeat::Forever => (Some(index), Repeat::Forever),
            Repeat::Once => (Some(index), Repeat::ReplayingOnce),
            _ => (self.pick_next(index), Repeat::Off),
        };
        let seed = std::mem::replace(&mut self.seed, saved_seed);
        let Some(song) = destination.and_then(|i| self.songs.get(i)) else {
            return;
        };
        let preset = self.preset(&song.path, song.duration);
        let next = NextTrack {
            path: song.path.clone(),
            repeat,
            seed,
            start: preset.start,
        };
        let gain = song.gain;
        let request = Arc::new(());
        self.next_audio_request = Some(request.clone());
        cx.spawn(async move |this, cx| {
            let prepared = cx
                .background_executor()
                .spawn(async move {
                    let (source, tail) =
                        crate::gapless::open_at(&next.path, next.start, preset, None)?;
                    let track = Track::new(source, format, gain)?
                        .with_preset(format, next.start, preset, tail);
                    Some((next, track))
                })
                .await;
            this.update(cx, |this, _| {
                if this
                    .next_audio_request
                    .as_ref()
                    .is_some_and(|active| Arc::ptr_eq(active, &request))
                    && let (Some(audio), Some(prepared)) = (&this.audio, prepared)
                {
                    audio.slot.lock().unwrap().next = Some(prepared);
                }
            })
            .ok();
        })
        .detach();
    }

    fn song_finished(&mut self) {
        let Some(i) = self.current else { return };
        match self.repeat {
            Repeat::Forever => {
                self.play_index(i);
                return;
            }
            Repeat::Once => {
                self.repeat = Repeat::ReplayingOnce;
                self.play_index(i);
                return;
            }
            Repeat::ReplayingOnce => {
                self.repeat = Repeat::Off;
                self.save_state();
            }
            Repeat::Off => {}
        }
        match self.pick_next(i) {
            Some(j) => self.play_index(j),
            None => {
                self.sink = None;
                self.audio = None;
                self.next_audio_request = None;
                self.pos_base = Duration::ZERO;
                self.play_start = None;
            }
        }
    }

    // ---------- lyrics ----------

    fn maybe_fetch_lyrics(&mut self, cx: &mut Context<Self>) {
        if !self.show_lyrics {
            return;
        }
        let Some(i) = self.current else { return };
        let Some(song) = self.songs.get(i) else {
            return;
        };
        if self.lyrics_path.as_ref() == Some(&song.path) {
            return;
        }
        let path = song.path.clone();
        self.lyrics_path = Some(path.clone());
        self.last_line = None;
        self.lyric_last.set(None);
        self.lyric_anim.set(None);

        if !self.cfg.lyrics_online {
            self.lyrics = Lyrics::Off;
            cx.notify();
            return;
        }

        if let Some(cached) = self.lyrics_cache.get(&path) {
            self.lyrics = cached.clone();
            cx.notify();
            return;
        }

        self.lyrics = Lyrics::Loading;
        cx.notify();

        let artist = song.artist.clone();
        let title = song.title.clone();
        let album = song.album.clone();
        let dur = song.duration.as_secs();
        let generation = self.lyrics_cache_epoch;

        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { fetch_lyrics(&artist, &title, &album, dur) })
                .await;
            this.update(cx, |this, cx| {
                if this.lyrics_cache_epoch != generation {
                    return;
                }
                if !matches!(result, Lyrics::Failed) {
                    this.lyrics_cache.insert(path.clone(), result.clone());
                }
                if this.cfg.lyrics_online && this.lyrics_path.as_ref() == Some(&path) {
                    this.lyrics = result;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    // ---------- waveform ----------

    fn maybe_wave(&mut self, cx: &mut Context<Self>) {
        let Some(i) = self.current else { return };
        let Some(song) = self.songs.get(i) else {
            return;
        };
        if self.wave_path.as_ref() == Some(&song.path) {
            return;
        }
        let path = song.path.clone();
        self.wave_path = Some(path.clone());

        if let Some(cached) = self.wave_cache.get(&path) {
            self.wave = cached.clone();
            cx.notify();
            return;
        }
        self.wave = vec![];
        cx.notify();
        let generation = crate::waveform::cache_epoch();

        cx.spawn(async move |this, cx| {
            let p2 = path.clone();
            let result = cx
                .background_executor()
                .spawn(async move { crate::waveform::compute_cached(&p2, generation) })
                .await;
            this.update(cx, |this, cx| {
                if crate::waveform::cache_epoch() != generation {
                    return;
                }
                if !result.is_empty() {
                    this.wave_cache.insert(path.clone(), result.clone());
                }
                if this.wave_path.as_ref() == Some(&path) {
                    this.wave = result;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    // quietly computes waveforms for the whole playlist in the background
    fn maybe_prefetch(&mut self, cx: &mut Context<Self>) {
        if self.songs.is_empty() || self.songs.len() == self.wave_prefetched {
            return;
        }
        self.wave_prefetched = self.songs.len();
        let generation = crate::waveform::cache_epoch();
        let paths: Vec<PathBuf> = self.songs.iter().map(|s| s.path.clone()).collect();
        cx.background_executor()
            .spawn(async move {
                for p in paths {
                    let _ = crate::waveform::compute_cached(&p, generation);
                }
            })
            .detach();
    }

    // called 5 times a second from main.rs
    pub fn tick(&mut self, cx: &mut Context<Self>) {
        if self.settle_gapless(false) {
            cx.notify();
        }
        self.check_audio_route(cx);
        // watchdog: the sound device stopped taking audio while we think a song is playing
        let mut stalled: Option<Duration> = None;
        let playing_now = self
            .sink
            .as_ref()
            .map(|s| !s.is_paused() && !s.empty())
            .unwrap_or(false);
        if !playing_now {
            self.stall_ref = None;
        } else {
            let sp = self.audio_position();
            match self.stall_ref {
                Some((t0, p0, g)) if g == self.sink_gen => {
                    let wall = t0.elapsed();
                    if wall >= Duration::from_millis(2500) {
                        let advanced = sp.saturating_sub(p0);
                        if advanced.as_secs_f32() < wall.as_secs_f32() * 0.25 {
                            stalled = Some(wall.saturating_sub(advanced));
                            self.stall_ref = None;
                        } else {
                            self.stall_ref = Some((Instant::now(), sp, self.sink_gen));
                        }
                    }
                }
                _ => self.stall_ref = Some((Instant::now(), sp, self.sink_gen)),
            }
        }
        if let Some(lag) = stalled {
            let allowed = self
                .last_recover
                .map(|t| t.elapsed() > Duration::from_secs(5))
                .unwrap_or(true);
            if allowed {
                self.last_recover = Some(Instant::now());
                self.recover_audio(lag);
                cx.notify();
            }
        }

        let done =
            self.pending_seek.is_none() && self.sink.as_ref().is_some_and(|sink| sink.empty());
        if done && self.settle_gapless(false) {
            cx.notify();
        }
        if self.count_play_if_ready() {
            cx.notify();
        }
        let expired = self
            .sleep_deadline
            .is_some_and(|deadline| Instant::now() >= deadline);
        if expired || (done && self.sleep_mode == 3) {
            self.sleep_deadline = None;
            self.sleep_mode = 0;
            if done {
                self.sink = None;
                self.audio = None;
                self.next_audio_request = None;
                self.pos_base = self.current_duration();
                self.play_start = None;
            } else if playing_now {
                self.toggle();
            }
            cx.notify();
        } else if done {
            self.song_finished();
            cx.notify();
        }

        let mut changed = false;
        let secs = self.position().as_secs();
        if secs != self.last_secs {
            if self.remember_position && secs / 5 != self.last_secs / 5 {
                self.save_state();
            }
            self.last_secs = secs;
            changed = true;
        }
        if self.show_lyrics {
            let line = self.current_line();
            if line != self.last_line {
                self.last_line = line;
                changed = true;
            }
        }
        if changed {
            cx.notify();
        }

        self.prepare_gapless(cx);
        self.maybe_fetch_lyrics(cx);
        self.maybe_wave(cx);
        self.maybe_prefetch(cx);
        let song = if self.cfg.discord_rich_presence
            && self
                .sink
                .as_ref()
                .is_some_and(|sink| !sink.is_paused() && !sink.empty())
        {
            self.current.and_then(|i| self.songs.get(i))
        } else {
            None
        };
        let position = self.position();
        self.discord_presence
            .update(song, self.sink_gen, position, self.cfg.discord_cover_art);
    }
}

impl Player {
    pub(crate) fn set_wallpaper(&mut self, path: PathBuf) {
        let Some(image) = crate::wallpaper::Wallpaper::load(&path) else {
            self.settings_note = "image-error".into();
            return;
        };
        self.settings_note.clear();
        if let Some(frame) = self
            .wallpaper
            .as_ref()
            .and_then(|wallpaper| wallpaper.painted_video_frame())
        {
            self.retired_video_frames.push(frame);
        }
        self.wallpaper = Some(image);
        self.wallpaper_path = Some(path);
        self.save_state();
    }

    pub(crate) fn clear_wallpaper(&mut self) {
        if let Some(frame) = self
            .wallpaper
            .as_ref()
            .and_then(|wallpaper| wallpaper.painted_video_frame())
        {
            self.retired_video_frames.push(frame);
        }
        self.wallpaper = None;
        self.wallpaper_path = None;
        self.settings_note.clear();
    }
}

fn pactl(args: &[&str]) -> Option<String> {
    let output = std::process::Command::new("pactl")
        .args(args)
        .output()
        .ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

fn pulse_entries(kind: &str) -> Option<Vec<Value>> {
    serde_json::from_str(&pactl(&["-f", "json", "list", kind])?).ok()
}

fn is_headphone_output(sink: &Value) -> bool {
    let port = &sink["active_port"];
    let port_name = port
        .as_str()
        .or_else(|| port["name"].as_str())
        .unwrap_or_default();
    let details = sink["ports"]
        .as_array()
        .and_then(|ports| ports.iter().find(|p| p["name"].as_str() == Some(port_name)))
        .or_else(|| sink["ports"].get(port_name))
        .unwrap_or(port);
    let availability = details["availability"]
        .as_str()
        .or_else(|| details["available"].as_str())
        .unwrap_or_default();
    if matches!(availability, "not available" | "unavailable" | "no") {
        return false;
    }
    let form = sink["properties"]["device.form_factor"]
        .as_str()
        .unwrap_or_default();
    port_name.contains("headphone")
        || port_name.contains("headset")
        || matches!(form, "headphone" | "headphones" | "headset")
}

impl Player {
    pub(crate) fn available_audio_outputs() -> Option<Vec<(String, String)>> {
        Some(
            pulse_entries("sinks")?
                .iter()
                .filter_map(|sink| {
                    let name = sink["name"].as_str()?;
                    Some((
                        name.to_owned(),
                        sink["description"].as_str().unwrap_or(name).to_owned(),
                    ))
                })
                .collect(),
        )
    }

    pub(crate) fn select_audio_output(&mut self, output: Option<String>) {
        self.audio_output = output;
        self.headphones_active = false;
        self.audio_check_after = Instant::now();
        self.save_state();
    }

    fn check_audio_route(&mut self, cx: &mut Context<Self>) {
        if !cfg!(target_os = "linux") {
            return;
        }
        if self.audio_check_running
            || Instant::now() < self.audio_check_after
            || !self.sink.as_ref().is_some_and(|sink| !sink.empty())
        {
            return;
        }
        self.audio_check_running = true;
        self.audio_check_after = Instant::now() + Duration::from_secs(1);
        let selection = self.audio_output.clone();
        let pause_enabled = self.pause_on_disconnect;
        let previously_headphones = self.headphones_active;

        cx.spawn(async move |this, cx| {
            let requested = selection.clone();
            let result = cx
                .background_executor()
                .spawn(async move {
                    let pid = std::process::id().to_string();
                    let inputs = pulse_entries("sink-inputs").unwrap_or_default();
                    let input = inputs.iter().find(|stream| {
                        stream["properties"]["application.process.id"].as_str()
                            == Some(pid.as_str())
                    });
                    let sinks = pulse_entries("sinks")?;
                    let current = input.and_then(|stream| {
                        sinks.iter().find(|sink| sink["index"] == stream["sink"])
                    });
                    let target = requested
                        .as_deref()
                        .and_then(|name| {
                            sinks
                                .iter()
                                .find(|sink| sink["name"].as_str() == Some(name))
                        })
                        .or_else(|| {
                            let default = pactl(&["get-default-sink"])?;
                            sinks
                                .iter()
                                .find(|sink| sink["name"].as_str() == Some(default.as_str()))
                        });
                    let headphones = current.or(target).is_some_and(is_headphone_output);
                    if pause_enabled && previously_headphones && !headphones {
                        return Some((false, true));
                    }
                    if let (Some(input), Some(target)) = (input, target) {
                        if current != Some(target) {
                            let id = input["index"].as_u64()?.to_string();
                            let name = target["name"].as_str()?;
                            if pause_enabled
                                && previously_headphones
                                && !is_headphone_output(target)
                            {
                                return Some((false, true));
                            }
                            if pactl(&["move-sink-input", &id, name]).is_some() {
                                return Some((is_headphone_output(target), false));
                            }
                        }
                    }
                    Some((headphones, false))
                })
                .await;

            this.update(cx, |this, cx| {
                this.audio_check_running = false;
                if this.audio_output != selection || this.pause_on_disconnect != pause_enabled {
                    return;
                }
                if let Some((headphones, disconnected)) = result {
                    this.headphones_active = headphones;
                    if disconnected
                        && this
                            .sink
                            .as_ref()
                            .is_some_and(|s| !s.is_paused() && !s.empty())
                    {
                        this.toggle();
                        cx.notify();
                    }
                }
            })
            .ok();
        })
        .detach();
    }
}
