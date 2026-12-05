#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
mod colors;
mod discord_presence;
mod gapless;
mod icons;
mod lyrics;
#[cfg(target_os = "linux")]
mod media;
mod player;
mod seek;
mod setup;
mod song;
mod ui;
mod wallpaper;
mod waveform;

use gpui::{prelude::*, *};
use player::Player;
use std::time::Duration;

fn main() {
    Application::new().run(|cx: &mut App| {
        let mut options = WindowOptions::default();
        if cx.compositor_name() == "Wayland" {
            options.window_decorations = Some(WindowDecorations::Client);
            let mut width = 1120.0_f32;
            let mut height = 670.0_f32;
            if let Some(display) = cx.primary_display() {
                let screen = display.bounds().size;
                let screen_width: f32 = screen.width.into();
                let screen_height: f32 = screen.height.into();
                width = width.min(screen_width * 0.8);
                height = height.min(screen_height * 0.8);
            }
            options.window_bounds = Some(WindowBounds::centered(size(px(width), px(height)), cx));
        }
        if let Some(titlebar) = &mut options.titlebar {
            titlebar.title = Some("Rustune".into());
        }
        cx.open_window(options, |_, cx| {
            cx.new(|cx: &mut Context<Player>| {
                #[cfg(target_os = "linux")]
                media::start(cx);
                cx.spawn(async move |this, cx| {
                    loop {
                        cx.background_executor()
                            .timer(Duration::from_millis(200))
                            .await;
                        if this.update(cx, |this, cx| this.tick(cx)).is_err() {
                            break;
                        }
                    }
                })
                .detach();
                Player::new(cx)
            })
        })
        .unwrap();
        cx.activate(true);
    });
}
