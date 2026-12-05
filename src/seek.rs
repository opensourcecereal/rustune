use rodio::{Decoder, Source};
use std::{
    fs::File,
    io::BufReader,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

pub(crate) type SeekSource = Box<dyn Source<Item = i16> + Send>;

pub(crate) struct Request {
    pub position: Duration,
    pub cancelled: Arc<AtomicBool>,
}

impl Drop for Request {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }
}

pub(crate) fn open(
    path: &Path,
    position: Duration,
    cancelled: Option<Arc<AtomicBool>>,
) -> Option<SeekSource> {
    let decoder = || Decoder::new(BufReader::new(File::open(path).ok()?)).ok();
    let mut source = decoder()?;
    if position.is_zero() || source.try_seek(position).is_ok() {
        return Some(Box::new(source));
    }

    // A failed native seek may have moved the decoder. Restart before skipping.
    let mut skipped = Interruptible {
        source: decoder()?,
        cancelled,
    }
    .skip_duration(position);
    if skipped.inner().cancelled() {
        return None;
    }
    skipped.inner_mut().cancelled = None;
    Some(Box::new(skipped))
}

struct Interruptible {
    source: Decoder<BufReader<File>>,
    cancelled: Option<Arc<AtomicBool>>,
}

impl Interruptible {
    fn cancelled(&self) -> bool {
        self.cancelled
            .as_ref()
            .is_some_and(|flag| flag.load(Ordering::Relaxed))
    }
}

impl Iterator for Interruptible {
    type Item = i16;

    fn next(&mut self) -> Option<Self::Item> {
        if self.cancelled() {
            None
        } else {
            self.source.next()
        }
    }
}

impl Source for Interruptible {
    fn current_frame_len(&self) -> Option<usize> {
        if self.cancelled() {
            Some(0)
        } else {
            self.source.current_frame_len()
        }
    }

    fn channels(&self) -> u16 {
        self.source.channels()
    }

    fn sample_rate(&self) -> u32 {
        self.source.sample_rate()
    }

    fn total_duration(&self) -> Option<Duration> {
        self.source.total_duration()
    }
}
