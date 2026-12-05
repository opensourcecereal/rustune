use crate::{player::Repeat, seek::SeekSource};
use rodio::{Source, source::UniformSourceIterator};
use std::{
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering::Relaxed},
    },
    time::Duration,
};

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Preset {
    pub start: Duration,
    pub end: Option<Duration>,
    pub skip: Option<(Duration, Duration)>,
}

impl Preset {
    pub fn parse_time(value: &str) -> Option<Option<Duration>> {
        let value = value.trim();
        if value.is_empty() {
            return Some(None);
        }
        let seconds = if let Some((minutes, seconds)) = value.split_once(':') {
            let seconds = seconds.parse::<f64>().ok()?;
            if !(0.0..60.0).contains(&seconds) {
                return None;
            }
            minutes.parse::<u32>().ok()? as f64 * 60.0 + seconds
        } else {
            value.parse().ok()?
        };
        Some(Some(Duration::try_from_secs_f64(seconds).ok()?))
    }

    pub fn from_fields(fields: &[String; 4], duration: Duration) -> Option<Self> {
        let time = Self::parse_time;
        let start = time(&fields[0])?.unwrap_or_default();
        let end = time(&fields[1])?;
        let limit = end.unwrap_or(duration);
        if (!limit.is_zero() && start >= limit)
            || (end.is_some() && (limit.is_zero() || (!duration.is_zero() && limit > duration)))
            || (!start.is_zero() && duration.is_zero() && end.is_none())
        {
            return None;
        }
        let skip = match (time(&fields[2])?, time(&fields[3])?) {
            (None, None) => None,
            (Some(a), Some(b)) if start < a && a < b && b < limit => Some((a, b)),
            _ => return None,
        };
        Some(Self { start, end, skip })
    }

    pub fn seek(self, pos: Duration, duration: Duration) -> Duration {
        let end = self.end.unwrap_or(duration);
        let mut pos = pos.max(self.start);
        if !end.is_zero() {
            pos = pos.min(
                end.saturating_sub(Duration::from_millis(10))
                    .max(self.start),
            );
        }
        if let Some((a, b)) = self.skip
            && (a..b).contains(&pos)
        {
            pos = b;
        }
        pos
    }
}

pub(crate) type Opened = (SeekSource, Option<SeekSource>);

pub(crate) fn open_at(
    path: &std::path::Path,
    position: Duration,
    preset: Preset,
    cancelled: Option<Arc<AtomicBool>>,
) -> Option<Opened> {
    let source = crate::seek::open(path, position, cancelled.clone())?;
    let tail = match preset.skip {
        Some((a, b)) if position < a => Some(crate::seek::open(path, b, cancelled)?),
        _ => None,
    };
    Some((source, tail))
}

pub(crate) struct NextTrack {
    pub path: PathBuf,
    pub repeat: Repeat,
    pub seed: u64,
    pub start: Duration,
}

#[derive(Clone, Copy)]
pub(crate) struct Format {
    channels: u16,
    rate: u32,
}

impl Format {
    pub fn from_source(source: &SeekSource) -> Self {
        Self {
            channels: source.channels().max(2),
            rate: source.sample_rate(),
        }
    }
}

pub(crate) struct Track {
    samples: UniformSourceIterator<SeekSource, f32>,
    first_sample: Option<f32>,
    frames: Arc<AtomicU64>,
    gain: f32,
    end_sample: Option<u64>,
    cut: Option<(u64, UniformSourceIterator<SeekSource, f32>)>,
    timeline: Arc<AtomicU64>,
    skipped_frames: u64,
    skip_size: u64,
}

impl Track {
    pub fn new(source: SeekSource, format: Format, gain: f32) -> Option<Self> {
        if source.channels() > format.channels {
            return None;
        }
        let mut samples = UniformSourceIterator::new(source, format.channels, format.rate);
        let first = samples.next()?;
        Some(Self {
            samples,
            first_sample: Some(first),
            frames: Arc::default(),
            gain,
            end_sample: None,
            cut: None,
            timeline: Arc::default(),
            skipped_frames: 0,
            skip_size: 0,
        })
    }

    pub fn with_preset(
        mut self,
        format: Format,
        position: Duration,
        preset: Preset,
        tail: Option<SeekSource>,
    ) -> Self {
        let frames = |d: Duration| (d.as_secs_f64() * f64::from(format.rate)).round() as u64;
        let channels = u64::from(format.channels);
        self.end_sample = preset
            .end
            .map(|end| frames(end.saturating_sub(position)).saturating_mul(channels));
        if let Some(((a, b), tail)) = preset.skip.zip(tail) {
            self.cut = Some((
                frames(a.saturating_sub(position)).saturating_mul(channels),
                UniformSourceIterator::new(tail, format.channels, format.rate),
            ));
            self.skip_size = frames(b - a);
        }
        self
    }
}

#[derive(Default)]
pub(crate) struct Slot {
    pub next: Option<(NextTrack, Track)>,
    pub started: Option<(NextTrack, Arc<AtomicU64>, Arc<AtomicU64>)>,
}

pub(crate) struct Playback {
    pub format: Format,
    pub slot: Arc<Mutex<Slot>>,
    pub frames: Arc<AtomicU64>,
    pub timeline: Arc<AtomicU64>,
}

impl Playback {
    pub fn new(
        track: Track,
        format: Format,
        replaygain: Arc<AtomicBool>,
    ) -> (Self, impl Source<Item = f32>) {
        let slot = Arc::new(Mutex::new(Slot::default()));
        let playback = Self {
            format,
            slot: slot.clone(),
            frames: track.frames.clone(),
            timeline: track.timeline.clone(),
        };
        let source = Stream {
            track,
            format,
            slot,
            position: 0,
            replaygain,
        };
        (playback, source)
    }

    pub fn position(&self) -> Duration {
        Duration::from_secs_f64(self.frames.load(Relaxed) as f64 / f64::from(self.format.rate))
    }

    pub fn elapsed_on_timeline(&self) -> Duration {
        Duration::from_secs_f64(self.timeline.load(Relaxed) as f64 / f64::from(self.format.rate))
    }
}

// One source stays attached to Rodio across track boundaries. The next decoder
// is opened on a worker and is ready to supply the next sample at EOF.
struct Stream {
    track: Track,
    format: Format,
    slot: Arc<Mutex<Slot>>,
    position: u64,
    replaygain: Arc<AtomicBool>,
}

impl Stream {
    fn publish_position(&self) {
        self.track
            .frames
            .store(self.position / u64::from(self.format.channels), Relaxed);
        self.track.timeline.store(
            self.position / u64::from(self.format.channels) + self.track.skipped_frames,
            Relaxed,
        );
    }
}

impl Iterator for Stream {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        loop {
            if self
                .track
                .cut
                .as_ref()
                .is_some_and(|(at, _)| self.position >= *at)
            {
                let (_, tail) = self.track.cut.take().unwrap();
                self.track.samples = tail;
                self.track.first_sample = None;
                self.track.skipped_frames = self.track.skip_size;
                self.publish_position();
            }
            let skipped = self.track.skipped_frames * u64::from(self.format.channels);
            let at_end = self
                .track
                .end_sample
                .is_some_and(|end| self.position + skipped >= end);
            let sample = if at_end {
                None
            } else {
                self.track
                    .first_sample
                    .take()
                    .or_else(|| self.track.samples.next())
            };
            if let Some(sample) = sample {
                self.position += 1;
                if self.position % 256 == 0 {
                    self.publish_position();
                }
                let gain = if self.replaygain.load(Relaxed) {
                    self.track.gain
                } else {
                    1.0
                };
                return Some(sample * gain);
            }

            self.publish_position();
            let mut slot = self.slot.lock().unwrap();
            let (next, track) = slot.next.take()?;
            slot.started = Some((next, track.frames.clone(), track.timeline.clone()));
            drop(slot);
            self.track = track;
            self.position = 0;
        }
    }
}

impl Source for Stream {
    fn current_frame_len(&self) -> Option<usize> {
        None
    }
    fn channels(&self) -> u16 {
        self.format.channels
    }
    fn sample_rate(&self) -> u32 {
        self.format.rate
    }
    fn total_duration(&self) -> Option<Duration> {
        None
    }
}
