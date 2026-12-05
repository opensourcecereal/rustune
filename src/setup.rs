use crate::{
    player::Player,
    ui::{ButtonTooltip, WARM_BUTTON, WARM_BUTTON_ACTIVE, WARM_BUTTON_HOVER},
};
use gpui::{prelude::*, *};
use std::{collections::HashMap, path::PathBuf, sync::Arc, time::Instant};

#[derive(Clone, Copy, Default)]
enum Step {
    #[default]
    Welcome,
    Music,
    Preferences,
    Discord,
}

#[derive(Default)]
pub(crate) struct Setup {
    step: Step,
    folders: Vec<PathBuf>,
    watch: bool,
    picking: bool,
    note: String,
    hover: HashMap<&'static str, ButtonMotion>,
}

struct ButtonMotion {
    from: f32,
    hovered: bool,
    started: Instant,
}

impl ButtonMotion {
    fn amount(&self) -> f32 {
        let t = (self.started.elapsed().as_secs_f32() / 0.16).min(1.0);
        let eased = 1.0 - (1.0 - t).powi(3);
        let target = if self.hovered { 1.0 } else { 0.0 };
        self.from + (target - self.from) * eased
    }
}

impl Player {
    fn setup_action(
        &self,
        id: &'static str,
        label: &'static str,
        hint: impl Into<SharedString>,
        selected: bool,
        cx: &mut Context<Self>,
        action: impl Fn(&mut Self, &mut Context<Self>) + 'static,
    ) -> Stateful<Div> {
        let motion = self.setup.as_ref().and_then(|setup| setup.hover.get(id));
        let zoom = if self.cfg.animations {
            motion.map_or(0.0, ButtonMotion::amount)
        } else {
            0.0
        };
        let tint = if motion.is_some_and(|motion| motion.hovered) {
            WARM_BUTTON_HOVER
        } else if selected {
            WARM_BUTTON_ACTIVE
        } else {
            WARM_BUTTON
        };
        let expand = px(-2.5 * zoom);

        div()
            .id(id)
            .with_hint(hint)
            .relative()
            .cursor_pointer()
            .px_3()
            .py_1()
            .text_sm()
            .child(div().opacity(0.0).child(label))
            .child(
                div()
                    .absolute()
                    .top(expand)
                    .left(expand)
                    .right(expand)
                    .bottom(expand)
                    .rounded_md()
                    .bg(rgb(tint))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(14.0 + zoom))
                    .child(label),
            )
            .on_hover(cx.listener(move |p, hovered: &bool, _, cx| {
                if let Some(setup) = &mut p.setup {
                    let from = setup.hover.get(id).map_or(0.0, ButtonMotion::amount);
                    setup.hover.insert(
                        id,
                        ButtonMotion {
                            from,
                            hovered: *hovered,
                            started: Instant::now(),
                        },
                    );
                    cx.notify();
                }
            }))
            .on_click(cx.listener(move |p, _, _, cx| {
                action(p, cx);
                cx.notify();
            }))
    }

    fn setup_button(
        &self,
        id: &'static str,
        label: &'static str,
        cx: &mut Context<Self>,
        action: impl Fn(&mut Self, &mut Context<Self>) + 'static,
    ) -> Stateful<Div> {
        self.setup_action(id, label, label, false, cx, action)
    }

    fn setup_toggle(
        &self,
        key: &'static str,
        label: &'static str,
        enabled: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        div()
            .w_full()
            .flex()
            .items_center()
            .justify_between()
            .gap_2()
            .child(div().min_w_0().text_sm().whitespace_normal().child(label))
            .child(
                self.setup_action(
                    key,
                    if enabled { "On" } else { "Off" },
                    format!("{} {label}", if enabled { "Turn off" } else { "Turn on" }),
                    enabled,
                    cx,
                    move |p, _| p.toggle_setting(key),
                )
                .flex_none(),
            )
    }

    pub(crate) fn rustune_logo() -> Arc<Image> {
        thread_local! {
            static LOGO: Arc<Image> = Arc::new(Image::from_bytes(
                ImageFormat::Png,
                include_bytes!("../assets/rustune.png").to_vec(),
            ));
        }
        LOGO.with(Arc::clone)
    }

    fn set_setup_step(&mut self, step: Step) {
        if let Some(setup) = &mut self.setup {
            setup.step = step;
            setup.note.clear();
        }
    }

    fn finish_setup(&mut self, remember_folders: bool) {
        if let Some(setup) = self.setup.take() {
            if remember_folders && setup.watch && !setup.folders.is_empty() {
                for folder in setup.folders {
                    if !self.music_folders.contains(&folder) {
                        self.music_folders.push(folder);
                    }
                }
                if !self.setting_bool("scan_music_at_start") {
                    self.toggle_setting("scan_music_at_start");
                }
            }
        }
        self.setup_complete = true;
        self.show_home = true;
        self.save_state();
    }

    fn setup_pick_music(&mut self, folders: bool, cx: &mut Context<Self>) {
        let Some(setup) = &mut self.setup else { return };
        if setup.picking {
            return;
        }
        setup.picking = true;
        setup.note = if folders {
            "Looking for music…".into()
        } else {
            String::new()
        };
        let picker = cx.prompt_for_paths(PathPromptOptions {
            files: !folders,
            directories: folders,
            multiple: true,
            prompt: None,
        });

        cx.spawn(async move |this, cx| {
            let (selected, note) = match picker.await {
                Ok(Ok(Some(paths))) => (paths, None),
                Ok(Ok(None)) => (Vec::new(), None),
                _ => (Vec::new(), Some("Could not open the file picker.")),
            };
            let watched = if folders {
                selected.clone()
            } else {
                Vec::new()
            };
            let picked = !selected.is_empty();
            let paths = if folders && picked {
                cx.background_executor()
                    .spawn(async move { Self::audio_paths_in_folders(selected) })
                    .await
            } else {
                selected
            };

            this.update(cx, |this, cx| {
                if this.setup.is_none() {
                    return;
                }
                let before = this.songs.len();
                if picked {
                    this.add_songs(paths.into_iter().filter(|path| path.is_file()).collect());
                }
                let added = this.songs.len() - before;
                if let Some(setup) = &mut this.setup {
                    for folder in watched {
                        if !setup.folders.contains(&folder) {
                            setup.folders.push(folder);
                        }
                    }
                    setup.picking = false;
                    setup.note = if let Some(note) = note {
                        note.into()
                    } else if !picked {
                        String::new()
                    } else if added == 0 {
                        "No new tracks found.".into()
                    } else {
                        format!("Added {added} new tracks.")
                    };
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn setup_pick_extra(&mut self, backup: bool, cx: &mut Context<Self>) {
        let Some(setup) = &mut self.setup else { return };
        if setup.picking {
            return;
        }
        setup.picking = true;
        setup.note.clear();
        let picker = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: None,
        });
        cx.spawn(async move |this, cx| {
            let selected = picker.await;
            this.update(cx, |this, cx| {
                if this.setup.is_none() {
                    return;
                }
                let note = match selected {
                    Ok(Ok(Some(paths))) => match paths.into_iter().next() {
                        Some(path) if backup => match this.import_library(&path) {
                            Ok(()) => "Backup merged. Missing audio files were skipped.".into(),
                            Err(error) => format!("Import failed: {error}"),
                        },
                        Some(path) => {
                            this.set_wallpaper(path);
                            if this.settings_note == "image-error" {
                                "Could not open that file. Videos require FFmpeg.".into()
                            } else {
                                String::new()
                            }
                        }
                        None => String::new(),
                    },
                    Ok(Ok(None)) => String::new(),
                    _ => "Could not open the file picker.".into(),
                };
                if let Some(setup) = &mut this.setup {
                    setup.picking = false;
                    setup.note = note;
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(crate) fn setup_panel(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let setup = self.setup.as_ref()?;
        let animated = self.cfg.animations;
        if animated {
            window.request_animation_frame();
        }
        let title = match setup.step {
            Step::Welcome => "Welcome to Rustune",
            Step::Music => "Add your music",
            Step::Preferences => "Make it yours",
            Step::Discord => "Discord Rich Presence",
        };
        let logo = if matches!(setup.step, Step::Discord) {
            thread_local! {
                static DISCORD_LOGO: Arc<Image> = Arc::new(Image::from_bytes(
                    ImageFormat::Svg, include_bytes!("../assets/discord.svg").to_vec(),
                ));
            }
            DISCORD_LOGO.with(Arc::clone)
        } else {
            Self::rustune_logo()
        };
        let compact = matches!(setup.step, Step::Preferences);
        let logo_size = if compact { 72.0 } else { 104.0 };
        let mut card = div()
            .w_full()
            .flex_none()
            .flex()
            .flex_col()
            .items_center()
            .gap_3()
            .px_4()
            .pt_2()
            .pb_3()
            .text_color(rgb(0xfff4e9))
            .child(
                img(logo)
                    .w(px(logo_size))
                    .h(px(logo_size))
                    .object_fit(ObjectFit::Contain)
                    .rounded_xl()
                    .flex_none(),
            )
            .child(
                div()
                    .w_full()
                    .text_center()
                    .text_size(px(28.))
                    .font_weight(FontWeight::BOLD)
                    .child(title),
            );

        let mut actions = div().flex().items_center().gap_2();
        match setup.step {
            Step::Welcome => {
                card = card.child(
                    div()
                        .w_full()
                        .text_center()
                        .child("Add your music and choose how Rustune looks."),
                );
                actions =
                    actions
                        .child(self.setup_button("setup-skip", "Skip setup", cx, |p, _| {
                            p.finish_setup(false)
                        }))
                        .child(self.setup_button("setup-start", "Get started", cx, |p, _| {
                            p.set_setup_step(Step::Music)
                        }));
            }
            Step::Music => {
                card = card
                    .child(format!("{} tracks in your library", self.songs.len()))
                    .children((!setup.note.is_empty()).then(|| {
                        div()
                            .w_full()
                            .text_center()
                            .text_sm()
                            .child(setup.note.clone())
                    }));
                if !setup.picking {
                    card = card.child(
                        div()
                            .flex()
                            .flex_wrap()
                            .justify_center()
                            .gap_2()
                            .child(self.setup_button(
                                "setup-import",
                                "Import playlists and favorites",
                                cx,
                                |p, cx| {
                                    p.setup_pick_extra(true, cx);
                                },
                            ))
                            .child(
                                self.setup_button("setup-files", "Choose files", cx, |p, cx| {
                                    p.setup_pick_music(false, cx)
                                }),
                            )
                            .child(self.setup_button(
                                "setup-folders",
                                "Choose folders",
                                cx,
                                |p, cx| p.setup_pick_music(true, cx),
                            )),
                    );
                    if !setup.folders.is_empty() {
                        let label = if setup.watch {
                            "✓ Scan these folders at startup"
                        } else {
                            "Scan these folders at startup"
                        };
                        card = card.child(self.setup_button("setup-watch", label, cx, |p, _| {
                            if let Some(setup) = &mut p.setup {
                                setup.watch = !setup.watch;
                            }
                        }));
                    }
                    actions = actions
                        .child(self.setup_button("setup-music-back", "Back", cx, |p, _| {
                            p.set_setup_step(Step::Welcome)
                        }))
                        .child(self.setup_button("setup-continue", "Continue", cx, |p, _| {
                            p.set_setup_step(Step::Preferences)
                        }));
                }
            }
            Step::Preferences => {
                let background = self.setting_choice("background");
                let choices = [
                    ("setup-warm", "Warm waves", 2),
                    ("setup-cover", "Album cover colors", 0),
                ];

                if setup.picking {
                    card = card.child("Choose a background file.");
                } else {
                    card = card
                        .child(div().font_weight(FontWeight::SEMIBOLD).child("Background"))
                        .child(
                            div()
                                .flex_none()
                                .flex()
                                .flex_col()
                                .items_center()
                                .gap_2()
                                .child(div().flex_none().flex().justify_center().gap_2().children(
                                    choices[..2].iter().copied().map(|(id, label, choice)| {
                                        self.setup_action(
                                            id,
                                            label,
                                            label,
                                            background == choice,
                                            cx,
                                            move |p, _| {
                                                p.set_choice("background", choice);
                                            },
                                        )
                                    }),
                                ))
                                .child(
                                    div()
                                        .flex_none()
                                        .flex()
                                        .justify_center()
                                        .gap_2()
                                        .child(self.setup_action(
                                            "setup-solid",
                                            "Custom color",
                                            "Use a custom color",
                                            background == 1,
                                            cx,
                                            |p, _| p.set_choice("background", 1),
                                        ))
                                        .child(self.setup_action(
                                            "setup-image",
                                            if background == 3 {
                                                "Change background"
                                            } else {
                                                "Image, GIF, or video"
                                            },
                                            "Choose a local background",
                                            background == 3,
                                            cx,
                                            |p, cx| p.setup_pick_extra(false, cx),
                                        )),
                                ),
                        );

                    if !setup.note.is_empty() {
                        card = card.child(div().text_sm().child(setup.note.clone()));
                    }
                    if let Some(wallpaper) = &self.wallpaper {
                        let dimming = [
                            ("setup-dim-low", "25%", 25),
                            ("setup-dim-medium", "50%", 50),
                            ("setup-dim-high", "75%", 75),
                        ];
                        card = card
                            .child(
                                div()
                                    .w_full()
                                    .h(px(96.))
                                    .flex_none()
                                    .overflow_hidden()
                                    .child(wallpaper.layer(
                                        window,
                                        animated,
                                        self.cfg.image_dimming,
                                    )),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .items_center()
                                    .justify_center()
                                    .gap_2()
                                    .child(format!("Image dimming {}%", self.cfg.image_dimming))
                                    .children(dimming.into_iter().map(|(id, label, value)| {
                                        self.setup_action(
                                            id,
                                            label,
                                            format!("Set image dimming to {label}"),
                                            self.cfg.image_dimming == value,
                                            cx,
                                            move |p, _| {
                                                p.cfg.image_dimming = value;
                                                p.save_state();
                                            },
                                        )
                                    })),
                            );
                    }

                    let group = || {
                        div()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .rounded_xl()
                            .bg(rgba(0x1b110eda))
                            .p_3()
                    };
                    let mut interface = group()
                        .child(div().font_weight(FontWeight::SEMIBOLD).child("Interface"))
                        .child(self.setup_toggle(
                            "sidebar_on_start",
                            "Show the sidebar on startup",
                            self.setting_bool("sidebar_on_start"),
                            cx,
                        ));
                    if Self::wayland_titlebar_available() {
                        interface = interface.child(self.setup_toggle(
                            "wayland_titlebar",
                            "Show the title bar on Wayland",
                            self.setting_bool("wayland_titlebar"),
                            cx,
                        ));
                    }

                    let resume_last = self.setting_bool("resume_last");
                    let mut playback = group()
                        .child(
                            div()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child("Playback and accessibility"),
                        )
                        .child(self.setup_toggle(
                            "resume_last",
                            "Open with the last song paused",
                            resume_last,
                            cx,
                        ));
                    if resume_last {
                        playback = playback.child(self.setup_toggle(
                            "remember_position",
                            "Resume from the saved position",
                            self.setting_bool("remember_position"),
                            cx,
                        ));
                    }
                    playback = playback
                        .child(self.setup_toggle(
                            "lyrics_online",
                            "Look up lyrics online",
                            self.setting_bool("lyrics_online"),
                            cx,
                        ))
                        .child(self.setup_toggle(
                            "animations",
                            "Reduce motion",
                            !self.setting_bool("animations"),
                            cx,
                        ))
                        .child(self.setup_toggle(
                            "replaygain",
                            "Level track volume with ReplayGain",
                            self.setting_bool("replaygain"),
                            cx,
                        ));
                    let groups = div().w_full().flex_none().flex().gap_2();
                    let groups = if window.viewport_size().width >= px(700.) {
                        groups
                            .flex_row()
                            .child(interface.flex_1())
                            .child(playback.flex_1())
                    } else {
                        groups
                            .flex_col()
                            .child(interface.w_full())
                            .child(playback.w_full())
                    };
                    card = card.child(groups);

                    actions = actions
                        .child(self.setup_button("setup-prefs-back", "Back", cx, |p, _| {
                            p.set_setup_step(Step::Music)
                        }))
                        .child(
                            self.setup_button("setup-discord-next", "Continue", cx, |p, _| {
                                p.set_setup_step(Step::Discord);
                            }),
                        );
                }
            }
            Step::Discord => {
                let sharing = self.setting_bool("discord_rich_presence");
                let mut options = div()
                    .w_full()
                    .flex_none()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .rounded_xl()
                    .bg(rgba(0x1b110eda))
                    .p_4()
                    .child(div().text_sm().whitespace_normal().child(
                        "Show your current song, artist, and progress on your Discord profile.",
                    ))
                    .child(self.setup_toggle(
                        "discord_rich_presence",
                        "Share what I’m playing",
                        sharing,
                        cx,
                    ));
                if sharing {
                    options =
                        options
                            .child(self.setup_toggle(
                                "discord_cover_art",
                                "Look up public cover art",
                                self.setting_bool("discord_cover_art"),
                                cx,
                            ))
                            .child(div().text_sm().whitespace_normal().child(
                                "Cover lookup sends the song title and artist to MusicBrainz.",
                            ));
                }
                card = card.child(options);
                actions =
                    actions
                        .child(self.setup_button("setup-discord-back", "Back", cx, |p, _| {
                            p.set_setup_step(Step::Preferences);
                        }))
                        .child(self.setup_button("setup-finish", "Finish", cx, |p, _| {
                            p.finish_setup(true)
                        }));
            }
        }

        let page = if self.cfg.animations {
            card.with_animation(
                ("setup-step", setup.step as usize),
                Animation::new(std::time::Duration::from_millis(330)).with_easing(ease_out_quint()),
                |element, progress| {
                    element
                        .relative()
                        .top(px(14.0 * (1.0 - progress)))
                        .opacity(progress)
                },
            )
            .into_any_element()
        } else {
            card.into_any_element()
        };
        let height: f32 = window.viewport_size().height.into();
        let available = (height - self.wayland_titlebar_height(window) - 32.0).max(0.0);
        let page = div()
            .w(px(850.))
            .max_w_full()
            .h(px(available.min(if compact { 660.0 } else { 420.0 })))
            .flex()
            .flex_col()
            .min_h_0()
            .child(
                div()
                    .id("setup-scroll")
                    .w_full()
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(page),
            )
            .child(
                actions
                    .w_full()
                    .flex_none()
                    .justify_center()
                    .py_2()
                    .text_color(rgb(0xfff4e9)),
            );

        Some(
            div()
                .id("setup-overlay")
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .occlude()
                .overflow_hidden()
                .p_4()
                .flex()
                .items_center()
                .justify_center()
                .bg(linear_gradient(
                    155.,
                    linear_color_stop(rgb(0x261914), 0.),
                    linear_color_stop(rgb(0x100c0b), 1.),
                ))
                .child(
                    canvas(
                        |_, _, _| (),
                        move |bounds, _, window, _| {
                            paint_setup_waves(bounds, window, animated);
                        },
                    )
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full(),
                )
                .child(page)
                .into_any_element(),
        )
    }
}

pub(crate) fn paint_setup_waves(bounds: Bounds<Pixels>, window: &mut Window, animated: bool) {
    use std::{f32::consts::TAU, time::Instant};

    thread_local! {
        static WAVE_CLOCK: Instant = Instant::now();
    }

    let phase = if animated {
        WAVE_CLOCK.with(|start| start.elapsed().as_secs_f32() * 0.65 % TAU)
    } else {
        0.0
    };
    let width: f32 = bounds.size.width.into();
    let height: f32 = bounds.size.height.into();
    let strands = [
        (0.12, 0.040, 1.2, 0xd4865530),
        (0.18, 0.048, 1.5, 0xef9d603d),
        (0.23, 0.033, 1.0, 0x9a594246),
        (0.74, 0.045, 1.7, 0xb7764e30),
        (0.79, 0.059, 2.0, 0xffaa6b52),
        (0.84, 0.047, 1.5, 0xce7f5940),
        (0.90, 0.033, 1.0, 0x9a59423d),
    ];

    for (index, (center, amplitude, weight, tint)) in strands.into_iter().enumerate() {
        let mut path = PathBuilder::stroke(px(weight));
        let offset = index as f32 * 0.75;
        for sample in 0..=96 {
            let x = sample as f32 / 96.0;
            let envelope = 0.45 + 0.55 * (x * std::f32::consts::PI).sin();
            let ripple = (x * TAU * 1.45 + phase + offset).sin()
                + 0.24 * (x * TAU * 3.2 - phase * 2.0 + offset).sin();
            let y = center + amplitude * envelope * ripple;
            let position = point(
                bounds.origin.x + px(width * x),
                bounds.origin.y + px(height * y),
            );
            if sample == 0 {
                path.move_to(position);
            } else {
                path.line_to(position);
            }
        }
        if let Ok(path) = path.build() {
            window.paint_path(path, rgba(tint));
        }
    }
}
