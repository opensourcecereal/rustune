use gpui::{prelude::*, *};
use std::{
    cell::RefCell,
    io::{Cursor, Read},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    rc::Rc,
    sync::{Arc, mpsc},
};

const WIDTH: u32 = 640;
const HEIGHT: u32 = 360;
const FRAME_BYTES: usize = (WIDTH * HEIGHT * 4) as usize;

pub(crate) enum Wallpaper {
    Picture(Arc<Image>),
    Gif {
        moving: Arc<Image>,
        still: Arc<Image>,
    },
    Video(Rc<RefCell<Video>>),
}

impl Wallpaper {
    pub(crate) fn load(path: &Path) -> Option<Self> {
        if !path.is_file() {
            return None;
        }
        let extension = path
            .extension()
            .and_then(|ext| ext.to_str())
            .unwrap_or_default();
        if matches!(
            extension.to_ascii_lowercase().as_str(),
            "mp4" | "webm" | "mkv" | "mov" | "avi" | "m4v"
        ) {
            return Video::load(path).map(|video| Self::Video(Rc::new(RefCell::new(video))));
        }

        let reader = ::image::ImageReader::open(path)
            .ok()?
            .with_guessed_format()
            .ok()?;
        let is_gif = reader.format() == Some(::image::ImageFormat::Gif);
        let still = reader.decode().ok()?.thumbnail(2560, 2560);
        let mut png = Cursor::new(Vec::new());
        still.write_to(&mut png, ::image::ImageFormat::Png).ok()?;
        let still = Arc::new(Image::from_bytes(ImageFormat::Png, png.into_inner()));

        if is_gif {
            let moving = Arc::new(Image::from_bytes(
                ImageFormat::Gif,
                std::fs::read(path).ok()?,
            ));
            Some(Self::Gif { moving, still })
        } else {
            Some(Self::Picture(still))
        }
    }

    pub(crate) fn painted_video_frame(&self) -> Option<Arc<RenderImage>> {
        match self {
            Self::Video(video) => video.borrow().painted.clone(),
            _ => None,
        }
    }

    pub(crate) fn layer(&self, window: &mut Window, animate: bool, dimming: u32) -> Div {
        let media = match self {
            Self::Picture(image) => img(image.clone())
                .size_full()
                .object_fit(ObjectFit::Cover)
                .into_any_element(),
            Self::Gif { moving, still } => {
                let image = if animate { moving } else { still };
                img(image.clone())
                    .size_full()
                    .object_fit(ObjectFit::Cover)
                    .id("wallpaper-gif")
                    .into_any_element()
            }
            Self::Video(video) => {
                let frame = video.borrow_mut().frame(window, animate);
                img(frame)
                    .size_full()
                    .object_fit(ObjectFit::Cover)
                    .into_any_element()
            }
        };
        let alpha = dimming.min(100) * 255 / 100;
        div()
            .relative()
            .size_full()
            .overflow_hidden()
            .child(media)
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .bg(rgba(alpha)),
            )
    }
}

pub(crate) struct Video {
    path: PathBuf,
    poster: Arc<RenderImage>,
    latest: Arc<RenderImage>,
    painted: Option<Arc<RenderImage>>,
    stream: Option<Stream>,
    failed: bool,
}

impl Video {
    fn load(path: &Path) -> Option<Self> {
        let output = decoder(path, false).output().ok()?;
        if !output.status.success() {
            return None;
        }
        let poster = make_frame(output.stdout)?;
        Some(Self {
            path: path.to_path_buf(),
            latest: poster.clone(),
            poster,
            painted: None,
            stream: None,
            failed: false,
        })
    }

    fn frame(&mut self, window: &mut Window, animate: bool) -> Arc<RenderImage> {
        if animate {
            if self.stream.is_none() && !self.failed {
                self.stream = Stream::open(&self.path);
                self.failed = self.stream.is_none();
            }
            if let Some(stream) = &self.stream {
                match stream.frames.try_recv() {
                    Ok(frame) => self.latest = frame,
                    Err(mpsc::TryRecvError::Empty) => {}
                    Err(mpsc::TryRecvError::Disconnected) => self.failed = true,
                }
                if self.failed {
                    self.stream = None;
                } else {
                    window.request_animation_frame();
                }
            }
        } else {
            self.stream = None;
            self.failed = false;
        }

        let frame = if animate { &self.latest } else { &self.poster }.clone();
        if self
            .painted
            .as_ref()
            .is_none_or(|old| !Arc::ptr_eq(old, &frame))
        {
            if let Some(old) = self.painted.replace(frame.clone()) {
                let _ = window.drop_image(old);
            }
        }
        frame
    }
}

fn make_frame(bytes: Vec<u8>) -> Option<Arc<RenderImage>> {
    if bytes.len() != FRAME_BYTES {
        return None;
    }
    let image = ::image::RgbaImage::from_raw(WIDTH, HEIGHT, bytes)?;
    Some(Arc::new(RenderImage::new(vec![::image::Frame::new(image)])))
}

fn decoder(path: &Path, looping: bool) -> Command {
    let mut command = Command::new("ffmpeg");
    command.args(["-nostdin", "-hide_banner", "-loglevel", "error"]);
    if looping {
        command.args(["-re", "-stream_loop", "-1"]);
    }
    command
        .args(["-protocol_whitelist", "file,pipe", "-i"])
        .arg(path)
        .args([
            "-map",
            "0:v:0",
            "-an",
            "-sn",
            "-dn",
            "-vf",
            "fps=15,scale=640:360:force_original_aspect_ratio=increase,crop=640:360,setsar=1",
            "-threads",
            "1",
            "-pix_fmt",
            "bgra",
        ]);
    if !looping {
        command.args(["-frames:v", "1"]);
    }
    command
        .args(["-f", "rawvideo", "pipe:1"])
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    command
}

struct Stream {
    child: Child,
    frames: mpsc::Receiver<Arc<RenderImage>>,
}

impl Stream {
    fn open(path: &Path) -> Option<Self> {
        let mut child = decoder(path, true).spawn().ok()?;
        let mut output = child.stdout.take()?;
        let (sender, frames) = mpsc::sync_channel(1);
        std::thread::spawn(move || {
            loop {
                let mut bytes = vec![0; FRAME_BYTES];
                if output.read_exact(&mut bytes).is_err() {
                    break;
                }
                let Some(frame) = make_frame(bytes) else {
                    break;
                };
                if sender.send(frame).is_err() {
                    break;
                }
            }
        });
        Some(Self { child, frames })
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
