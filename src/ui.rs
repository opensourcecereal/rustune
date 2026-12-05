use crate::lyrics::Lyrics;
use crate::player::{CreateStep, Player, Repeat, Tab};
use crate::waveform::BARS;
use gpui::{prelude::*, *};
use std::{sync::Arc, time::Duration};

const SEEK_W: f32 = 360.0;
const VOL_W: f32 = 240.0;
const WAVE_H: f32 = 44.0;

// where along a bar (0.0 to 1.0) the mouse is; works even outside the bar
fn frac_in(b: Bounds<Pixels>, x: Pixels) -> f32 {
    let w: f32 = b.size.width.into();
    if w <= 0.0 {
        return 0.0;
    }
    let left: f32 = b.origin.x.into();
    let xf: f32 = x.into();
    ((xf - left) / w).clamp(0.0, 1.0)
}

const SLIDER_INSET: f32 = 7.0;

fn slider_fraction(mut bounds: Bounds<Pixels>, x: Pixels) -> f32 {
    bounds.origin.x += px(SLIDER_INSET);
    bounds.size.width -= px(2.0 * SLIDER_INSET);
    frac_in(bounds, x)
}

fn slider_thumb(fraction: f32) -> Div {
    div()
        .absolute()
        .left(relative(fraction))
        .top(px(-3.))
        .ml(px(-6.))
        .size(px(12.))
        .rounded_full()
        .bg(rgb(0xfff7f0))
}

fn slider_track(fraction: f32, inset: f32) -> Div {
    div()
        .absolute()
        .left(px(inset))
        .right(px(inset))
        .top(px(12.))
        .h(px(6.))
        .rounded_full()
        .bg(rgba(0xffffff30))
        .child(
            div()
                .h_full()
                .w(relative(fraction))
                .rounded_full()
                .bg(rgba(0xffffffcc)),
        )
        .child(slider_thumb(fraction))
}

// what is being dragged when you reorder songs
pub struct DragSong {
    pub index: usize,
    pub title: String,
}

// the little floating label that follows the mouse while dragging
pub struct DragPreview {
    pub title: String,
}

impl Render for DragPreview {
    fn render(&mut self, _w: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .px_3()
            .py_2()
            .rounded_lg()
            .bg(rgba(0x000000cc))
            .text_color(rgb(0xffffff))
            .child(self.title.clone())
    }
}

fn fmt_remaining(d: Duration) -> String {
    let mins = d.as_secs() / 60;
    if mins >= 60 {
        format!("{} hr {} min", mins / 60, mins % 60)
    } else {
        format!("{} min", mins)
    }
}

fn fmt_time(d: Duration) -> String {
    let s = d.as_secs();
    format!("{}:{:02}", s / 60, s % 60)
}

struct ButtonHint {
    text: SharedString,
    ready: bool,
}

impl Render for ButtonHint {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        if !self.ready {
            return div().w(px(0.)).h(px(0.));
        }
        div()
            .px_3()
            .py_2()
            .rounded_md()
            .text_sm()
            .bg(rgb(0x211c1a))
            .text_color(rgb(0xfff7f0))
            .border_1()
            .border_color(rgba(0xffffff26))
            .child(self.text.clone())
    }
}

pub(crate) trait ButtonTooltip {
    fn with_hint(self, text: impl Into<SharedString>) -> Self;
}

impl ButtonTooltip for Stateful<Div> {
    fn with_hint(self, text: impl Into<SharedString>) -> Self {
        let text = text.into();
        self.tooltip(move |window, cx| {
            cx.new(|cx: &mut Context<ButtonHint>| {
                cx.spawn_in(window, async move |this, cx| {
                    cx.background_executor().timer(Duration::from_secs(1)).await;
                    let _ = this.update_in(cx, |hint, window, cx| {
                        hint.ready = true;
                        cx.notify();
                        window.refresh();
                    });
                })
                .detach();
                ButtonHint {
                    text: text.clone(),
                    ready: false,
                }
            })
            .into()
        })
    }
}

fn round_btn(
    id: &'static str,
    glyph: impl Into<SharedString>,
    size: f32,
    active: bool,
    primary: bool,
) -> Stateful<Div> {
    let glyph: SharedString = glyph.into();
    let hint = match id {
        "folder" => "Add songs from folders",
        "add" => "Add audio files to the queue",
        "collapse" | "collapse2" => "Close sidebar",
        "sidebar-open" => "Open sidebar",
        "sidebar" if active => "Close sidebar",
        "sidebar" => "Open sidebar",
        "prev" | "mini-prev" => "Previous song",
        "next" | "mini-next" => "Next song",
        "backward" | "mini-backward" => "Jump backward in this song",
        "forward" | "mini-forward" => "Jump forward in this song",
        "toggle" | "mini-toggle" if glyph.as_str() == "❚❚" => "Pause",
        "toggle" | "mini-toggle" => "Play",
        "lyrics" if active => "Hide lyrics",
        "lyrics" | "mini-lyrics" => "Show lyrics",
        "fav" if active => "Remove from favorites",
        "fav" => "Add to favorites",
        "shuffle" if active => "Turn shuffle off",
        "shuffle" => "Turn shuffle on",
        "repeat" if glyph.as_str() == "↻1" => "Turn repeat off",
        "repeat" if active => "Replay this song once",
        "repeat" => "Repeat this song forever",
        "home-arrow" if glyph.as_str() == "→" => "Open Now Playing",
        "home-arrow" => "Go to Home",
        "edit-song" => "Edit song details and cover",
        "settings-gear" | "settings-gear-top" => "Open Settings",
        "set-close" => "Close Settings (Esc)",
        _ => glyph.as_str(),
    }
    .to_owned();
    let content = crate::icons::button_icon(glyph.as_str(), size, active)
        .unwrap_or_else(|| glyph.into_any_element());
    let transport = matches!(
        id,
        "prev"
            | "backward"
            | "toggle"
            | "forward"
            | "next"
            | "mini-prev"
            | "mini-backward"
            | "mini-toggle"
            | "mini-forward"
            | "mini-next"
    );
    let base = if transport {
        rgba(0)
    } else if id == "set-close" {
        rgb(WARM_BUTTON)
    } else if active {
        rgba(0xffffff55)
    } else if primary {
        rgba(0xffffff33)
    } else {
        rgba(0xffffff1c)
    };
    div()
        .id(id)
        .with_hint(hint)
        .w(px(size))
        .h(px(size))
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .cursor_pointer()
        .text_size(px(size * 0.36))
        .bg(base)
        .when(transport, |button| {
            button
                .flex_none()
                .opacity(0.82)
                .hover(|style| style.opacity(1.0))
        })
        .when(!transport, |button| {
            button.hover(move |style| {
                style.bg(if id == "set-close" {
                    rgb(WARM_BUTTON_HOVER)
                } else {
                    rgba(0xffffff4d)
                })
            })
        })
        .child(content)
}

fn playback_controls(glyph: &'static str, mini: bool, cx: &mut Context<Player>) -> Div {
    let ids = if mini {
        [
            "mini-prev",
            "mini-backward",
            "mini-toggle",
            "mini-forward",
            "mini-next",
        ]
    } else {
        ["prev", "backward", "toggle", "forward", "next"]
    };
    let (size, play_size) = if mini { (30.0, 36.0) } else { (46.0, 64.0) };
    let icons = ["◀◀", "⏪", glyph, "⏩", "▶▶"];

    div()
        .flex()
        .flex_none()
        .items_center()
        .when(!mini, |row| row.gap_1())
        .children(
            ids.into_iter()
                .zip(icons)
                .enumerate()
                .map(|(index, (id, icon))| {
                    round_btn(
                        id,
                        icon,
                        if index == 2 { play_size } else { size },
                        false,
                        false,
                    )
                    .on_click(cx.listener(move |player, _, _, cx| {
                        cx.stop_propagation();
                        match index {
                            0 => player.prev(),
                            1 | 3 => {
                                let step = Duration::from_secs(u64::from(player.cfg.seek_step));
                                player.seek_relative(step, index == 1, cx);
                            }
                            2 => player.toggle(),
                            4 => player.next(),
                            _ => unreachable!(),
                        }
                        cx.notify();
                    }))
                }),
        )
}

fn credit_icon(path: &str) -> Arc<Image> {
    let svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="48" height="48" viewBox="0 0 24 24"><path fill="#ffffff" d="{path}"/></svg>"##
    );
    Arc::new(Image::from_bytes(ImageFormat::Svg, svg.into_bytes()))
}

thread_local! {
    static DISCORD_CREDIT_ICON: Arc<Image> = credit_icon(concat!(
        "M20.317 4.3698a19.7913 19.7913 0 00-4.8851-1.5152.0741.0741 0 00-.0785.0371 ",
        "c-.211.3753-.4447.8648-.6083 1.2495-1.8447-.2762-3.68-.2762-5.4868 0 ",
        "-.1636-.3933-.4058-.8742-.6177-1.2495a.077.077 0 00-.0785-.037 ",
        "19.7363 19.7363 0 00-4.8852 1.515.0699.0699 0 00-.0321.0277 ",
        "C.5334 9.0458-.319 13.5799.0992 18.0578a.0824.0824 0 00.0312.0561 ",
        "c2.0528 1.5076 4.0413 2.4228 5.9929 3.0294a.0777.0777 0 00.0842-.0276 ",
        "c.4616-.6304.8731-1.2952 1.226-1.9942a.076.076 0 00-.0416-.1057 ",
        "c-.6528-.2476-1.2743-.5495-1.8722-.8923a.077.077 0 01-.0076-.1277 ",
        "c.1258-.0943.2517-.1923.3718-.2914a.0743.0743 0 01.0776-.0105 ",
        "c3.9278 1.7933 8.18 1.7933 12.0614 0a.0739.0739 0 01.0785.0095 ",
        "c.1202.099.246.1981.3728.2924a.077.077 0 01-.0066.1276 ",
        "12.2986 12.2986 0 01-1.873.8914.0766.0766 0 00-.0407.1067 ",
        "c.3604.698.7719 1.3628 1.225 1.9932a.076.076 0 00.0842.0286 ",
        "c1.961-.6067 3.9495-1.5219 6.0023-3.0294a.077.077 0 00.0313-.0552 ",
        "c.5004-5.177-.8382-9.6739-3.5485-13.6604a.061.061 0 00-.0312-.0286z ",
        "M8.02 15.3312c-1.1825 0-2.1569-1.0857-2.1569-2.419 ",
        "0-1.3332.9555-2.4189 2.157-2.4189 1.2108 0 2.1757 1.0952 2.1568 2.419 ",
        "0 1.3332-.9555 2.4189-2.1569 2.4189zm7.9748 0 ",
        "c-1.1825 0-2.1569-1.0857-2.1569-2.419 0-1.3332.9554-2.4189 2.1569-2.4189 ",
        "1.2108 0 2.1757 1.0952 2.1568 2.419 0 1.3332-.946 2.4189-2.1568 2.4189Z",
    ));
    static GITHUB_CREDIT_ICON: Arc<Image> = credit_icon(concat!(
        "M12 .297c-6.63 0-12 5.373-12 12 0 5.303 3.438 9.8 8.205 11.385 ",
        ".6.113.82-.258.82-.577 0-.285-.01-1.04-.015-2.04-3.338.724-4.042-1.61-4.042-1.61 ",
        "C4.422 18.07 3.633 17.7 3.633 17.7c-1.087-.744.084-.729.084-.729 ",
        "1.205.084 1.838 1.236 1.838 1.236 1.07 1.835 2.809 1.305 3.495.998 ",
        ".108-.776.417-1.305.76-1.605-2.665-.3-5.466-1.332-5.466-5.93 ",
        "0-1.31.465-2.38 1.235-3.22-.135-.303-.54-1.523.105-3.176 ",
        "0 0 1.005-.322 3.3 1.23.96-.267 1.98-.399 3-.405 1.02.006 2.04.138 3 .405 ",
        "2.28-1.552 3.285-1.23 3.285-1.23.645 1.653.24 2.873.12 3.176 ",
        ".765.84 1.23 1.91 1.23 3.22 0 4.61-2.805 5.625-5.475 5.92 ",
        ".42.36.81 1.096.81 2.22 0 1.606-.015 2.896-.015 3.286 0 .315.21.69.825.57 ",
        "C20.565 22.092 24 17.592 24 12.297c0-6.627-5.373-12-12-12",
    ));
}

fn cover_box(cover: Option<Arc<Image>>, size: f32, round_large: bool) -> AnyElement {
    match cover {
        Some(c) => {
            let holder = div()
                .w(px(size))
                .h(px(size))
                .flex_none()
                .overflow_hidden()
                .child({
                    let artwork = img(c).size_full().object_fit(ObjectFit::Cover);
                    if round_large {
                        artwork.rounded_xl()
                    } else if size >= 96.0 {
                        artwork.rounded_lg()
                    } else {
                        artwork.rounded_md()
                    }
                });
            if round_large {
                holder.rounded_xl().into_any_element()
            } else {
                holder.rounded_md().into_any_element()
            }
        }
        None => {
            let el = div()
                .w(px(size))
                .h(px(size))
                .flex_none()
                .bg(rgba(0xffffff1a))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(size * 0.4))
                .text_color(rgba(0xffffff55))
                .child("♪");
            if round_large {
                el.rounded_xl().into_any_element()
            } else {
                el.rounded_md().into_any_element()
            }
        }
    }
}

impl Player {
    // the lyrics panel in the middle
    fn lyrics_panel(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let cur_path = self
            .current
            .and_then(|i| self.songs.get(i))
            .map(|s| &s.path);
        let stale = match (cur_path, &self.lyrics_path) {
            (Some(a), Some(b)) => a != b,
            (Some(_), None) => true,
            _ => false,
        };

        let message = |text: &str| -> AnyElement {
            div()
                .flex_1()
                .flex()
                .flex_col()
                .text_center()
                .whitespace_normal()
                .items_center()
                .justify_center()
                .text_size(px(20.))
                .text_color(rgba(0xffffffaa))
                .child(div().w_full().child(text.to_string()))
                .into_any_element()
        };

        let body: AnyElement = if cur_path.is_none() {
            message("Play a song to see its lyrics")
        } else if stale {
            message("Looking for lyrics…")
        } else {
            match &self.lyrics {
                Lyrics::Idle | Lyrics::Loading => message("Looking for lyrics…"),
                Lyrics::Off => message(
                    "Online lyrics are turned off. You can turn them on in Settings, under Tracks.",
                ),
                Lyrics::NotFound => div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap_2()
                    .child(
                        div()
                            .text_size(px(20.))
                            .text_color(rgba(0xffffffaa))
                            .child("No lyrics found for this song"),
                    )
                    .child(
                        div()
                            .text_size(px(15.))
                            .text_center()
                            .text_color(rgba(0xffffff77))
                            .child("Try typing the name of the song and author on customization"),
                    )
                    .into_any_element(),
                Lyrics::Instrumental => message("Instrumental ♪"),
                Lyrics::Failed => message(
                    "Couldn't reach the lyrics service. Check your internet, then switch lyrics off and on to retry.",
                ),
                Lyrics::Plain(lines) => div()
                    .id("plain-lyrics")
                    .flex_1()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .children(if self.cfg.sync_note {
                        Some(
                            div()
                                .text_sm()
                                .text_color(rgba(0xffffff66))
                                .child("These lyrics aren't synced, so they can't follow the song"),
                        )
                    } else {
                        None
                    })
                    .children(lines.iter().map(|l| -> AnyElement {
                        if l.is_empty() {
                            div().h(px(14.)).into_any_element()
                        } else {
                            div()
                                .text_size(px(24.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgba(0xffffffdd))
                                .child(l.clone())
                                .into_any_element()
                        }
                    }))
                    .into_any_element(),
                Lyrics::Synced(lines) => {
                    let idx = self.current_line();
                    let target = idx.unwrap_or(0);

                    // glide: a fixed-length animation starts whenever the current line changes
                    let sb = &self.lyric_scroll;
                    let cb = sb.bounds();
                    if self.lyric_last.get() != Some(target) {
                        if let (Some(ib), Some(i0)) =
                            (sb.bounds_for_item(target + 1), sb.bounds_for_item(0))
                        {
                            let h: f32 = cb.size.height.into();
                            let cy: f32 = (ib.center().y - i0.origin.y).into();
                            let goal: f32 = (h / 2.0 - cy).min(0.0);
                            let start: f32 = sb.offset().y.into();
                            let dy = goal - start;
                            if self.lyric_last.get().is_none() {
                                let mut off = sb.offset();
                                off.y = px(start + dy);
                                sb.set_offset(off);
                                self.lyric_anim.set(None);
                            } else {
                                self.lyric_anim.set(Some((
                                    std::time::Instant::now(),
                                    start,
                                    start + dy,
                                )));
                            }
                            self.lyric_last.set(Some(target));
                        }
                    }
                    if let Some((t0, a, b)) = self.lyric_anim.get() {
                        let t = (t0.elapsed().as_secs_f32() / 0.45).min(1.0);
                        let e = 1.0 - (1.0 - t).powi(3);
                        let mut off = sb.offset();
                        off.y = px(a + (b - a) * e);
                        sb.set_offset(off);
                        if t >= 1.0 {
                            self.lyric_anim.set(None);
                        } else {
                            window.request_animation_frame();
                        }
                    }

                    let rows: Vec<Stateful<Div>> = lines
                        .iter()
                        .enumerate()
                        .map(|(n, (t, text))| {
                            let t = *t;
                            let color = match idx {
                                Some(c) if n == c => rgba(0xffffffff),
                                Some(c) if n < c => rgba(0xffffffb0),
                                _ => rgba(0xffffff55),
                            };
                            let shown = if text.is_empty() {
                                "♪".to_string()
                            } else {
                                text.clone()
                            };
                            div()
                                .id(("lyric", n))
                                .with_hint("Jump to this lyric")
                                .flex_none()
                                .cursor_pointer()
                                .text_size(px(30.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(color)
                                .hover(|s| s.text_color(rgba(0xffffffff)))
                                .child(shown)
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.queue_seek(t, cx);
                                    cx.notify();
                                }))
                        })
                        .collect();
                    div()
                        .id("synced-lyrics")
                        .flex_1()
                        .overflow_y_scroll()
                        .track_scroll(&self.lyric_scroll)
                        .flex()
                        .flex_col()
                        .gap_4()
                        .child(div().h(px(300.)).flex_none())
                        .children(rows)
                        .child(div().h(px(300.)).flex_none())
                        .into_any_element()
                }
            }
        };

        div()
            .flex_1()
            .min_w_0()
            .overflow_hidden()
            .h_full()
            .p_4()
            .child(
                div()
                    .size_full()
                    .rounded_xl()
                    .bg(rgba(0x00000040))
                    .p_8()
                    .flex()
                    .flex_col()
                    .overflow_hidden()
                    .child(body),
            )
    }
}

impl Render for Player {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let playing = self.sink.as_ref().map(|s| !s.is_paused()).unwrap_or(false);
        let toggle_glyph = if playing { "❚❚" } else { "▶" };
        let repeat_glyph = if matches!(self.repeat, Repeat::Once | Repeat::ReplayingOnce) {
            "↻1"
        } else {
            "↻"
        };

        let (now_title, now_artist, now_album, now_cover) =
            match self.current.and_then(|i| self.songs.get(i)) {
                Some(s) => (
                    s.title.clone(),
                    s.artist.clone(),
                    s.album.clone(),
                    s.cover.clone(),
                ),
                None => (
                    "Nothing playing".to_string(),
                    "Add some songs to begin".to_string(),
                    String::new(),
                    None,
                ),
            };

        // ---------- search + playlist rows ----------
        let q = self.query.to_lowercase();
        let queue: Vec<usize> = match &self.ctx {
            Some(order) => order
                .iter()
                .filter_map(|path| self.songs.iter().position(|song| &song.path == path))
                .collect(),
            None => (0..self.songs.len()).collect(),
        };
        let visible: Vec<usize> = queue
            .iter()
            .copied()
            .filter(|&i| {
                if q.is_empty() {
                    return true;
                }
                let s = &self.songs[i];
                s.title.to_lowercase().contains(&q)
                    || s.artist.to_lowercase().contains(&q)
                    || s.album.to_lowercase().contains(&q)
            })
            .collect();

        let rows: Vec<Stateful<Div>> = visible
            .iter()
            .map(|&i| {
                let song = &self.songs[i];
                let is_current = self.current == Some(i);
                div()
                    .id(("song", i))
                    .with_hint("Play this queued song")
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_3()
                    .px_2()
                    .py(px(if self.cfg.compact { 4. } else { 8. }))
                    .rounded_lg()
                    .cursor_pointer()
                    .bg(if is_current {
                        rgba(0xffffff26)
                    } else {
                        rgba(0x00000000)
                    })
                    .hover(|s| s.bg(rgba(0xffffff17)))
                    .on_drag(
                        DragSong {
                            index: i,
                            title: song.title.clone(),
                        },
                        |d: &DragSong, _, _, cx| {
                            cx.new(|_| DragPreview {
                                title: d.title.clone(),
                            })
                        },
                    )
                    .drag_over::<DragSong>(|s, _, _, _| s.bg(rgba(0xffffff40)))
                    .on_drop(cx.listener(move |this, d: &DragSong, _, cx| {
                        this.move_song(d.index, i);
                        cx.notify();
                    }))
                    .child(cover_box(
                        song.cover.clone(),
                        if self.cfg.compact { 32. } else { 44. },
                        false,
                    ))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .overflow_hidden()
                            .child(
                                div()
                                    .truncate()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(song.title.clone()),
                            )
                            .child(
                                div()
                                    .truncate()
                                    .text_sm()
                                    .text_color(rgba(0xffffff99))
                                    .child(song.artist.clone()),
                            ),
                    )
                    .child(
                        div()
                            .flex_none()
                            .text_sm()
                            .text_color(rgba(0xffffff80))
                            .child(fmt_time(song.duration)),
                    )
                    .child(
                        div()
                            .id(("rm", i))
                            .with_hint("Remove this song from the queue")
                            .flex_none()
                            .w(px(24.))
                            .h(px(24.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded_full()
                            .text_sm()
                            .text_color(rgba(0xffffff80))
                            .cursor_pointer()
                            .hover(|s| s.bg(rgba(0xffffff30)).text_color(rgba(0xffffffff)))
                            .child("✕")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.remove_song(i);
                                cx.notify();
                            })),
                    )
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener({
                            let rp = song.path.clone();
                            move |this, ev: &MouseDownEvent, window, cx| {
                                this.open_menu(rp.clone(), ev.position, window);
                                cx.notify();
                            }
                        }),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let on_home = this.show_home || this.current.is_none();
                        this.play_index(i);
                        this.show_home = on_home;
                        cx.notify();
                    }))
            })
            .collect();

        let from = queue
            .iter()
            .position(|&i| self.current == Some(i))
            .unwrap_or(0);
        let remaining: Duration = queue
            .iter()
            .skip(from)
            .map(|&i| self.songs[i].duration)
            .sum();
        let subtitle = if queue.is_empty() {
            "No songs yet".to_string()
        } else if !self.query.is_empty() {
            format!("{} of {} songs match", visible.len(), queue.len())
        } else {
            format!(
                "{} songs · {} remaining",
                queue.len(),
                fmt_remaining(remaining)
            )
        };

        if self.settings_pending {
            w.focus(&self.settings_focus);
            self.settings_pending = false;
        } else if self.edit_pending {
            w.focus(&self.edit_focus);
            self.edit_pending = false;
        } else if self.name_pending {
            w.focus(&self.name_focus);
            self.name_pending = false;
        } else if !self.focus_handle.is_focused(w)
            && !self.root_focus.is_focused(w)
            && !self.name_focus.is_focused(w)
            && !self.edit_focus.is_focused(w)
            && !self.settings_focus.is_focused(w)
        {
            w.focus(&self.root_focus);
        }
        let focused = self.focus_handle.is_focused(w);
        let (search_text, search_dim) = if focused {
            (format!("{}|", self.query), false)
        } else if self.query.is_empty() {
            ("Search queue".to_string(), true)
        } else {
            (self.query.clone(), false)
        };

        let search_box = div()
            .id("search")
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                let k = &ev.keystroke;
                if k.modifiers.control || k.modifiers.platform {
                    return;
                }
                match k.key.as_str() {
                    "backspace" => {
                        this.query.pop();
                    }
                    "escape" => {
                        this.query.clear();
                        window.blur();
                    }
                    _ => {
                        if let Some(ch) = &k.key_char {
                            if !ch.chars().any(|c| c.is_control()) {
                                this.query.push_str(ch);
                            }
                        }
                    }
                }
                cx.notify();
            }))
            .on_click(cx.listener(|this, _, window, _| {
                window.focus(&this.focus_handle);
            }))
            .cursor_text()
            .px_3()
            .py_2()
            .rounded_lg()
            .text_sm()
            .bg(if focused {
                rgba(0xffffff2e)
            } else {
                rgba(0xffffff1a)
            })
            .text_color(if search_dim {
                rgba(0xffffff80)
            } else {
                rgba(0xffffffff)
            })
            .child(search_text);

        let undo_removal = self.removed_from_queue.as_ref().map(|(_, song)| {
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_sm()
                        .child(format!("Removed {}", song.title)),
                )
                .child(
                    pill_btn_with_hint("undo-queue", "Undo", "Restore the last removed song")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.undo_queue_removal();
                            cx.notify();
                        })),
                )
        });

        let no_matches: Option<Div> = if visible.is_empty() && !queue.is_empty() {
            Some(
                div()
                    .p_3()
                    .text_sm()
                    .text_color(rgba(0xffffff99))
                    .child("No matching songs"),
            )
        } else {
            None
        };

        let sidebar_progress = self.sidebar_progress();
        let sidebar_target = if self.show_sidebar { 1.0 } else { 0.0 };
        if sidebar_progress != sidebar_target {
            w.request_animation_frame();
        }
        let sidebar: Option<Div> = if sidebar_progress > 0.0 && self.tab != Tab::Queue {
            Some(self.side_other(cx))
        } else if sidebar_progress > 0.0 {
            Some(
                div()
                    .w(px(340.))
                    .h_full()
                    .flex_none()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .p_3()
                    .bg(rgba(0x00000040))
                    .child(self.tab_bar(cx))
                    .child(div().text_lg().font_weight(FontWeight::BOLD).child("Queue"))
                    .child(div().text_sm().text_color(rgba(0xffffffaa)).child(subtitle))
                    .child(search_box)
                    .when(self.ctx.is_some(), |sidebar| {
                        sidebar.child(pill_btn("queue-all-songs", "All songs").on_click(
                            cx.listener(|this, _, _, cx| {
                                this.invalidate_gapless();
                                this.ctx = None;
                                cx.notify();
                            }),
                        ))
                    })
                    .children(no_matches)
                    .child(
                        div()
                            .id("list")
                            .flex()
                            .flex_col()
                            .gap_1()
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .children(rows),
                    )
                    .children(undo_removal)
                    .child(self.gear_row(cx)),
            )
        } else {
            None
        };

        // ---------- seek bar ----------
        let dur = self.current_duration();
        let shown_pos = match self.seek_drag {
            Some(f) => dur.mul_f32(f.clamp(0.0, 1.0)),
            None => self.seek_target_position(),
        };
        let seek_frac = if dur.is_zero() {
            0.0
        } else {
            (shown_pos.as_secs_f32() / dur.as_secs_f32()).clamp(0.0, 1.0)
        };

        let seek_rec = self.seek_bounds.clone();
        let slot = SEEK_W / BARS as f32;
        let wave_bars: Vec<Div> = (0..BARS)
            .map(|k| {
                let amp = self.wave.get(k).copied().unwrap_or(0.1).clamp(0.0, 1.0);
                let played = (k as f32 + 0.5) / BARS as f32 <= seek_frac;
                div()
                    .w(px(slot))
                    .h_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        div()
                            .w(px(2.))
                            .h(px((WAVE_H * amp).max(4.)))
                            .rounded_full()
                            .bg(if played {
                                rgba(0xffffffee)
                            } else {
                                rgba(0xffffff44)
                            }),
                    )
            })
            .collect();
        let plain = slider_track(seek_frac, 0.0).top(px((WAVE_H - 6.) / 2.));
        let seek_bar = div()
            .id("seek-bar")
            .with_hint("Seek within the current song")
            .relative()
            .w(px(SEEK_W))
            .h(px(WAVE_H))
            .flex()
            .flex_row()
            .cursor_pointer()
            .child(
                canvas(move |b, _, _| seek_rec.set(b), |_, _, _, _| {})
                    .absolute()
                    .size_full(),
            )
            .children(if self.cfg.waveform { wave_bars } else { vec![] })
            .children(if self.cfg.waveform { None } else { Some(plain) })
            .when(self.cfg.waveform && self.seek_drag.is_some(), |bar| {
                bar.child(slider_thumb(seek_frac).top(px((WAVE_H - 12.) / 2.)))
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, ev: &MouseDownEvent, _, cx| {
                    this.seek_drag = Some(frac_in(this.seek_bounds.get(), ev.position.x));
                    cx.notify();
                }),
            );

        let bar_width = SEEK_W;
        let seek_area = div().flex().flex_col().gap_1().child(seek_bar).child(
            div()
                .w(px(bar_width))
                .flex()
                .flex_row()
                .justify_between()
                .text_sm()
                .text_color(rgba(0xffffffaa))
                .child(fmt_time(shown_pos))
                .child(format!("-{}", fmt_time(dur.saturating_sub(shown_pos)))),
        );

        // ---------- volume bar ----------
        let vol_bar = self.volume_slider("vol-bar", VOL_W, cx);

        let viewport_height: f32 = w.viewport_size().height.into();
        let player_height = (viewport_height - self.wayland_titlebar_height(w) - 56.0).max(1.0);
        let compact = player_height < 520.0;
        let cover_size = (player_height - if compact { 345.0 } else { 400.0 }).clamp(0.0, 280.0);
        let main = div()
            .w_full()
            .h_full()
            .min_h_0()
            .py(px(if compact { 6. } else { 12. }))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_3()
            .when(compact, |main| main.gap_2())
            .children((cover_size >= 24.).then(|| cover_box(now_cover, cover_size, true)))
            .child(seek_area)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_1()
                    .w_full()
                    .min_w_0()
                    .px_3()
                    .child(
                        div()
                            .w_full()
                            .text_center()
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .text_size(px(if compact { 19. } else { 24. }))
                            .font_weight(FontWeight::BOLD)
                            .child(now_title),
                    )
                    .child(
                        div()
                            .w_full()
                            .text_center()
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .text_size(px(if compact { 14. } else { 16. }))
                            .child(now_artist),
                    )
                    .child(
                        div()
                            .text_sm()
                            .text_color(rgba(0xffffffaa))
                            .w_full()
                            .text_center()
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .child(now_album),
                    ),
            )
            .child(playback_controls(toggle_glyph, false, cx))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_3()
                    .child(div().text_color(rgba(0xffffffaa)).child("−"))
                    .child(vol_bar)
                    .child(div().text_color(rgba(0xffffffaa)).child("+")),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .gap_3()
                    .child(
                        round_btn("lyrics", "♫", 44., self.show_lyrics, false).on_click(
                            cx.listener(|this, _, _, cx| {
                                this.show_lyrics = !this.show_lyrics;
                                this.show_home = false;
                                if matches!(this.lyrics, Lyrics::Failed) {
                                    this.lyrics_path = None;
                                }
                                cx.notify();
                            }),
                        ),
                    )
                    .child(
                        round_btn("fav", "♥", 44., self.is_favorite(), false).on_click(
                            cx.listener(|this, _, _, cx| {
                                this.toggle_favorite();
                                cx.notify();
                            }),
                        ),
                    )
                    .child(
                        round_btn("shuffle", "⇄", 44., self.shuffle, false).on_click(cx.listener(
                            |this, _, _, cx| {
                                this.invalidate_gapless();
                                this.shuffle = !this.shuffle;
                                this.save_state();
                                cx.notify();
                            },
                        )),
                    )
                    .child(
                        round_btn(
                            "repeat",
                            repeat_glyph,
                            44.,
                            self.repeat != Repeat::Off,
                            false,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.invalidate_gapless();
                            this.repeat = match this.repeat {
                                Repeat::Off => Repeat::Forever,
                                Repeat::Forever => Repeat::Once,
                                Repeat::Once | Repeat::ReplayingOnce => Repeat::Off,
                            };
                            this.save_state();
                            cx.notify();
                        })),
                    ),
            );

        let main = div()
            .id("player-view")
            .h_full()
            .min_h_0()
            .min_w_0()
            .flex()
            .flex_col()
            .child(main);
        let main = if self.show_lyrics {
            main.w(px(440.)).flex_none()
        } else {
            main.flex_1()
        };
        let lyrics_panel: Option<Div> =
            if self.show_lyrics && self.current.is_some() && !self.show_home {
                Some(self.lyrics_panel(w, cx))
            } else {
                None
            };

        let main_area: AnyElement = if self.current.is_none() || self.show_home {
            let bar: Option<AnyElement> =
                self.current.and_then(|i| self.songs.get(i)).map(|song| {
                    let glyph = if playing { "❚❚" } else { "▶" };
                    let mini_vol = self.volume_slider("mini-vol", 90.0, cx);

                    let bar = div()
                        .id("mini-bar")
                        .with_hint("Open Now Playing")
                        .relative()
                        .w_full()
                        .min_w_0()
                        .occlude()
                        .overflow_hidden()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_3()
                        .px_3()
                        .py_2()
                        .rounded_xl()
                        .cursor_pointer()
                        .bg(rgba(0x000000a0))
                        .hover(|s| s.bg(rgba(0x000000c0)))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .items_center()
                                .gap_3()
                                .overflow_hidden()
                                .child(cover_box(song.cover.clone(), 44., false))
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .flex_1()
                                        .min_w_0()
                                        .overflow_hidden()
                                        .child(
                                            div()
                                                .truncate()
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .child(song.title.clone()),
                                        )
                                        .child(
                                            div()
                                                .truncate()
                                                .text_sm()
                                                .text_color(rgba(0xffffffaa))
                                                .child(song.artist.clone()),
                                        ),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_none()
                                .items_center()
                                .gap_2()
                                .child(round_btn("mini-lyrics", "♫", 34., false, false).on_click(
                                    cx.listener(|this, _, _, cx| {
                                        cx.stop_propagation();
                                        this.show_lyrics = true;
                                        this.show_home = false;
                                        if matches!(this.lyrics, Lyrics::Failed) {
                                            this.lyrics_path = None;
                                        }
                                        cx.notify();
                                    }),
                                ))
                                .child(playback_controls(glyph, true, cx)),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_1()
                                .min_w_0()
                                .justify_end()
                                .child(mini_vol.max_w_full()),
                        )
                        .child(
                            div()
                                .absolute()
                                .bottom_0()
                                .left_0()
                                .h(px(2.))
                                .w(relative(seek_frac))
                                .bg(rgba(0xffffffcc)),
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.show_home = false;
                            cx.notify();
                        }));

                    div()
                        .absolute()
                        .left_0()
                        .right_0()
                        .bottom(px(16.))
                        .px_4()
                        .flex()
                        .flex_row()
                        .justify_center()
                        .child(bar)
                        .with_animation(
                            "mini-bar-in",
                            Animation::new(self.anim(300)).with_easing(ease_in_out),
                            |el, d| el.opacity(d).bottom(px(-14.0 + 30.0 * d)),
                        )
                        .into_any_element()
                });
            div()
                .id("home-wrap")
                .flex()
                .flex_row()
                .flex_1()
                .min_w_0()
                .h_full()
                .relative()
                .child(self.home_view(cx).with_animation(
                    "home-in",
                    Animation::new(self.anim(260)).with_easing(ease_in_out),
                    |el, d| el.opacity(d),
                ))
                .children(bar)
                .into_any_element()
        } else {
            main.with_animation(
                "player-in",
                Animation::new(self.anim(240)).with_easing(ease_in_out),
                |el, d| el.opacity(d),
            )
            .into_any_element()
        };

        let arrow: Option<Stateful<Div>> =
            if self.current.is_some() && (self.show_home || !self.show_lyrics) {
                let glyph = if self.show_home { "→" } else { "←" };
                Some(
                    round_btn("home-arrow", glyph, 40., false, false)
                        .absolute()
                        .top_4()
                        .right_4()
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.show_home = !this.show_home;
                            cx.notify();
                        })),
                )
            } else {
                None
            };

        let sidebar_header = div()
            .absolute()
            .top_2()
            .left_3()
            .flex()
            .items_center()
            .gap_2()
            .child(
                round_btn("sidebar", "☰", 40., self.show_sidebar, false).on_click(cx.listener(
                    |this, _, _, cx| {
                        this.set_sidebar_visible(!this.show_sidebar);
                        cx.notify();
                    },
                )),
            )
            .child(
                round_btn("folder", "▤", 40., false, false).on_click(cx.listener(|_, _, _, cx| {
                    let rx = cx.prompt_for_paths(PathPromptOptions {
                        files: false,
                        directories: true,
                        multiple: true,
                        prompt: None,
                    });
                    cx.spawn(async move |this, cx| {
                        if let Ok(Ok(Some(paths))) = rx.await {
                            this.update(cx, |this, cx| {
                                this.add_folders(paths);
                                cx.notify();
                            })
                            .ok();
                        }
                    })
                    .detach();
                })),
            )
            .child(
                round_btn("add", "+", 40., false, false).on_click(cx.listener(|_, _, _, cx| {
                    let rx = cx.prompt_for_paths(PathPromptOptions {
                        files: true,
                        directories: false,
                        multiple: true,
                        prompt: None,
                    });
                    cx.spawn(async move |this, cx| {
                        if let Ok(Ok(Some(paths))) = rx.await {
                            this.update(cx, |this, cx| {
                                this.add_songs(paths);
                                cx.notify();
                            })
                            .ok();
                        }
                    })
                    .detach();
                })),
            )
            .when(sidebar_progress == 0.0, |header| {
                header.child(
                    round_btn("settings-gear-top", "⚙", 40., false, false).on_click(cx.listener(
                        |this, _, _, cx| {
                            this.open_settings();
                            cx.notify();
                        },
                    )),
                )
            });

        let edit_btn: Option<Stateful<Div>> = if self.current.is_some() && !self.show_home {
            Some(
                round_btn("edit-song", "✎", 40., false, false)
                    .absolute()
                    .top_4()
                    .right(px(if self.show_lyrics { 16. } else { 64. }))
                    .on_click(cx.listener(|this, _, _, cx| {
                        let path = this
                            .current
                            .and_then(|i| this.songs.get(i))
                            .map(|s| s.path.clone());
                        if let Some(p) = path {
                            this.open_edit(p);
                        }
                        cx.notify();
                    })),
            )
        } else {
            None
        };
        let overlay: Option<Stateful<Div>> = if self.edit_path.is_some() {
            Some(self.edit_overlay(cx))
        } else {
            None
        };

        let menu_ui: Option<Stateful<Div>> = if self.menu.is_some() {
            Some(self.context_menu(cx))
        } else {
            None
        };

        let settings_ui: Option<AnyElement> = if self.settings_open {
            Some(self.settings_panel(cx))
        } else {
            None
        };

        let (c_top, c_bottom) = self.background_colors();
        let waves = (self.cfg.warm_background && self.wallpaper.is_none() && self.setup.is_none())
            .then(|| {
                let animated = self.cfg.animations;
                if animated {
                    w.request_animation_frame();
                }
                canvas(
                    |_, _, _| (),
                    move |bounds, _, window, _| {
                        crate::setup::paint_setup_waves(bounds, window, animated);
                    },
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full()
            });
        for frame in self.retired_video_frames.drain(..) {
            let _ = w.drop_image(frame);
        }
        let wallpaper = if self.setup.is_none() {
            self.wallpaper.as_ref().map(|wallpaper| {
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .child(wallpaper.layer(w, self.cfg.animations, self.cfg.image_dimming))
            })
        } else {
            None
        };
        let content = div()
            .pt(px(56.))
            .flex()
            .flex_row()
            .flex_1()
            .min_h_0()
            .w_full()
            .relative()
            .overflow_hidden()
            .bg(linear_gradient(
                160.,
                linear_color_stop(rgb(c_top), 0.),
                linear_color_stop(rgb(c_bottom), 1.),
            ))
            .text_color(rgb(0xffffff))
            .track_focus(&self.root_focus)
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                if this.setup.is_some() {
                    return;
                }
                if this.focus_handle.is_focused(window)
                    || this.name_focus.is_focused(window)
                    || this.edit_focus.is_focused(window)
                    || this.settings_focus.is_focused(window)
                {
                    return;
                }
                let k = &ev.keystroke;
                if k.modifiers.control || k.modifiers.platform || k.modifiers.alt {
                    return;
                }
                match k.key.as_str() {
                    "space" => this.toggle(),
                    "left" | "right" => {
                        let step = Duration::from_secs(u64::from(this.cfg.seek_step));
                        this.seek_relative(step, k.key == "left", cx);
                    }
                    "up" => {
                        this.set_volume((this.volume + 0.05).min(1.0));
                        this.save_state();
                    }
                    "down" => {
                        this.set_volume((this.volume - 0.05).max(0.0));
                        this.save_state();
                    }
                    "escape" => {
                        this.menu = None;
                    }
                    "n" => this.next(),
                    "p" => this.prev(),
                    _ => return,
                }
                cx.notify();
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _: &MouseDownEvent, window, _| {
                    window.focus(&this.root_focus);
                }),
            )
            .capture_any_mouse_up(cx.listener(|this, ev: &MouseUpEvent, _, cx| {
                if ev.button != MouseButton::Left {
                    return;
                }
                if this.seek_drag.is_some() {
                    this.seek_drag = Some(frac_in(this.seek_bounds.get(), ev.position.x));
                    this.commit_seek(cx);
                    cx.notify();
                }
                if std::mem::take(&mut this.vol_drag) {
                    this.set_volume(slider_fraction(this.vol_bounds.get(), ev.position.x));
                    this.save_state();
                    cx.notify();
                }
            }))
            .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, _, cx| {
                if ev.dragging() {
                    if this.seek_drag.is_some() {
                        this.seek_drag = Some(frac_in(this.seek_bounds.get(), ev.position.x));
                        cx.notify();
                    }
                    if this.vol_drag {
                        this.set_volume(slider_fraction(this.vol_bounds.get(), ev.position.x));
                        cx.notify();
                    }
                }
                if (this.seek_drag.is_some() || this.vol_drag) && !ev.dragging() {
                    this.commit_seek(cx);
                    if this.vol_drag {
                        this.vol_drag = false;
                        this.save_state();
                    }
                    cx.notify();
                }
            }))
            .children(waves)
            .children(wallpaper)
            .when(sidebar_progress > 0.0, |content| {
                content.child(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .w(px(340. * sidebar_progress))
                        .h(px(56.))
                        .bg(rgba(0x00000040))
                        .opacity(sidebar_progress),
                )
            })
            .children(sidebar.map(|sb| {
                div()
                    .relative()
                    .h_full()
                    .flex_none()
                    .overflow_hidden()
                    .w(px(340. * sidebar_progress))
                    .child(
                        div()
                            .absolute()
                            .top_0()
                            .h_full()
                            .w(px(340.))
                            .left(px(-340. * (1.0 - sidebar_progress)))
                            .opacity(sidebar_progress)
                            .child(sb),
                    )
            }))
            .children(lyrics_panel)
            .child(main_area)
            .children(arrow)
            .child(sidebar_header)
            .children(edit_btn)
            .children(overlay)
            .children(menu_ui)
            .children(settings_ui)
            .children(self.setup_panel(w, cx));

        let height = self.wayland_titlebar_height(w);
        let titlebar = (height > 0.0).then(|| self.wayland_titlebar(w, cx, height));
        div()
            .size_full()
            .flex()
            .flex_col()
            .capture_key_down(|event: &KeyDownEvent, window, cx| {
                let key = &event.keystroke;
                if key.key.eq_ignore_ascii_case("f11")
                    && !key.modifiers.control
                    && !key.modifiers.alt
                    && !key.modifiers.platform
                    && !key.modifiers.shift
                {
                    if !event.is_held {
                        window.toggle_fullscreen();
                    }
                    cx.stop_propagation();
                }
            })
            .children(titlebar)
            .child(content)
    }
}

impl Player {
    fn wayland_titlebar(&self, window: &Window, cx: &mut Context<Self>, height: f32) -> Div {
        let button = |id, label| {
            pill_btn(id, label)
                .w(px(32.))
                .h(px(26.))
                .flex()
                .items_center()
                .justify_center()
        };
        let maximize = if window.is_maximized() { "❐" } else { "□" };
        div()
            .w_full()
            .h(px(height))
            .flex_none()
            .flex()
            .items_center()
            .gap_1()
            .pr_2()
            .bg(rgb(0x19191c))
            .text_color(rgb(0xffffff))
            .child(
                div()
                    .flex_1()
                    .h_full()
                    .flex()
                    .items_center()
                    .pl_3()
                    .text_sm()
                    .child("Rustune")
                    .on_mouse_down(MouseButton::Left, |_, window, _| window.start_window_move())
                    .on_mouse_down(MouseButton::Right, |event, window, _| {
                        window.show_window_menu(event.position);
                    }),
            )
            .child(button("window-minimize", "−").on_click(|_, window, _| window.minimize_window()))
            .child(
                button("window-maximize", maximize).on_click(|_, window, _| window.zoom_window()),
            )
            .child(
                button("window-close", "×").on_click(cx.listener(|this, _, window, _| {
                    this.save_state();
                    window.remove_window();
                })),
            )
    }

    // the little pill-shaped tab switcher at the top of the sidebar
    fn tab_bar(&self, cx: &mut Context<Self>) -> Div {
        let tabs = [
            (Tab::Queue, "Queue"),
            (Tab::Playlists, "Playlists"),
            (Tab::Recent, "Recent"),
        ];
        div()
            .flex()
            .flex_row()
            .gap_1()
            .p_1()
            .rounded_lg()
            .bg(rgba(0xffffff14))
            .children(tabs.into_iter().enumerate().map(|(n, (tab, name))| {
                let active = self.tab == tab;
                div()
                    .id(("tab", n))
                    .with_hint(format!("Open the {name} tab"))
                    .flex_1()
                    .flex()
                    .items_center()
                    .justify_center()
                    .py_1()
                    .rounded_md()
                    .text_sm()
                    .cursor_pointer()
                    .bg(if active {
                        rgba(0xffffff40)
                    } else {
                        rgba(0x00000000)
                    })
                    .text_color(if active {
                        rgba(0xffffffff)
                    } else {
                        rgba(0xffffffaa)
                    })
                    .hover(|s| s.bg(rgba(0xffffff26)))
                    .child(name)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.tab = tab;
                        cx.notify();
                    }))
            }))
    }

    // the sidebar for the Playlists and Recent tabs
    fn side_other(&self, cx: &mut Context<Self>) -> Div {
        let note = |text: &str| -> AnyElement {
            div()
                .p_3()
                .text_sm()
                .text_color(rgba(0xffffff99))
                .child(text.to_string())
                .into_any_element()
        };

        let (heading, subtitle, body): (String, String, AnyElement) = match self.tab {
            Tab::Recent => {
                let rows: Vec<Stateful<Div>> = self
                    .recent
                    .iter()
                    .enumerate()
                    .map(|(n, p)| {
                        let found = self.songs.iter().find(|s| &s.path == p);
                        let (title, artist, cover) = match found {
                            Some(s) => (s.title.clone(), s.artist.clone(), s.cover.clone()),
                            None => (
                                p.file_stem()
                                    .unwrap_or_default()
                                    .to_string_lossy()
                                    .to_string(),
                                String::new(),
                                None,
                            ),
                        };
                        let p2 = p.clone();
                        div()
                            .id(("recent", n))
                            .with_hint("Play this recent song")
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap_3()
                            .px_2()
                            .py_2()
                            .rounded_lg()
                            .cursor_pointer()
                            .hover(|s| s.bg(rgba(0xffffff17)))
                            .child(cover_box(cover, 44., false))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .flex_1()
                                    .overflow_hidden()
                                    .child(
                                        div()
                                            .truncate()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .child(title),
                                    )
                                    .child(
                                        div()
                                            .truncate()
                                            .text_sm()
                                            .text_color(rgba(0xffffff99))
                                            .child(artist),
                                    ),
                            )
                            .on_mouse_down(
                                MouseButton::Right,
                                cx.listener({
                                    let rp = p.clone();
                                    move |this, ev: &MouseDownEvent, window, cx| {
                                        this.open_menu(rp.clone(), ev.position, window);
                                        cx.notify();
                                    }
                                }),
                            )
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.play_from_recent(p2.clone());
                                cx.notify();
                            }))
                    })
                    .collect();
                let sub = if rows.is_empty() {
                    "Nothing yet".to_string()
                } else {
                    format!("{} songs", rows.len())
                };
                let body: AnyElement = if rows.is_empty() {
                    note("Songs you play will show up here")
                } else {
                    div()
                        .id("recent-list")
                        .flex()
                        .flex_col()
                        .gap_1()
                        .flex_1()
                        .overflow_y_scroll()
                        .children(rows)
                        .into_any_element()
                };
                ("Recently played".to_string(), sub, body)
            }
            _ => self.playlists_view(cx),
        };

        div()
            .w(px(340.))
            .h_full()
            .flex_none()
            .flex()
            .flex_col()
            .gap_2()
            .p_3()
            .bg(rgba(0x00000040))
            .child(self.tab_bar(cx))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .child(div().text_lg().font_weight(FontWeight::BOLD).child(heading))
                            .child(div().text_sm().text_color(rgba(0xffffffaa)).child(subtitle)),
                    ),
            )
            .child(body)
            .child(self.gear_row(cx))
    }
}

impl Player {
    // the Playlists tab: either the list of playlists, or the songs inside one
    fn playlists_view(&self, cx: &mut Context<Self>) -> (String, String, AnyElement) {
        let count_text = |n: usize| -> String {
            if n == 1 {
                "1 song".to_string()
            } else {
                format!("{} songs", n)
            }
        };
        let pill = pill_btn;

        if self.create != CreateStep::Closed {
            return self.create_view(cx);
        }
        let opened = self
            .open_pl
            .and_then(|id| self.pl_info(id).map(|info| (id, info)));

        if let Some((id, (name, order))) = opened {
            let order_rc = Arc::new(order.clone());
            let rows: Vec<Stateful<Div>> = order
                .iter()
                .enumerate()
                .map(|(n, p)| {
                    let found = self.songs.iter().find(|s| &s.path == p);
                    let (title, artist, cover) = match found {
                        Some(s) => (s.title.clone(), s.artist.clone(), s.cover.clone()),
                        None => (
                            p.file_stem()
                                .unwrap_or_default()
                                .to_string_lossy()
                                .to_string(),
                            String::new(),
                            None,
                        ),
                    };
                    let p2 = p.clone();
                    let p3 = p.clone();
                    let o2 = order_rc.clone();
                    div()
                        .id(("plsong", n))
                        .with_hint("Play this song from the playlist")
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_3()
                        .px_2()
                        .py_2()
                        .rounded_lg()
                        .cursor_pointer()
                        .hover(|s| s.bg(rgba(0xffffff17)))
                        .child(cover_box(cover, 44., false))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .flex_1()
                                .overflow_hidden()
                                .child(
                                    div()
                                        .truncate()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child(title),
                                )
                                .child(
                                    div()
                                        .truncate()
                                        .text_sm()
                                        .text_color(rgba(0xffffff99))
                                        .child(artist),
                                ),
                        )
                        .child(
                            div()
                                .id(("plrm", n))
                                .with_hint(if id == 0 {
                                    "Remove from favorites"
                                } else {
                                    "Remove from this playlist"
                                })
                                .flex_none()
                                .w(px(24.))
                                .h(px(24.))
                                .flex()
                                .items_center()
                                .justify_center()
                                .rounded_full()
                                .text_sm()
                                .text_color(rgba(0xffffff80))
                                .cursor_pointer()
                                .hover(|s| s.bg(rgba(0xffffff30)).text_color(rgba(0xffffffff)))
                                .child("✕")
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.remove_from_pl(id, &p3);
                                    cx.notify();
                                })),
                        )
                        .on_mouse_down(
                            MouseButton::Right,
                            cx.listener({
                                let rp = p.clone();
                                move |this, ev: &MouseDownEvent, window, cx| {
                                    this.open_menu(rp.clone(), ev.position, window);
                                    cx.notify();
                                }
                            }),
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.play_from_list((*o2).clone(), p2.clone());
                            cx.notify();
                        }))
                })
                .collect();

            let first = order.first().cloned();
            let play_order = order_rc.clone();
            let controls = div()
                .flex()
                .flex_row()
                .gap_2()
                .child(
                    pill("pl-back", "‹ Back").on_click(cx.listener(|this, _, _, cx| {
                        this.open_pl = None;
                        cx.notify();
                    })),
                )
                .child(
                    pill("pl-play", "▶ Play").on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(f) = first.clone() {
                            this.play_from_list((*play_order).clone(), f);
                            cx.notify();
                        }
                    })),
                )
                .children(if id != 0 {
                    Some(
                        destructive_button(pill("pl-del", "Delete")).on_click(cx.listener(
                            move |this, _, _, cx| {
                                this.delete_playlist(id);
                                cx.notify();
                            },
                        )),
                    )
                } else {
                    None
                });

            let list: AnyElement = if rows.is_empty() {
                div()
                    .p_3()
                    .text_sm()
                    .text_color(rgba(0xffffff99))
                    .child(if id == 0 {
                        "Tap ♥ while a song plays to add it here"
                    } else {
                        "No songs in this playlist yet"
                    })
                    .into_any_element()
            } else {
                div()
                    .id("pl-songs")
                    .flex()
                    .flex_col()
                    .gap_1()
                    .flex_1()
                    .overflow_y_scroll()
                    .children(rows)
                    .into_any_element()
            };

            let body = div()
                .flex()
                .flex_col()
                .gap_2()
                .flex_1()
                .overflow_hidden()
                .child(controls)
                .child(list)
                .into_any_element();
            return (name, count_text(order.len()), body);
        }

        let mut entries: Vec<(usize, String, usize)> =
            vec![(0, "Favorites".to_string(), self.favorites.len())];
        for (k, (n, ps)) in self.playlists.iter().enumerate() {
            entries.push((k + 1, n.clone(), ps.len()));
        }
        let total = entries.len();
        let rows: Vec<Stateful<Div>> = entries
            .into_iter()
            .map(|(id, name, count)| {
                let glyph = if id == 0 { "♥" } else { "♪" };
                div()
                    .id(("pl", id))
                    .with_hint(if id == 0 {
                        "Open Favorites"
                    } else {
                        "Open this playlist"
                    })
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_3()
                    .px_2()
                    .py_2()
                    .rounded_lg()
                    .cursor_pointer()
                    .hover(|s| s.bg(rgba(0xffffff17)))
                    .child(
                        div()
                            .w(px(44.))
                            .h(px(44.))
                            .flex_none()
                            .rounded_md()
                            .bg(rgba(0xffffff1a))
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(18.))
                            .text_color(rgba(0xffffffcc))
                            .child(glyph),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .overflow_hidden()
                            .child(
                                div()
                                    .truncate()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(name),
                            )
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(rgba(0xffffff99))
                                    .child(count_text(count)),
                            ),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.open_pl = Some(id);
                        cx.notify();
                    }))
            })
            .collect();
        let list = div()
            .id("pl-list")
            .flex()
            .flex_col()
            .gap_1()
            .flex_1()
            .overflow_y_scroll()
            .children(rows);
        let create_btn = div()
            .flex()
            .flex_row()
            .child(
                pill("pl-create", "+ Create").on_click(cx.listener(|this, _, _, cx| {
                    this.create = CreateStep::Choose;
                    cx.notify();
                })),
            );
        let body = div()
            .flex()
            .flex_col()
            .gap_2()
            .flex_1()
            .overflow_hidden()
            .child(create_btn)
            .child(list)
            .into_any_element();
        (
            "Playlists".to_string(),
            if total == 1 {
                "1 playlist".to_string()
            } else {
                format!("{} playlists", total)
            },
            body,
        )
    }
}

fn destructive_button(button: Stateful<Div>) -> Stateful<Div> {
    button
        .bg(rgb(0x942e36))
        .hover(|style| style.bg(rgb(0xb43a45)))
}

pub(crate) fn pill_btn(id: &'static str, label: &'static str) -> Stateful<Div> {
    pill_btn_with_hint(id, label, pill_hint(id, label))
}

fn pill_hint(id: &'static str, label: &'static str) -> &'static str {
    match id {
        "window-minimize" => "Minimize to the dock",
        "window-maximize" if label == "❐" => "Restore window size",
        "window-maximize" => "Maximize window",
        "window-close" => "Close Rustune",
        "wave_cache" => "Clear the waveform cache",
        "lyrics_cache" => "Clear the lyrics cache",
        "play_counts" => "Clear all play counts",
        "recent_history" => "Clear recently played history",
        "remove-folder" => "Stop scanning this folder",
        "pl-del" => "Delete this playlist",
        _ => label,
    }
}

pub(crate) fn pill_btn_with_hint(
    id: &'static str,
    label: &'static str,
    hint: impl Into<SharedString>,
) -> Stateful<Div> {
    styled_pill_btn(id, label, hint, rgba(0xffffff1a), rgba(0xffffff33))
}

pub(crate) const WARM_BUTTON: u32 = 0x70442f;
pub(crate) const WARM_BUTTON_ACTIVE: u32 = 0x925c37;
pub(crate) const WARM_BUTTON_HOVER: u32 = 0x995b39;

fn settings_pill_btn(id: &'static str, label: &'static str) -> Stateful<Div> {
    let destructive = matches!(
        id,
        "wave_cache"
            | "lyrics_cache"
            | "play_counts"
            | "recent_history"
            | "remove-folder"
            | "remove-wallpaper"
    );
    let (base, hover) = if destructive {
        (0x942e36, 0xb43a45)
    } else {
        (WARM_BUTTON, WARM_BUTTON_HOVER)
    };
    styled_pill_btn(id, label, pill_hint(id, label), rgb(base), rgb(hover))
}

fn styled_pill_btn(
    id: &'static str,
    label: &'static str,
    hint: impl Into<SharedString>,
    base: Rgba,
    over: Rgba,
) -> Stateful<Div> {
    div()
        .id(id)
        .with_hint(hint)
        .px_3()
        .py_1()
        .rounded_md()
        .text_sm()
        .cursor_pointer()
        .bg(base)
        .hover(move |s| s.bg(over))
        .child(label)
}

impl Player {
    fn create_view(&self, cx: &mut Context<Self>) -> (String, String, AnyElement) {
        match self.create {
            CreateStep::Pick => self.pick_view(cx),
            CreateStep::Name => self.name_view(cx),
            _ => self.choose_view(cx),
        }
    }

    fn choose_view(&self, cx: &mut Context<Self>) -> (String, String, AnyElement) {
        let card = |id: &'static str, title: &'static str, sub: &'static str| {
            div()
                .id(id)
                .with_hint(sub)
                .flex()
                .flex_col()
                .gap_1()
                .px_3()
                .py_3()
                .rounded_lg()
                .cursor_pointer()
                .bg(rgba(0xffffff14))
                .hover(|s| s.bg(rgba(0xffffff26)))
                .child(div().font_weight(FontWeight::SEMIBOLD).child(title))
                .child(div().text_sm().text_color(rgba(0xffffff99)).child(sub))
        };

        let files = card(
            "cr-files",
            "Add audio files",
            "Pick songs from your computer",
        )
        .on_click(cx.listener(|_, _, _, cx| {
            let rx = cx.prompt_for_paths(PathPromptOptions {
                files: true,
                directories: false,
                multiple: true,
                prompt: None,
            });
            cx.spawn(async move |this, cx| {
                if let Ok(Ok(Some(paths))) = rx.await {
                    this.update(cx, |this, cx| {
                        let audio: Vec<std::path::PathBuf> = paths
                            .into_iter()
                            .filter(|p| crate::song::is_audio(p))
                            .collect();
                        if !audio.is_empty() {
                            this.add_songs(audio.clone());
                            this.draft_songs = audio;
                            this.to_name();
                        }
                        cx.notify();
                    })
                    .ok();
                }
            })
            .detach();
        }));

        let queue = card(
            "cr-queue",
            "Choose from queue",
            "Tick songs you already added",
        )
        .on_click(cx.listener(|this, _, _, cx| {
            this.draft_songs.clear();
            this.create = CreateStep::Pick;
            cx.notify();
        }));

        let cancel = pill_btn("cr-cancel", "Cancel").on_click(cx.listener(|this, _, _, cx| {
            this.cancel_create();
            cx.notify();
        }));

        let body = div()
            .flex()
            .flex_col()
            .gap_2()
            .child(files)
            .child(queue)
            .child(div().flex().flex_row().child(cancel))
            .into_any_element();
        (
            "New playlist".to_string(),
            "How do you want to start?".to_string(),
            body,
        )
    }
}

impl Player {
    fn pick_view(&self, cx: &mut Context<Self>) -> (String, String, AnyElement) {
        let rows: Vec<Stateful<Div>> = self
            .songs
            .iter()
            .enumerate()
            .map(|(i, song)| {
                let ticked = self.draft_songs.contains(&song.path);
                let path = song.path.clone();
                div()
                    .id(("pick", i))
                    .with_hint(if ticked {
                        "Deselect this song"
                    } else {
                        "Select this song for the playlist"
                    })
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_3()
                    .px_2()
                    .py_2()
                    .rounded_lg()
                    .cursor_pointer()
                    .bg(if ticked {
                        rgba(0xffffff1f)
                    } else {
                        rgba(0x00000000)
                    })
                    .hover(|s| s.bg(rgba(0xffffff17)))
                    .child(
                        div()
                            .w(px(22.))
                            .h(px(22.))
                            .flex_none()
                            .rounded_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_sm()
                            .bg(if ticked {
                                rgba(0xffffffd0)
                            } else {
                                rgba(0xffffff1a)
                            })
                            .text_color(rgba(0x2a2142ff))
                            .child(if ticked { "✓" } else { "" }),
                    )
                    .child(cover_box(song.cover.clone(), 40., false))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .overflow_hidden()
                            .child(
                                div()
                                    .truncate()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(song.title.clone()),
                            )
                            .child(
                                div()
                                    .truncate()
                                    .text_sm()
                                    .text_color(rgba(0xffffff99))
                                    .child(song.artist.clone()),
                            ),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.toggle_draft(path.clone());
                        cx.notify();
                    }))
            })
            .collect();

        let list: AnyElement = if rows.is_empty() {
            div()
                .p_3()
                .text_sm()
                .text_color(rgba(0xffffff99))
                .child("Your queue is empty. Add songs first.")
                .into_any_element()
        } else {
            div()
                .id("pick-list")
                .flex()
                .flex_col()
                .gap_1()
                .flex_1()
                .overflow_y_scroll()
                .children(rows)
                .into_any_element()
        };

        let controls = div()
            .flex()
            .flex_row()
            .gap_2()
            .child(
                pill_btn("pk-cancel", "Cancel").on_click(cx.listener(|this, _, _, cx| {
                    this.cancel_create();
                    cx.notify();
                })),
            )
            .child(
                pill_btn("pk-next", "Next ›").on_click(cx.listener(|this, _, _, cx| {
                    if !this.draft_songs.is_empty() {
                        this.to_name();
                        cx.notify();
                    }
                })),
            );

        let body = div()
            .flex()
            .flex_col()
            .gap_2()
            .flex_1()
            .overflow_hidden()
            .child(list)
            .child(controls)
            .into_any_element();
        (
            "Choose songs".to_string(),
            format!("{} selected", self.draft_songs.len()),
            body,
        )
    }
}

impl Player {
    fn name_view(&self, cx: &mut Context<Self>) -> (String, String, AnyElement) {
        let dim = self.draft_name.is_empty();
        let shown = if dim {
            "Type a name…".to_string()
        } else {
            format!("{}|", self.draft_name)
        };

        let input = div()
            .id("pl-name")
            .track_focus(&self.name_focus)
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                let k = &ev.keystroke;
                if k.modifiers.control || k.modifiers.platform {
                    return;
                }
                match k.key.as_str() {
                    "backspace" => {
                        this.draft_name.pop();
                    }
                    "enter" => {
                        this.create_playlist();
                        window.blur();
                    }
                    "escape" => {
                        this.cancel_create();
                        window.blur();
                    }
                    _ => {
                        if let Some(ch) = &k.key_char {
                            if !ch.chars().any(|c| c.is_control())
                                && this.draft_name.chars().count() < 40
                            {
                                this.draft_name.push_str(ch);
                            }
                        }
                    }
                }
                cx.notify();
            }))
            .on_click(cx.listener(|this, _, window, _| {
                window.focus(&this.name_focus);
            }))
            .cursor_text()
            .px_3()
            .py_2()
            .rounded_full()
            .text_sm()
            .bg(rgba(0xffffff2e))
            .text_color(if dim {
                rgba(0xffffff80)
            } else {
                rgba(0xffffffff)
            })
            .child(shown);

        let controls = div()
            .flex()
            .flex_row()
            .gap_2()
            .child(
                pill_btn("nm-cancel", "Cancel").on_click(cx.listener(|this, _, window, cx| {
                    this.cancel_create();
                    window.blur();
                    cx.notify();
                })),
            )
            .child(
                pill_btn("nm-create", "Create").on_click(cx.listener(|this, _, window, cx| {
                    this.create_playlist();
                    window.blur();
                    cx.notify();
                })),
            );

        let body = div()
            .flex()
            .flex_col()
            .gap_3()
            .child(input)
            .child(controls)
            .into_any_element();
        let n = self.draft_songs.len();
        (
            "Name your playlist".to_string(),
            if n == 1 {
                "1 song".to_string()
            } else {
                format!("{} songs", n)
            },
            body,
        )
    }
}

fn today() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() / 86400)
        .unwrap_or(0)
}

// a steady "random" number for a song that only changes with the day
fn day_rand(path: &std::path::Path, day: u64, salt: u64) -> f32 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    path.hash(&mut h);
    day.hash(&mut h);
    salt.hash(&mut h);
    (h.finish() % 10_000) as f32 / 10_000.0
}

fn home_title(title: &str) -> Div {
    div()
        .text_size(px(20.))
        .font_weight(FontWeight::BOLD)
        .child(title.to_string())
}

impl Player {
    fn song_card(
        &self,
        key: &'static str,
        n: usize,
        song: &crate::song::Song,
        order: Arc<Vec<std::path::PathBuf>>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let path = song.path.clone();
        div()
            .id((key, n))
            .with_hint("Play this song")
            .flex()
            .flex_col()
            .gap_1()
            .w(px(144.))
            .p_2()
            .rounded_lg()
            .cursor_pointer()
            .hover(|s| s.bg(rgba(0xffffff17)))
            .child(cover_box(song.cover.clone(), 128., false))
            .child(
                div()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(song.title.clone()),
            )
            .child(
                div()
                    .truncate()
                    .text_sm()
                    .text_color(rgba(0xffffff99))
                    .child(song.artist.clone()),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener({
                    let rp = song.path.clone();
                    move |this, ev: &MouseDownEvent, window, cx| {
                        this.open_menu(rp.clone(), ev.position, window);
                        cx.notify();
                    }
                }),
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                this.play_from_home((*order).clone(), path.clone());
                cx.notify();
            }))
    }
}

impl Player {
    fn home_collections(&self, daily: bool, cx: &mut Context<Self>) -> Div {
        use std::{cmp::Reverse, path::PathBuf};
        let count = |path: &PathBuf| self.plays.get(path).copied().unwrap_or(0);
        let all: Vec<_> = self.songs.iter().map(|song| song.path.clone()).collect();
        let mut lists = Vec::new();
        if daily {
            for (index, label) in ["Daily shuffle", "Daily favorites", "Daily discoveries"]
                .into_iter()
                .enumerate()
            {
                let mut order: Vec<_> = all
                    .iter()
                    .filter(|path| match index {
                        1 => count(path) > 0 || self.favorites.contains(path),
                        2 => count(path) == 0,
                        _ => true,
                    })
                    .cloned()
                    .collect();
                order.sort_by(|a, b| {
                    day_rand(b, today(), index as u64 + 1)
                        .total_cmp(&day_rand(a, today(), index as u64 + 1))
                        .then_with(|| a.cmp(b))
                });
                order.truncate(12);
                lists.push((label, order));
            }
        } else {
            let mut most: Vec<_> = all.iter().filter(|path| count(path) > 0).cloned().collect();
            most.sort_by_key(|path| Reverse(count(path)));
            let never = all
                .iter()
                .filter(|path| count(path) == 0)
                .cloned()
                .collect();
            let mut added: Vec<_> = all
                .into_iter()
                .filter(|path| self.added.contains_key(path))
                .collect();
            added.sort_by_key(|path| Reverse(self.added[path]));
            lists.extend([
                ("Most Played", most),
                ("Never Played", never),
                ("Recently Added", added),
            ]);
        }
        let cards = lists.into_iter().map(|(label, order)| {
            let first = order.first().cloned();
            let art = order
                .iter()
                .filter_map(|path| {
                    self.songs
                        .iter()
                        .find(|song| &song.path == path)
                        .and_then(|song| song.cover.clone())
                })
                .next();
            let detail = match (label, order.len()) {
                ("Recently Added", 0) => "Tracks imported from now on".into(),
                (_, 0) => "No matching tracks".into(),
                (_, 1) => "1 song".into(),
                (_, n) => format!("{n} songs"),
            };
            let tile = div()
                .id(label)
                .w(px(144.))
                .flex_none()
                .flex()
                .flex_col()
                .gap_1()
                .p_2()
                .rounded_lg()
                .child(cover_box(art, 128., false))
                .child(div().truncate().child(label))
                .child(div().text_sm().text_color(rgba(0xffffffaa)).child(detail));
            if let Some(first) = first {
                tile.cursor_pointer()
                    .hover(|s| s.bg(rgba(0xffffff17)))
                    .with_hint(format!("Play {label}"))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.play_home_playlist(order.clone(), first.clone());
                        cx.notify();
                    }))
            } else {
                tile.opacity(0.65)
            }
        });
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(home_title(if daily {
                "Daily Mixes"
            } else {
                "Smart Playlists"
            }))
            .child(div().flex().flex_wrap().gap_2().children(cards))
    }

    fn home_shortcuts(&self, cx: &mut Context<Self>) -> Div {
        let queued = |paths: &[std::path::PathBuf]| {
            paths
                .iter()
                .filter(|path| path.is_file() && crate::song::is_audio(path))
                .cloned()
                .collect::<Vec<_>>()
        };
        let mut lists = vec![("Liked Songs".to_string(), queued(&self.favorites))];
        lists.extend(
            self.playlists
                .iter()
                .take(2)
                .map(|(name, paths)| (name.clone(), queued(paths))),
        );
        let playlist_count = lists.len();
        let slots = 6_usize.saturating_sub(lists.len());
        let mut seen = std::collections::HashSet::new();
        lists.extend(
            self.recent
                .iter()
                .chain(self.songs.iter().map(|song| &song.path))
                .filter(|path| seen.insert((*path).clone()))
                .filter_map(|path| self.songs.iter().find(|song| &song.path == path))
                .take(slots)
                .map(|song| (song.title.clone(), vec![song.path.clone()])),
        );

        div()
            .grid()
            .grid_cols(3)
            .gap_2()
            .children(lists.into_iter().enumerate().map(|(index, (name, order))| {
                let first = order.first().cloned();
                let song = first
                    .as_ref()
                    .and_then(|path| self.songs.iter().find(|song| &song.path == path));
                let detail = if index > 0 && order.len() == 1 {
                    song.map(|song| song.artist.clone()).unwrap_or_default()
                } else {
                    format!("{} songs", order.len())
                };
                let tile = div()
                    .id(("home-shortcut", index))
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap_2()
                    .p_1()
                    .rounded_lg()
                    .bg(rgba(0xffffff12))
                    .child(cover_box(
                        song.and_then(|song| song.cover.clone()),
                        38.,
                        false,
                    ))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(div().truncate().child(name))
                            .child(
                                div()
                                    .truncate()
                                    .text_sm()
                                    .text_color(rgba(0xffffffaa))
                                    .child(detail),
                            ),
                    );
                if let Some(first) = first {
                    tile.cursor_pointer()
                        .hover(|s| s.bg(rgba(0xffffff26)))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if index < playlist_count {
                                this.play_home_playlist(order.clone(), first.clone());
                            } else {
                                this.play_from_home(order.clone(), first.clone());
                            }
                            cx.notify();
                        }))
                } else {
                    tile.opacity(0.65)
                }
            }))
    }

    fn home_recent(&self, cx: &mut Context<Self>) -> Option<Div> {
        let songs: Vec<&crate::song::Song> = self
            .recent
            .iter()
            .filter_map(|p| self.songs.iter().find(|s| &s.path == p))
            .take(6)
            .collect();
        if songs.is_empty() {
            return None;
        }
        let order: Arc<Vec<std::path::PathBuf>> =
            Arc::new(songs.iter().map(|s| s.path.clone()).collect());
        let cards: Vec<Stateful<Div>> = songs
            .iter()
            .enumerate()
            .map(|(n, s)| self.song_card("jb", n, s, order.clone(), cx))
            .collect();
        Some(
            div()
                .flex()
                .flex_col()
                .gap_2()
                .child(home_title("Jump back in"))
                .child(div().flex().flex_row().flex_wrap().gap_2().children(cards)),
        )
    }
}

impl Player {
    fn home_top(&self, cx: &mut Context<Self>) -> Div {
        let mut top: Vec<_> = self
            .songs
            .iter()
            .filter_map(|song| {
                let count = self.plays.get(&song.path).copied().unwrap_or(0);
                (count > 0).then_some((song, count))
            })
            .collect();
        top.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
        top.truncate(5);
        let order = Arc::new(
            top.iter()
                .map(|(song, _)| song.path.clone())
                .collect::<Vec<_>>(),
        );

        div()
            .flex()
            .flex_col()
            .gap_1()
            .max_w(px(640.))
            .child(home_title("Most played"))
            .when(top.is_empty(), |list| {
                list.child(
                    div()
                        .text_sm()
                        .text_color(rgba(0xffffff99))
                        .child("Songs will appear here after they’ve counted as played."),
                )
            })
            .children(top.into_iter().enumerate().map(|(rank, (song, count))| {
                let path = song.path.clone();
                let menu_path = path.clone();
                let order = order.clone();
                div()
                    .id(("mp", rank))
                    .with_hint("Play this song")
                    .flex()
                    .items_center()
                    .gap_3()
                    .p_2()
                    .rounded_lg()
                    .cursor_pointer()
                    .hover(|style| style.bg(rgba(0xffffff17)))
                    .child(div().w(px(22.)).flex_none().child((rank + 1).to_string()))
                    .child(cover_box(song.cover.clone(), 44., false))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(div().truncate().child(song.title.clone()))
                            .child(
                                div()
                                    .truncate()
                                    .text_sm()
                                    .text_color(rgba(0xffffff99))
                                    .child(song.artist.clone()),
                            ),
                    )
                    .child(
                        div()
                            .flex_none()
                            .text_sm()
                            .text_color(rgba(0xffffff99))
                            .child(if count == 1 {
                                "1 play".into()
                            } else {
                                format!("{count} plays")
                            }),
                    )
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |this, ev: &MouseDownEvent, window, cx| {
                            this.open_menu(menu_path.clone(), ev.position, window);
                            cx.notify();
                        }),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.play_from_home((*order).clone(), path.clone());
                        cx.notify();
                    }))
            }))
    }

    fn home_view(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let root = div()
            .id("home")
            .flex_1()
            .min_w_0()
            .h_full()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap_8()
            .p_8()
            .pb(px(110.))
            .pt(px(16.));

        if self.songs.is_empty() {
            let add_files = pill_btn("empty-add", "Add songs")
                .px_5()
                .py_2()
                .bg(rgba(0xffffff33))
                .on_click(cx.listener(|_, _, _, cx| {
                    let rx = cx.prompt_for_paths(PathPromptOptions {
                        files: true,
                        directories: false,
                        multiple: true,
                        prompt: None,
                    });
                    cx.spawn(async move |this, cx| {
                        if let Ok(Ok(Some(paths))) = rx.await {
                            this.update(cx, |this, cx| {
                                this.add_songs(paths);
                                cx.notify();
                            })
                            .ok();
                        }
                    })
                    .detach();
                }));
            let add_folder = pill_btn("empty-folder", "Add a folder")
                .px_5()
                .py_2()
                .on_click(cx.listener(|_, _, _, cx| {
                    let rx = cx.prompt_for_paths(PathPromptOptions {
                        files: false,
                        directories: true,
                        multiple: true,
                        prompt: None,
                    });
                    cx.spawn(async move |this, cx| {
                        if let Ok(Ok(Some(paths))) = rx.await {
                            this.update(cx, |this, cx| {
                                this.add_folders(paths);
                                cx.notify();
                            })
                            .ok();
                        }
                    })
                    .detach();
                }));
            return root
                .items_center()
                .justify_center()
                .gap_4()
                .child(
                    div()
                        .w(px(96.))
                        .h(px(96.))
                        .rounded_xl()
                        .bg(rgba(0xffffff1a))
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(44.))
                        .text_color(rgba(0xffffff80))
                        .child("♪"),
                )
                .child(
                    div()
                        .text_size(px(28.))
                        .font_weight(FontWeight::BOLD)
                        .child("Your library is empty"),
                )
                .child(
                    div()
                        .text_color(rgba(0xffffffaa))
                        .child("Add some music to get started"),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .gap_3()
                        .child(add_files)
                        .child(add_folder),
                )
                .child(
                    div()
                        .text_sm()
                        .text_color(rgba(0xffffff80))
                        .child("mp3, flac, ogg and wav files"),
                );
        }

        let total: Duration = self.songs.iter().map(|s| s.duration).sum();
        let mut artists: Vec<&str> = self.songs.iter().map(|s| s.artist.as_str()).collect();
        artists.sort();
        artists.dedup();
        let stats = format!(
            "{} songs · {} · {} artists",
            self.songs.len(),
            fmt_remaining(total),
            artists.len()
        );

        let header = div()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .text_size(px(34.))
                    .font_weight(FontWeight::BOLD)
                    .child("Welcome back"),
            )
            .child(div().text_color(rgba(0xffffffaa)).child(stats));

        let top = div()
            .flex()
            .flex_row()
            .items_start()
            .justify_between()
            .child(header);
        root.child(top)
            .child(self.home_shortcuts(cx))
            .child(self.home_collections(true, cx))
            .child(self.home_collections(false, cx))
            .child(self.home_top(cx))
            .children(self.home_recent(cx))
    }
}

impl Player {
    fn edit_overlay(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let labels = [
            "Title",
            "Artist",
            "Album",
            "Start",
            "End",
            "Skip from",
            "Skip to",
        ];
        let can_use_position = self.sink.is_some()
            && self
                .current
                .and_then(|i| self.songs.get(i))
                .is_some_and(|song| Some(&song.path) == self.edit_path.as_ref());
        let mut fields: Vec<Stateful<Div>> = (0..labels.len())
            .map(|k| {
                let active = self.edit_idx == k;
                let text = &self.edit_fields[k];
                let chars: Vec<char> = text.chars().collect();
                let a = self.edit_anchor.min(self.edit_caret).min(chars.len());
                let b = self.edit_anchor.max(self.edit_caret).min(chars.len());
                let before: String = chars[..a].iter().collect();
                let mid: String = chars[a..b].iter().collect();
                let after: String = chars[b..].iter().collect();
                let content: AnyElement = if active {
                    let mut row = div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .whitespace_nowrap()
                        .overflow_hidden();
                    if !before.is_empty() {
                        row = row.child(div().child(before));
                    }
                    if a == b {
                        row =
                            row.child(div().w(px(1.5)).h(px(18.)).flex_none().bg(rgba(0xffffffff)));
                    } else {
                        row = row.child(div().bg(rgba(0x8f6bd9cc)).child(mid));
                    }
                    if !after.is_empty() {
                        row = row.child(div().child(after));
                    }
                    row.into_any_element()
                } else if text.is_empty() {
                    div()
                        .text_color(rgba(0xffffff80))
                        .child(if k < 3 { "(from the file)" } else { "" })
                        .into_any_element()
                } else {
                    div().truncate().child(text.clone()).into_any_element()
                };
                div()
                    .id(("edit-field", k))
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .flex()
                            .justify_between()
                            .items_center()
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(rgba(0xffffffaa))
                                    .child(labels[k]),
                            )
                            .when(can_use_position && k >= 3, |row| {
                                row.child(
                                    pill_btn_with_hint(
                                        labels[k],
                                        "Use current",
                                        "Use current playback position",
                                    )
                                    .on_click(cx.listener(
                                        move |this, _, _, cx| {
                                            cx.stop_propagation();
                                            this.edit_fields[k] =
                                                format!("{:.3}", this.position().as_secs_f64());
                                            this.edit_select_all_in(k);
                                            cx.notify();
                                        },
                                    )),
                                )
                            }),
                    )
                    .child(
                        div()
                            .px_3()
                            .py_2()
                            .rounded_md()
                            .cursor_text()
                            .overflow_hidden()
                            .bg(if active {
                                rgba(0xffffff33)
                            } else {
                                rgba(0xffffff1a)
                            })
                            .child(content)
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                                    if this.edit_idx == k {
                                        let len = this.edit_len();
                                        this.edit_caret = len;
                                        this.edit_anchor = len;
                                    } else {
                                        this.edit_select_all_in(k);
                                    }
                                    window.focus(&this.edit_focus);
                                    cx.notify();
                                }),
                            ),
                    )
            })
            .collect();

        let cover_row = div()
            .flex()
            .flex_row()
            .items_center()
            .gap_3()
            .child(cover_box(self.edit_preview.clone(), 96., false))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(pill_btn("edit-img", "Change image").on_click(cx.listener(
                        |_, _, _, cx| {
                            let rx = cx.prompt_for_paths(PathPromptOptions {
                                files: true,
                                directories: false,
                                multiple: false,
                                prompt: None,
                            });
                            cx.spawn(async move |this, cx| {
                                if let Ok(Ok(Some(paths))) = rx.await {
                                    if let Some(p) = paths.into_iter().next() {
                                        this.update(cx, |this, cx| {
                                            this.set_edit_cover(p);
                                            cx.notify();
                                        })
                                        .ok();
                                    }
                                }
                            })
                            .detach();
                        },
                    )))
                    .child(
                        destructive_button(pill_btn("edit-noimg", "Remove image")).on_click(
                            cx.listener(|this, _, _, cx| {
                                this.clear_edit_cover();
                                cx.notify();
                            }),
                        ),
                    ),
            );

        let range_fields = fields.split_off(3);
        let buttons = div()
            .flex()
            .flex_row()
            .justify_between()
            .child(
                destructive_button(pill_btn("edit-reset", "Reset song details")).on_click(
                    cx.listener(|this, _, window, cx| {
                        this.reset_edit(cx);
                        window.blur();
                        cx.notify();
                    }),
                ),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .gap_2()
                    .child(pill_btn("edit-cancel", "Cancel").on_click(cx.listener(
                        |this, _, window, cx| {
                            this.cancel_edit();
                            window.blur();
                            cx.notify();
                        },
                    )))
                    .child(pill_btn("edit-save", "Save").bg(rgba(0xffffff40)).on_click(
                        cx.listener(|this, _, window, cx| {
                            if this.save_edit(cx) {
                                window.blur();
                            }
                            cx.notify();
                        }),
                    )),
            );

        let panel =
            div()
                .id("edit-panel")
                .track_focus(&self.edit_focus)
                .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                    let k = &ev.keystroke;
                    let ctrl = k.modifiers.control || k.modifiers.platform;
                    let shift = k.modifiers.shift;
                    let key = k.key.as_str();
                    if ctrl {
                        match key {
                            "a" => this.edit_select_all(),
                            "c" | "x" => {
                                let t = this.edit_selected_text();
                                if !t.is_empty() {
                                    cx.write_to_clipboard(ClipboardItem::new_string(t));
                                    if key == "x" {
                                        this.edit_replace("");
                                    }
                                }
                            }
                            "v" => {
                                if let Some(t) = cx.read_from_clipboard().and_then(|c| c.text()) {
                                    let t: String = t.chars().filter(|c| !c.is_control()).collect();
                                    this.edit_replace(&t);
                                }
                            }
                            "backspace" => this.edit_backspace(true),
                            "delete" => this.edit_delete(true),
                            "left" => this.edit_move(false, true, shift),
                            "right" => this.edit_move(true, true, shift),
                            _ => return,
                        }
                        cx.notify();
                        return;
                    }
                    match key {
                        "enter" => {
                            if this.save_edit(cx) {
                                window.blur();
                            }
                        }
                        "escape" => {
                            this.cancel_edit();
                            window.blur();
                        }
                        "tab" => {
                            let len = this.edit_fields.len();
                            let next = (this.edit_idx + if shift { len - 1 } else { 1 }) % len;
                            this.edit_select_all_in(next);
                        }
                        "backspace" => this.edit_backspace(false),
                        "delete" => this.edit_delete(false),
                        "left" => this.edit_move(false, false, shift),
                        "right" => this.edit_move(true, false, shift),
                        "home" => this.edit_home_end(false, shift),
                        "end" => this.edit_home_end(true, shift),
                        _ => {
                            if let Some(ch) = &k.key_char {
                                if !ch.chars().any(|c| c.is_control()) {
                                    this.edit_replace(ch);
                                }
                            } else {
                                return;
                            }
                        }
                    }
                    cx.notify();
                }))
                .w(px(520.))
                .max_w_full()
                .max_h(relative(0.94))
                .flex()
                .flex_col()
                .gap_4()
                .p_5()
                .rounded_xl()
                .bg(rgba(0x1a1326f2))
                .child(
                    div()
                        .text_size(px(22.))
                        .font_weight(FontWeight::BOLD)
                        .child("Edit song"),
                )
                .child(
                    div()
                        .id("edit-song-scroll")
                        .min_h_0()
                        .overflow_y_scroll()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(cover_row)
                        .children(fields)
                        .child(home_title("Playback range"))
                        .child(div().text_sm().text_color(rgba(0xffffffaa)).child(
                            "Use seconds or m:ss. Leave fields blank to play the full track.",
                        ))
                        .children(range_fields),
                )
                .when(!self.edit_note.is_empty(), |panel| {
                    panel.child(
                        div()
                            .text_sm()
                            .text_color(rgb(0xffbf9a))
                            .child(self.edit_note),
                    )
                })
                .child(buttons);

        div()
            .id("edit-overlay")
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgba(0x000000a0))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|_, _: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                }),
            )
            .child(panel)
    }
}

fn menu_item(id: impl Into<ElementId>, label: String) -> Stateful<Div> {
    div()
        .id(id)
        .with_hint(label.clone())
        .px_3()
        .py_2()
        .rounded_md()
        .cursor_pointer()
        .hover(|s| s.bg(rgba(0xffffff26)))
        .child(label)
}

fn menu_line() -> Div {
    div().h(px(1.)).mx_2().my_1().bg(rgba(0xffffff1a))
}

impl Player {
    fn context_menu(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let m = match self.menu.clone() {
            Some(m) => m,
            None => return div().id("ctx-none"),
        };
        let path = m.path.clone();
        let in_queue = self.songs.iter().any(|s| s.path == path);
        let is_fav = self.favorites.contains(&path);
        let mut col = div().flex().flex_col();

        if m.sub {
            col = col.child(
                menu_item("cm-back", "‹ Back".to_string()).on_click(cx.listener(
                    |this, _, _, cx| {
                        if let Some(mm) = this.menu.as_mut() {
                            mm.sub = false;
                        }
                        cx.notify();
                    },
                )),
            );
            if self.playlists.is_empty() {
                col = col.child(
                    div()
                        .px_3()
                        .py_2()
                        .text_sm()
                        .text_color(rgba(0xffffff80))
                        .child("No playlists yet. Create one in the Playlists tab."),
                );
            }
            for (k, (name, songs)) in self.playlists.iter().enumerate() {
                let has = songs.contains(&path);
                let label = if has {
                    format!("✓ {}", name)
                } else {
                    name.clone()
                };
                let p = path.clone();
                col = col.child(menu_item(("cm-pl", k), label).on_click(cx.listener(
                    move |this, _, _, cx| {
                        this.add_to_playlist(k, p.clone());
                        this.menu = None;
                        cx.notify();
                    },
                )));
            }
        } else {
            let p = path.clone();
            col = col.child(
                menu_item("cm-play", "Play".to_string()).on_click(cx.listener(
                    move |this, _, _, cx| {
                        this.menu_play(p.clone());
                        this.menu = None;
                        cx.notify();
                    },
                )),
            );
            let p = path.clone();
            col = col.child(
                menu_item("cm-next", "Play next".to_string()).on_click(cx.listener(
                    move |this, _, _, cx| {
                        this.play_next(p.clone());
                        this.menu = None;
                        cx.notify();
                    },
                )),
            );
            let p = path.clone();
            col = col.child(
                menu_item("cm-last", "Play last".to_string()).on_click(cx.listener(
                    move |this, _, _, cx| {
                        this.play_last(p.clone());
                        this.menu = None;
                        cx.notify();
                    },
                )),
            );
            col = col.child(menu_line());
            let p = path.clone();
            let fav_label = if is_fav {
                "Remove from favorites"
            } else {
                "Add to favorites"
            };
            col = col.child(
                menu_item("cm-fav", fav_label.to_string()).on_click(cx.listener(
                    move |this, _, _, cx| {
                        this.toggle_favorite_path(p.clone());
                        this.menu = None;
                        cx.notify();
                    },
                )),
            );
            col = col.child(
                menu_item("cm-addpl", "Add to playlist  ›".to_string()).on_click(cx.listener(
                    |this, _, _, cx| {
                        if let Some(mm) = this.menu.as_mut() {
                            mm.sub = true;
                        }
                        cx.notify();
                    },
                )),
            );
            col = col.child(menu_line());
            let p = path.clone();
            col = col.child(
                menu_item("cm-edit", "Edit song…".to_string()).on_click(cx.listener(
                    move |this, _, _, cx| {
                        this.open_edit(p.clone());
                        this.menu = None;
                        cx.notify();
                    },
                )),
            );
            let p = path.clone();
            col = col.child(menu_item("cm-files", "Show in files".to_string()).on_click(
                cx.listener(move |this, _, _, cx| {
                    this.show_in_files(&p);
                    this.menu = None;
                    cx.notify();
                }),
            ));
            if in_queue {
                let p = path.clone();
                col = col.child(
                    destructive_button(menu_item("cm-remove", "Remove from queue".to_string()))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.remove_path_from_queue(&p);
                            this.menu = None;
                            cx.notify();
                        })),
                );
            }
        }

        let panel = div()
            .id("ctx-menu")
            .absolute()
            .left(px(m.x))
            .top(px(m.y))
            .w(px(236.))
            .p_1()
            .rounded_lg()
            .bg(rgba(0x1a1326f5))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|_, _: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|_, _: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                }),
            )
            .child(col);

        div()
            .id("ctx-overlay")
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .occlude()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _: &MouseDownEvent, _, cx| {
                    this.menu = None;
                    cx.stop_propagation();
                    cx.notify();
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, _: &MouseDownEvent, _, cx| {
                    this.menu = None;
                    cx.stop_propagation();
                    cx.notify();
                }),
            )
            .child(panel)
    }
}

struct SettingRow {
    section: usize,
    key: &'static str,
    title: &'static str,
    desc: &'static str,
    kind: u8, // 0 = switch, 1 = choice, 2 = shortcuts list, 3 = copy diagnostics
    opts: &'static [&'static str],
}

const SECTIONS: [&str; 6] = [
    "Interface",
    "Theme",
    "Tracks",
    "Storage",
    "Advanced",
    "About",
];

const SETTING_ROWS: &[SettingRow] = &[
    SettingRow {
        section: 4,
        key: "discord_cover_art",
        title: "Automatic Discord cover art",
        desc: "Send the playing song’s title and artist to MusicBrainz to find public cover art",
        kind: 0,
        opts: &[],
    },
    SettingRow {
        section: 4,
        key: "discord_rich_presence",
        title: "Discord Rich Presence",
        desc: "Share your current track, artist, and playback progress on your Discord profile",
        kind: 0,
        opts: &[],
    },
    SettingRow {
        section: 0,
        key: "wayland_titlebar",
        title: "Show title bar on Wayland",
        desc: "Show a draggable bar with minimize, maximize, and close buttons",
        kind: 0,
        opts: &[],
    },
    SettingRow {
        section: 0,
        key: "sidebar_on_start",
        title: "Open the sidebar on start",
        desc: "Show the playlist sidebar when the app opens",
        kind: 0,
        opts: &[],
    },
    SettingRow {
        section: 0,
        key: "start_page",
        title: "Start page",
        desc: "Choose what opens at startup. Requires Start with the last song ready in Tracks.",
        kind: 1,
        opts: &["Home", "Now Playing"],
    },
    SettingRow {
        section: 0,
        key: "waveform",
        title: "Waveform seek bar",
        desc: "Show the song's waveform instead of a plain bar",
        kind: 0,
        opts: &[],
    },
    SettingRow {
        section: 0,
        key: "compact",
        title: "Compact queue rows",
        desc: "Smaller covers and tighter rows in the sidebar",
        kind: 0,
        opts: &[],
    },
    SettingRow {
        section: 0,
        key: "animations",
        title: "Animations",
        desc: "Slides and fades when panels open and close",
        kind: 0,
        opts: &[],
    },
    SettingRow {
        section: 1,
        key: "background",
        title: "Background customization",
        desc: "Choose warm waves, album cover colors, a custom color, or an image",
        kind: 1,
        opts: &["Album cover", "Custom color", "Warm waves"],
    },
    SettingRow {
        section: 1,
        key: "wallpaper",
        title: "Background media",
        desc: "Choose a local image, GIF, or video. Videos require FFmpeg.",
        kind: 6,
        opts: &[],
    },
    SettingRow {
        section: 1,
        key: "image_dimming",
        title: "Image dimming",
        desc: "Darken the picture behind the player",
        kind: 4,
        opts: &[],
    },
    SettingRow {
        section: 1,
        key: "theme_swatches",
        title: "Color wheel",
        desc: "Click to choose a hue and intensity",
        kind: 5,
        opts: &[],
    },
    SettingRow {
        section: 1,
        key: "theme_hue",
        title: "Hue",
        desc: "Change the hue of the fixed background",
        kind: 4,
        opts: &[],
    },
    SettingRow {
        section: 1,
        key: "theme_intensity",
        title: "Intensity",
        desc: "Adjust the saturation of the fixed background",
        kind: 4,
        opts: &[],
    },
    SettingRow {
        section: 1,
        key: "theme_brightness",
        title: "Brightness",
        desc: "Adjust how bright the fixed background is",
        kind: 4,
        opts: &[],
    },
    SettingRow {
        section: 1,
        key: "cover_darkness",
        title: "Background darkness",
        desc: "Darken the colors from the album cover",
        kind: 4,
        opts: &[],
    },
    SettingRow {
        section: 2,
        key: "replaygain",
        title: "Volume leveling (ReplayGain)",
        desc: "Use the loudness tags in your files so songs play at a similar volume",
        kind: 0,
        opts: &[],
    },
    SettingRow {
        section: 2,
        key: "seek_step",
        title: "Arrow key seek step",
        desc: "How far the left and right arrow keys jump",
        kind: 12,
        opts: &[],
    },
    SettingRow {
        section: 2,
        key: "count_after",
        title: "Count a play after",
        desc: "How long a song plays before it counts as played",
        kind: 12,
        opts: &[],
    },
    SettingRow {
        section: 2,
        key: "resume_last",
        title: "Start with the last song ready",
        desc: "Loads your last song, paused, when the app opens",
        kind: 0,
        opts: &[],
    },
    SettingRow {
        section: 2,
        key: "lyrics_online",
        title: "Look up lyrics online",
        desc: "Search LRCLIB for lyrics. Off keeps the app fully offline",
        kind: 0,
        opts: &[],
    },
    SettingRow {
        section: 2,
        key: "sync_note",
        title: "Show the \"lyrics aren't synced\" note",
        desc: "A small note above lyrics that can't follow the song",
        kind: 0,
        opts: &[],
    },
    SettingRow {
        section: 2,
        key: "remember_position",
        title: "Remember playback position",
        desc: "Continue from the saved spot when the last song is loaded at startup",
        kind: 0,
        opts: &[],
    },
    SettingRow {
        section: 2,
        key: "sleep_timer",
        title: "Sleep timer",
        desc: "Pause after a delay or stop at the end of the track",
        kind: 12,
        opts: &[],
    },
    SettingRow {
        section: 0,
        key: "keep_on_top",
        title: "Keep window on top",
        desc: "Focus this window, press Alt+Space, then choose Always on Top in GNOME",
        kind: 10,
        opts: &[],
    },
    SettingRow {
        section: 4,
        key: "audio_output",
        title: "Default audio output",
        desc: "Choose where this player sends audio",
        kind: 9,
        opts: &[],
    },
    SettingRow {
        section: 4,
        key: "pause_on_disconnect",
        title: "Pause when headphones disconnect",
        desc: "Pause when the audio system reports that headphones are no longer active",
        kind: 0,
        opts: &[],
    },
    SettingRow {
        section: 3,
        key: "music_folders",
        title: "Music folders",
        desc: "Watch folders and their subfolders for new tracks",
        kind: 7,
        opts: &[],
    },
    SettingRow {
        section: 3,
        key: "scan_music_at_start",
        title: "Scan at startup",
        desc: "Check watched folders whenever the app opens",
        kind: 0,
        opts: &[],
    },
    SettingRow {
        section: 3,
        key: "excluded_folders",
        title: "Exclude folders from scans",
        desc: "Skip selected folders and their subfolders",
        kind: 7,
        opts: &[],
    },
    SettingRow {
        section: 3,
        key: "app_folder",
        title: "App folder",
        desc: "Open the folder with the app’s saved settings",
        kind: 7,
        opts: &[],
    },
    SettingRow {
        section: 3,
        key: "wave_cache",
        title: "Waveform cache",
        desc: "Free disk space used by generated waveforms",
        kind: 8,
        opts: &[],
    },
    SettingRow {
        section: 3,
        key: "lyrics_cache",
        title: "Lyrics cache",
        desc: "Clear lyrics saved for this session",
        kind: 8,
        opts: &[],
    },
    SettingRow {
        section: 3,
        key: "play_counts",
        title: "Play counts",
        desc: "Clear the counts shown in Most played",
        kind: 8,
        opts: &[],
    },
    SettingRow {
        section: 3,
        key: "recent_history",
        title: "Recently played",
        desc: "Clear your recently played list",
        kind: 8,
        opts: &[],
    },
    SettingRow {
        section: 3,
        key: "library_backup",
        title: "Playlists and favorites",
        desc: "Export a JSON backup or merge one into your library",
        kind: 7,
        opts: &[],
    },
    SettingRow {
        section: 5,
        key: "setup_wizard",
        title: "Setup wizard",
        desc: "Run setup again to add music or change your starting preferences",
        kind: 11,
        opts: &[],
    },
    SettingRow {
        section: 5,
        key: "shortcuts",
        title: "Keyboard shortcuts",
        desc: "Space, arrow keys, N and P control playback",
        kind: 2,
        opts: &[],
    },
    SettingRow {
        section: 5,
        key: "diag",
        title: "Diagnostics",
        desc: "Copy the version and library info for a bug report",
        kind: 3,
        opts: &[],
    },
];

impl Player {
    fn gear_row(&self, cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .flex_row()
            .items_center()
            .flex_none()
            .pt_2()
            .border_t_1()
            .border_color(rgba(0xffffff1a))
            .child(
                round_btn("settings-gear", "⚙", 40., false, false).on_click(cx.listener(
                    |this, _, _, cx| {
                        this.open_settings();
                        cx.notify();
                    },
                )),
            )
    }

    fn background_colors(&self) -> (u32, u32) {
        if self.cfg.warm_background {
            return (0x261914, 0x100c0b);
        }
        if self.cfg.fixed_background {
            let color = crate::colors::fixed_background(
                self.cfg.theme_hue,
                self.cfg.theme_intensity,
                self.cfg.theme_brightness,
            );
            (color, color)
        } else {
            let (top, bottom) = self.colors;
            let darkness = self.cfg.cover_darkness;
            (
                crate::colors::darken_color(top, darkness),
                crate::colors::darken_color(bottom, darkness),
            )
        }
    }

    fn update_theme_slider(&mut self, key: &str, fraction: f32) {
        if let Some(max) = Self::timing_limit(key) {
            self.apply_timing_value(key, 1 + (fraction * (max - 1) as f32).round() as u32);
            return;
        }
        let percent = (fraction * 100.0).round() as u32;
        if key == "image_dimming" {
            self.cfg.image_dimming = percent;
            return;
        }
        match key {
            "theme_hue" => self.cfg.theme_hue = (fraction * 359.0).round() as u32,
            "theme_intensity" => self.cfg.theme_intensity = percent,
            "theme_brightness" => self.cfg.theme_brightness = percent,
            "cover_darkness" => self.cfg.cover_darkness = percent,
            _ => return,
        }
        self.cfg.warm_background = false;
        self.cfg.fixed_background = key != "cover_darkness";
    }

    pub(crate) fn finish_theme_drag(&mut self) {
        self.theme_slider_preview = None;
        if self.theme_drag.take().is_some() {
            self.save_state();
        }
    }

    fn timing_value_input(
        &self,
        key: &'static str,
        value: u32,
        unit: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let editing = self
            .timing_input
            .as_ref()
            .filter(|(current, _)| *current == key);
        let text = match editing {
            Some((_, digits)) => format!("{digits}│"),
            None => value.to_string(),
        };
        let id = match key {
            "seek_step" => "seek-step-number",
            "count_after" => "count-after-number",
            _ => "sleep-timer-number",
        };
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap_1()
            .text_sm()
            .child(
                div()
                    .id(id)
                    .with_hint("Type a number and press Enter")
                    .w(px(46.))
                    .py_1()
                    .rounded_md()
                    .cursor_text()
                    .text_center()
                    .bg(rgb(if editing.is_some() {
                        WARM_BUTTON_ACTIVE
                    } else {
                        WARM_BUTTON
                    }))
                    .child(text)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.timing_input = Some((key, String::new()));
                        window.focus(&this.settings_focus);
                        cx.notify();
                    })),
            )
            .child(unit.to_owned())
            .into_any_element()
    }

    fn handle_timing_key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) -> bool {
        if self.timing_input.is_none() {
            return false;
        }
        let key = &event.keystroke;
        let ctrl = key.modifiers.control || key.modifiers.platform;
        match key.key.as_str() {
            "escape" => self.timing_input = None,
            "enter" | "return" | "tab" => self.commit_timing_input(),
            _ => {
                if let Some((_, digits)) = &mut self.timing_input {
                    if ctrl {
                        match key.key.as_str() {
                            "a" => digits.clear(),
                            "v" => {
                                if let Some(text) =
                                    cx.read_from_clipboard().and_then(|item| item.text())
                                {
                                    let text = text.trim();
                                    if !text.is_empty()
                                        && text.bytes().all(|byte| byte.is_ascii_digit())
                                    {
                                        *digits = text.chars().take(3).collect();
                                    }
                                }
                            }
                            _ => {}
                        }
                    } else if key.key == "backspace" {
                        digits.pop();
                    } else {
                        let typed = key.key_char.as_deref().unwrap_or(key.key.as_str());
                        if digits.len() < 3
                            && typed.len() == 1
                            && typed.bytes().all(|byte| byte.is_ascii_digit())
                        {
                            digits.push_str(typed);
                        }
                    }
                }
            }
        }
        cx.notify();
        true
    }

    fn volume_slider(&self, id: &'static str, width: f32, cx: &mut Context<Self>) -> Stateful<Div> {
        let bounds = self.vol_bounds.clone();
        div()
            .id(id)
            .with_hint("Adjust playback volume")
            .relative()
            .w(px(width))
            .h(px(30.))
            .flex_none()
            .cursor_pointer()
            .child(
                canvas(move |b, _, _| bounds.set(b), |_, _, _, _| {})
                    .absolute()
                    .size_full(),
            )
            .child(slider_track(self.volume.clamp(0.0, 1.0), SLIDER_INSET))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, ev: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    this.vol_drag = true;
                    this.set_volume(slider_fraction(this.vol_bounds.get(), ev.position.x));
                    cx.notify();
                }),
            )
            .on_click(cx.listener(|_, _, _, cx| cx.stop_propagation()))
    }

    fn theme_slider(&self, key: &'static str, cx: &mut Context<Self>) -> AnyElement {
        let limit = Self::timing_limit(key);
        let (value, max, unit) = if let Some(max) = limit {
            (
                self.timing_value(key),
                max,
                if key == "sleep_timer" { " min" } else { " s" },
            )
        } else {
            match key {
                "theme_hue" => (self.cfg.theme_hue, 359, "°"),
                "theme_intensity" => (self.cfg.theme_intensity, 100, "%"),
                "theme_brightness" => (self.cfg.theme_brightness, 100, "%"),
                "image_dimming" => (self.cfg.image_dimming, 100, "%"),
                _ => (self.cfg.cover_darkness, 100, "%"),
            }
        };
        let min = if limit.is_some() { 1 } else { 0 };
        let progress = self
            .theme_slider_preview
            .filter(|(active, _)| *active == key)
            .map_or_else(
                || (value.saturating_sub(min) as f32 / (max - min) as f32).clamp(0.0, 1.0),
                |(_, fraction)| fraction,
            );
        let label = if limit.is_some() {
            self.timing_value_input(key, value, unit, cx)
        } else {
            div()
                .w(px(42.))
                .text_sm()
                .child(format!("{value}{unit}"))
                .into_any_element()
        };
        let bounds = std::rc::Rc::new(std::cell::Cell::new(Bounds::default()));
        let record = bounds.clone();
        div()
            .flex()
            .items_center()
            .gap_2()
            .flex_none()
            .child(
                div()
                    .id(key)
                    .relative()
                    .w(px(132.))
                    .h(px(28.))
                    .flex()
                    .items_center()
                    .cursor_pointer()
                    .child(
                        canvas(move |b, _, _| record.set(b), |_, _, _, _| {})
                            .absolute()
                            .size_full(),
                    )
                    .child(slider_track(progress, SLIDER_INSET))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                            let bounds = bounds.get();
                            this.theme_drag = Some((key, bounds));
                            this.update_theme_pointer(key, bounds, ev.position);
                            cx.notify();
                        }),
                    ),
            )
            .child(label)
            .into_any_element()
    }

    fn update_theme_pointer(
        &mut self,
        key: &'static str,
        bounds: Bounds<Pixels>,
        point: Point<Pixels>,
    ) {
        if key != "theme_wheel" {
            let fraction = slider_fraction(bounds, point.x);
            self.theme_slider_preview = Some((key, fraction));
            self.update_theme_slider(key, fraction);
            return;
        }
        let width: f32 = bounds.size.width.into();
        let height: f32 = bounds.size.height.into();
        if width <= 0.0 || height <= 0.0 {
            return;
        }
        let x: f32 = (point.x - bounds.origin.x).into();
        let y: f32 = (point.y - bounds.origin.y).into();
        let (x, y) = (x / width * 2.0 - 1.0, y / height * 2.0 - 1.0);
        let radius = x.hypot(y);
        if radius > 0.005 {
            self.cfg.theme_hue = (y.atan2(x).to_degrees().round() as i32).rem_euclid(360) as u32;
        }
        self.cfg.theme_intensity = (radius.min(1.0) * 100.0).round() as u32;
        self.cfg.warm_background = false;
        self.cfg.fixed_background = true;
    }

    fn theme_wheel(&self, cx: &mut Context<Self>) -> AnyElement {
        const SIZE: f32 = 132.0;
        thread_local! {
            static WHEEL: Arc<gpui::Image> = {
                let pixels = ::image::RgbaImage::from_fn(SIZE as u32, SIZE as u32, |x, y| {
                    let x = (x as f32 + 0.5) / SIZE * 2.0 - 1.0;
                    let y = (y as f32 + 0.5) / SIZE * 2.0 - 1.0;
                    let radius = x.hypot(y);
                    let hue = (y.atan2(x).to_degrees().round() as i32).rem_euclid(360) as u32;
                    let rgb = crate::colors::hue_color(hue, (radius * 100.0).round() as u32, 0.95);
                    let alpha = if radius <= 1.0 { 255 } else { 0 };
                    ::image::Rgba([(rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8, alpha])
                });
                let mut png = std::io::Cursor::new(Vec::new());
                ::image::DynamicImage::ImageRgba8(pixels)
                    .write_to(&mut png, ::image::ImageFormat::Png)
                    .expect("encode color wheel");
                Arc::new(gpui::Image::from_bytes(gpui::ImageFormat::Png, png.into_inner()))
            };
        }
        let bounds = std::rc::Rc::new(std::cell::Cell::new(Bounds::default()));
        let record = bounds.clone();
        let angle = (self.cfg.theme_hue as f32).to_radians();
        let radius = SIZE * self.cfg.theme_intensity as f32 / 200.0;
        div()
            .on_children_prepainted(move |children, _, _| record.set(children[0]))
            .id("theme-wheel")
            .with_hint("Pick a color from the wheel")
            .relative()
            .flex_none()
            .cursor_pointer()
            .w(px(SIZE))
            .h(px(SIZE))
            .child(img(WHEEL.with(Arc::clone)).size_full())
            .child(
                div()
                    .absolute()
                    .rounded_full()
                    .w(px(10.))
                    .h(px(10.))
                    .left(px(SIZE / 2.0 + radius * angle.cos() - 5.0))
                    .top(px(SIZE / 2.0 + radius * angle.sin() - 5.0))
                    .border_2()
                    .border_color(rgb(0xffffff))
                    .bg(rgb(0x202020)),
            )
            .capture_any_mouse_down(cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                if ev.button == MouseButton::Left {
                    let bounds = bounds.get();
                    this.theme_drag = Some(("theme_wheel", bounds));
                    this.update_theme_pointer("theme_wheel", bounds, ev.position);
                    cx.notify();
                }
            }))
            .into_any_element()
    }

    fn wallpaper_buttons(&self, cx: &mut Context<Self>) -> AnyElement {
        let choose = settings_pill_btn("choose-wallpaper", "Choose file").on_click(cx.listener(
            |_, _, _, cx| {
                let picker = cx.prompt_for_paths(PathPromptOptions {
                    files: true,
                    directories: false,
                    multiple: false,
                    prompt: None,
                });
                cx.spawn(async move |this, cx| {
                    if let Ok(Ok(Some(paths))) = picker.await {
                        if let Some(path) = paths.into_iter().next() {
                            this.update(cx, |this, cx| {
                                this.set_wallpaper(path);
                                cx.notify();
                            })
                            .ok();
                        }
                    }
                })
                .detach();
            },
        ));
        let remove = self.wallpaper_path.is_some().then(|| {
            settings_pill_btn("remove-wallpaper", "Remove image").on_click(cx.listener(
                |this, _, _, cx| {
                    this.clear_wallpaper();
                    this.save_state();
                    cx.notify();
                },
            ))
        });
        let message = if self.settings_note == "image-error" {
            Some("Could not open that file. Videos require FFmpeg.")
        } else if self.wallpaper_path.is_some() && self.wallpaper.is_none() {
            Some("Saved image is unavailable")
        } else {
            None
        };
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(div().flex().gap_1().child(choose).children(remove))
            .children(message.map(|text| div().text_sm().child(text)))
            .into_any_element()
    }

    fn storage_buttons(&self, key: &'static str, cx: &mut Context<Self>) -> AnyElement {
        if key == "library_backup" {
            let export = settings_pill_btn("export-library", "Export").on_click(cx.listener(
                |_, _, _, cx| {
                    let folder = std::env::var_os("HOME")
                        .map(std::path::PathBuf::from)
                        .unwrap_or_else(|| std::path::PathBuf::from("."));
                    let picker = cx.prompt_for_new_path(&folder, Some("mp3-player-library.json"));
                    cx.spawn(async move |this, cx| {
                        if let Ok(Ok(Some(path))) = picker.await {
                            this.update(cx, |this, cx| {
                                this.storage_note = match this.export_library(&path) {
                                    Ok(()) => "Library backup exported.".into(),
                                    Err(e) => format!("Export failed: {e}"),
                                };
                                cx.notify();
                            })
                            .ok();
                        }
                    })
                    .detach();
                },
            ));
            let import = settings_pill_btn("import-library", "Import").on_click(cx.listener(
                |_, _, _, cx| {
                    let picker = cx.prompt_for_paths(PathPromptOptions {
                        files: true,
                        directories: false,
                        multiple: false,
                        prompt: None,
                    });
                    cx.spawn(async move |this, cx| {
                        if let Ok(Ok(Some(paths))) = picker.await {
                            if let Some(path) = paths.first() {
                                this.update(cx, |this, cx| {
                                    this.storage_note = match this.import_library(path) {
                                        Ok(()) => {
                                            "Backup merged. Missing audio files were skipped."
                                                .into()
                                        }
                                        Err(e) => format!("Import failed: {e}"),
                                    };
                                    cx.notify();
                                })
                                .ok();
                            }
                        }
                    })
                    .detach();
                },
            ));
            return div()
                .flex()
                .flex_none()
                .gap_1()
                .child(export)
                .child(import)
                .into_any_element();
        }
        if key == "app_folder" {
            return settings_pill_btn("open-app-folder", "Open folder")
                .on_click(cx.listener(|this, _, _, cx| {
                    this.open_app_folder();
                    cx.notify();
                }))
                .into_any_element();
        }

        let excluded = key == "excluded_folders";
        let id = if excluded {
            "add-excluded-folder"
        } else {
            "add-music-folder"
        };
        let add = settings_pill_btn(id, "Add folder").on_click(cx.listener(move |_, _, _, cx| {
            let picker = cx.prompt_for_paths(PathPromptOptions {
                files: false,
                directories: true,
                multiple: true,
                prompt: None,
            });
            cx.spawn(async move |this, cx| {
                if let Ok(Ok(Some(folders))) = picker.await {
                    this.update(cx, |this, cx| {
                        let target = if excluded {
                            &mut this.excluded_folders
                        } else {
                            &mut this.music_folders
                        };
                        for folder in folders {
                            if folder.is_dir() && !target.contains(&folder) {
                                target.push(folder);
                            }
                        }
                        this.save_state();
                        cx.notify();
                    })
                    .ok();
                }
            })
            .detach();
        }));
        if excluded {
            return add.into_any_element();
        }
        let scan = settings_pill_btn(
            "scan-music-folders",
            if self.storage_scanning {
                "Scanning…"
            } else {
                "Scan now"
            },
        )
        .on_click(cx.listener(|this, _, _, cx| this.scan_music_folders(cx)));
        div()
            .flex()
            .flex_none()
            .gap_1()
            .child(add)
            .child(scan)
            .into_any_element()
    }

    fn audio_output_button(&self, cx: &mut Context<Self>) -> AnyElement {
        let status = self
            .audio_output
            .clone()
            .unwrap_or_else(|| "System default".into());
        let choose = settings_pill_btn("choose-audio-output", "Choose").on_click(cx.listener(
            |_, _, window, cx| {
                let Some(outputs) = Self::available_audio_outputs() else {
                    let _reply = window.prompt(
                        PromptLevel::Warning,
                        "Audio outputs are unavailable",
                        Some("Check that pactl can connect to your audio session."),
                        &[PromptButton::ok("OK")],
                        cx,
                    );
                    return;
                };
                let mut buttons = vec![PromptButton::new("System default")];
                buttons.extend(
                    outputs
                        .iter()
                        .map(|(_, label)| PromptButton::new(label.clone())),
                );
                buttons.push(PromptButton::cancel("Cancel"));
                let reply =
                    window.prompt(PromptLevel::Info, "Choose audio output", None, &buttons, cx);
                cx.spawn(async move |this, cx| {
                    if let Ok(index) = reply.await {
                        if index <= outputs.len() {
                            let selected = index.checked_sub(1).map(|i| outputs[i].0.clone());
                            this.update(cx, |this, cx| {
                                this.select_audio_output(selected);
                                cx.notify();
                            })
                            .ok();
                        }
                    }
                })
                .detach();
            },
        ));
        div()
            .flex()
            .flex_col()
            .items_end()
            .gap_1()
            .child(div().max_w(px(180.)).truncate().text_xs().child(status))
            .child(choose)
            .into_any_element()
    }

    fn settings_panel(&self, cx: &mut Context<Self>) -> AnyElement {
        let q = self.settings_query.to_lowercase();
        let searching = !q.is_empty();

        let search_text = if searching {
            format!("{}|", self.settings_query)
        } else {
            "Search settings…".to_string()
        };
        let search = div()
            .px_3()
            .py_2()
            .rounded_md()
            .truncate()
            .bg(rgba(0xffffff1a))
            .text_color(if searching {
                rgba(0xffffffff)
            } else {
                rgba(0xffffff80)
            })
            .child(search_text);

        let sections: Vec<Stateful<Div>> = SECTIONS
            .iter()
            .enumerate()
            .map(|(k, name)| {
                let active = !searching && self.settings_section == k;
                div()
                    .id(("set-sec", k))
                    .with_hint(format!("Open {name} settings"))
                    .px_3()
                    .py_2()
                    .rounded_md()
                    .cursor_pointer()
                    .bg(rgb(if active {
                        WARM_BUTTON_ACTIVE
                    } else {
                        WARM_BUTTON
                    }))
                    .hover(|s| s.bg(rgb(WARM_BUTTON_HOVER)))
                    .child(*name)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.settings_section = k;
                        this.settings_query.clear();
                        cx.notify();
                    }))
            })
            .collect();

        let rows: Vec<&SettingRow> = SETTING_ROWS
            .iter()
            .filter(|r| {
                if !cfg!(target_os = "linux")
                    && matches!(r.key, "audio_output" | "pause_on_disconnect")
                {
                    return false;
                }
                if r.key == "wayland_titlebar" && !Self::wayland_titlebar_available() {
                    return false;
                }
                if searching {
                    r.title.to_lowercase().contains(&q) || r.desc.to_lowercase().contains(&q)
                } else {
                    r.section == self.settings_section
                }
            })
            .collect();

        let heading = if searching {
            format!("Results for “{}”", self.settings_query)
        } else {
            SECTIONS[self.settings_section].to_string()
        };
        let mut body = div()
            .id("settings-body")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap_3()
            .px_6()
            .pb_6();

        if !searching && self.settings_section == 5 {
            body = body.child(
                div()
                    .h(px(168.))
                    .flex_none()
                    .rounded_xl()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap_2()
                    .text_color(rgb(0x382219))
                    .bg(linear_gradient(
                        160.,
                        linear_color_stop(rgb(0xffd7b6), 0.),
                        linear_color_stop(rgb(0xf4ad80), 1.),
                    ))
                    .child(
                        div()
                            .w(px(72.))
                            .h(px(72.))
                            .rounded_lg()
                            .bg(rgba(0xffffff33))
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(28.))
                            .child(img(Self::rustune_logo()).size_full().rounded_lg()),
                    )
                    .child(div().font_weight(FontWeight::BOLD).child("Rustune"))
                    .child(
                        div()
                            .text_sm()
                            .text_color(rgb(0x654331))
                            .child(format!("Version {}", env!("CARGO_PKG_VERSION"))),
                    ),
            );
        }

        if !searching && self.settings_section == 5 {
            body = body.child(
                div()
                    .flex_none()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_3()
                    .px_4()
                    .py_3()
                    .rounded_lg()
                    .bg(rgba(0xffffff14))
                    .child(div().font_weight(FontWeight::SEMIBOLD).child("Made by"))
                    .children(
                        [
                            ("@omartm", DISCORD_CREDIT_ICON.with(Arc::clone)),
                            ("opensourcecereal", GITHUB_CREDIT_ICON.with(Arc::clone)),
                        ]
                        .into_iter()
                        .map(|(name, icon)| {
                            div()
                                .flex()
                                .items_center()
                                .gap_1()
                                .child(img(icon).size(px(20.)).flex_none())
                                .child(name)
                        }),
                    ),
            );
        }

        if rows.is_empty() {
            body = body.child(
                div()
                    .text_sm()
                    .text_color(rgba(0xffffff80))
                    .child(if searching {
                        "No settings match your search"
                    } else {
                        "Options for this section arrive in the next update"
                    }),
            );
        }

        if rows.iter().any(|row| row.section == 3) && !self.storage_note.is_empty() {
            body = body.child(
                div()
                    .text_sm()
                    .whitespace_normal()
                    .child(self.storage_note.clone()),
            );
        }
        for (ri, r) in rows.into_iter().enumerate() {
            let key = r.key;
            let control: AnyElement = match r.kind {
                0 => {
                    let on = self.setting_bool(key);
                    div()
                        .id(("set-sw", ri))
                        .with_hint(format!(
                            "{} {}",
                            if on { "Turn off" } else { "Turn on" },
                            r.title
                        ))
                        .relative()
                        .w(px(44.))
                        .h(px(24.))
                        .flex_none()
                        .rounded_full()
                        .cursor_pointer()
                        .bg(rgb(if on { WARM_BUTTON_ACTIVE } else { WARM_BUTTON }))
                        .child(
                            div()
                                .absolute()
                                .top(px(3.))
                                .left(px(if on { 23. } else { 3. }))
                                .w(px(18.))
                                .h(px(18.))
                                .rounded_full()
                                .bg(if on {
                                    rgba(0x2a2142ff)
                                } else {
                                    rgba(0xffffffcc)
                                }),
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.toggle_setting(key);
                            cx.notify();
                        }))
                        .into_any_element()
                }
                1 => {
                    let cur = self.setting_choice(key);
                    div()
                        .flex()
                        .flex_row()
                        .gap_1()
                        .flex_none()
                        .children(r.opts.iter().enumerate().map(|(oi, name)| {
                            div()
                                .id(("set-ch", ri * 10 + oi))
                                .with_hint(format!("Set {} to {}", r.title, name))
                                .px_3()
                                .py_1()
                                .rounded_md()
                                .text_sm()
                                .cursor_pointer()
                                .bg(rgb(if cur == oi {
                                    WARM_BUTTON_ACTIVE
                                } else {
                                    WARM_BUTTON
                                }))
                                .hover(|s| s.bg(rgb(WARM_BUTTON_HOVER)))
                                .child(*name)
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.set_choice(key, oi);
                                    cx.notify();
                                }))
                        }))
                        .into_any_element()
                }
                12 if key == "sleep_timer" => {
                    let mode = self.setting_choice(key);
                    div()
                        .flex()
                        .flex_none()
                        .flex_col()
                        .items_end()
                        .gap_1()
                        .child(self.theme_slider(key, cx))
                        .child(
                            div().flex().gap_1().children(
                                [("sleep-off", "Off", 0), ("sleep-end", "End of track", 3)]
                                    .into_iter()
                                    .map(|(id, label, value)| {
                                        settings_pill_btn(id, label)
                                            .bg(rgb(if mode == value {
                                                WARM_BUTTON_ACTIVE
                                            } else {
                                                WARM_BUTTON
                                            }))
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.set_choice("sleep_timer", value);
                                                cx.notify();
                                            }))
                                    }),
                            ),
                        )
                        .into_any_element()
                }
                12 => self.theme_slider(key, cx),
                4 => self.theme_slider(key, cx),
                5 => self.theme_wheel(cx),
                6 => self.wallpaper_buttons(cx),
                9 => self.audio_output_button(cx),
                10 => div().into_any_element(),
                7 => self.storage_buttons(key, cx),
                8 => settings_pill_btn(key, "Clear")
                    .on_click(cx.listener(move |_, _, window, cx| {
                        let reply = window.prompt(
                            PromptLevel::Warning,
                            &format!("Clear {}?", r.title),
                            None,
                            &[PromptButton::ok("Clear"), PromptButton::cancel("Cancel")],
                            cx,
                        );
                        cx.spawn(async move |this, cx| {
                            if let Ok(0) = reply.await {
                                this.update(cx, |this, cx| {
                                    this.storage_note = this.clear_storage_item(key);
                                    cx.notify();
                                })
                                .ok();
                            }
                        })
                        .detach();
                    }))
                    .into_any_element(),
                11 => settings_pill_btn("run-setup-wizard", "Run setup wizard")
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.close_settings();
                        this.setup = Some(crate::setup::Setup::default());
                        window.focus(&this.root_focus);
                        cx.notify();
                    }))
                    .into_any_element(),
                2 => settings_pill_btn(
                    "set-shortcuts",
                    if self.show_shortcuts { "Hide" } else { "Show" },
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.show_shortcuts = !this.show_shortcuts;
                    cx.notify();
                }))
                .into_any_element(),
                _ => settings_pill_btn(
                    "set-diag",
                    if self.settings_note == "copied" {
                        "Copied ✓"
                    } else {
                        "Copy diagnostics"
                    },
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    let t = this.diagnostics();
                    cx.write_to_clipboard(ClipboardItem::new_string(t));
                    this.settings_note = "copied".to_string();
                    cx.notify();
                }))
                .into_any_element(),
            };
            let mut row = div()
                .flex()
                .flex_col()
                .gap_2()
                .px_4()
                .py_3()
                .rounded_lg()
                .bg(rgba(0xffffff14))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap_4()
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .flex_1()
                                .min_w_0()
                                .child(div().font_weight(FontWeight::SEMIBOLD).child(r.title))
                                .child(div().text_sm().text_color(rgba(0xffffff99)).child(r.desc)),
                        )
                        .child(control),
                );
            if matches!(key, "music_folders" | "excluded_folders") {
                let excluded = key == "excluded_folders";
                let folders = if excluded {
                    &self.excluded_folders
                } else {
                    &self.music_folders
                };
                row =
                    row.children(folders.iter().enumerate().map(|(index, folder)| {
                        let target = folder.clone();
                        div()
                            .id((key, index))
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .child(folder.display().to_string()),
                            )
                            .child(settings_pill_btn("remove-folder", "Remove").on_click(
                                cx.listener(move |this, _, _, cx| {
                                    let folders = if excluded {
                                        &mut this.excluded_folders
                                    } else {
                                        &mut this.music_folders
                                    };
                                    folders.retain(|path| path != &target);
                                    this.save_state();
                                    cx.notify();
                                }),
                            ))
                    }));
            }
            if r.kind == 2 && self.show_shortcuts {
                let keys = [
                    ("Space", "Play or pause"),
                    ("← / →", "Seek back or forward"),
                    ("↑ / ↓", "Volume up or down"),
                    ("N / P", "Next or previous song"),
                    ("F11", "Toggle fullscreen"),
                    ("Esc", "Close menus and panels"),
                ];
                row = row.child(div().flex().flex_col().gap_1().pt_1().children(
                    keys.into_iter().map(|(k, d)| {
                        div()
                            .flex()
                            .flex_row()
                            .gap_3()
                            .child(div().w(px(80.)).text_color(rgba(0xffffffcc)).child(k))
                            .child(div().text_color(rgba(0xffffff99)).child(d))
                    }),
                ));
            }
            body = body.child(row);
        }

        let close = div()
            .flex_none()
            .flex()
            .flex_col()
            .items_center()
            .gap_1()
            .child(
                round_btn("set-close", "✕", 36., false, false).on_click(cx.listener(
                    |this, _, window, cx| {
                        this.close_settings();
                        window.blur();
                        cx.notify();
                    },
                )),
            )
            .child(div().text_xs().text_color(rgba(0xffffff80)).child("ESC"));

        let left = div()
            .w(px(240.))
            .h_full()
            .flex_none()
            .flex()
            .flex_col()
            .gap_1()
            .p_4()
            .bg(rgba(0x00000033))
            .child(div().pb_2().child(search))
            .children(sections);
        let right = div()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_between()
                    .gap_4()
                    .px_6()
                    .py_3()
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_size(px(24.))
                            .font_weight(FontWeight::BOLD)
                            .child(heading),
                    )
                    .child(close),
            )
            .child(body);

        let (top, bottom) = self.background_colors();
        let panel = div()
            .id("settings-panel")
            .track_focus(&self.settings_focus)
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                if this.handle_timing_key(ev, cx) {
                    cx.stop_propagation();
                    return;
                }
                let k = &ev.keystroke;
                let ctrl = k.modifiers.control || k.modifiers.platform;
                if ctrl {
                    if k.key.as_str() == "v" {
                        if let Some(t) = cx.read_from_clipboard().and_then(|c| c.text()) {
                            let t: String = t.chars().filter(|c| !c.is_control()).collect();
                            this.settings_query.push_str(&t);
                            this.settings_query = this.settings_query.chars().take(60).collect();
                        }
                        cx.notify();
                    }
                    return;
                }
                match k.key.as_str() {
                    "escape" => {
                        this.close_settings();
                        window.blur();
                    }
                    "backspace" => {
                        this.settings_query.pop();
                    }
                    _ => {
                        if let Some(ch) = &k.key_char {
                            if !ch.chars().any(|c| c.is_control())
                                && this.settings_query.chars().count() < 60
                            {
                                this.settings_query.push_str(ch);
                            }
                        } else {
                            return;
                        }
                    }
                }
                cx.notify();
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _: &MouseDownEvent, window, cx| {
                    this.commit_timing_input();
                    window.focus(&this.settings_focus);
                    cx.stop_propagation();
                    cx.notify();
                }),
            )
            .relative()
            .w(px(900.))
            .h(px(580.))
            .max_w_full()
            .max_h_full()
            .flex()
            .flex_row()
            .rounded_xl()
            .overflow_hidden()
            .border_1()
            .border_color(rgba(0xffffff26))
            .bg(linear_gradient(
                160.,
                linear_color_stop(rgba((top << 8) | 0xe0), 0.),
                linear_color_stop(rgba((bottom << 8) | 0xe8), 1.),
            ))
            .child(left)
            .child(right);

        div()
            .id("settings-overlay")
            .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, _, cx| {
                if let Some((key, bounds)) = this.theme_drag {
                    if ev.dragging() {
                        this.update_theme_pointer(key, bounds, ev.position);
                        cx.notify();
                    } else {
                        this.finish_theme_drag();
                        cx.notify();
                    }
                }
            }))
            .capture_any_mouse_up(cx.listener(|this, ev: &MouseUpEvent, _, cx| {
                if ev.button != MouseButton::Left {
                    return;
                }
                if let Some((key, bounds)) = this.theme_drag {
                    this.update_theme_pointer(key, bounds, ev.position);
                    this.finish_theme_drag();
                    cx.notify();
                }
            }))
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            .p_4()
            .bg(rgba(0x000000a0))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _: &MouseDownEvent, window, cx| {
                    this.close_settings();
                    window.blur();
                    cx.stop_propagation();
                    cx.notify();
                }),
            )
            .child(panel)
            .with_animation(
                "settings-in",
                Animation::new(self.anim(180)).with_easing(ease_in_out),
                |el, d| el.opacity(d),
            )
            .into_any_element()
    }
}
