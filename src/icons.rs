use gpui::{prelude::*, *};

pub(crate) fn button_icon(glyph: &str, button_size: f32, active: bool) -> Option<AnyElement> {
    let icon = match glyph {
        "☰" => "sidebar",
        "▶" => "play",
        "❚❚" => "pause",
        "◀◀" => "previous",
        "▶▶" => "next",
        "⏪" => "backward",
        "⏩" => "forward",
        "⇄" => "shuffle",
        "↻" => "repeat",
        "↻1" => "repeat-once",
        "♫" => "lyrics",
        "♥" => "favorite",
        "⚙" => "settings",
        "▤" => "playlist",
        "+" => "add",
        "‹" | "←" => "left",
        "→" => "right",
        "✎" => "edit",
        "✕" => "close",
        _ => return None,
    };
    let edge = (button_size * 0.53).clamp(16.0, 34.0);
    Some(
        canvas(
            |_, _, _| (),
            move |bounds, _, window, _| {
                let mut pen = Pen {
                    window,
                    origin: bounds.origin,
                    scale: edge / 24.0,
                    color: if active { rgb(0xffcb9e) } else { rgb(0xfff7f0) },
                };
                match icon {
                    "sidebar" => {
                        pen.rect(3., 5., 18., 14., 2.8, false);
                        pen.line(&[(9., 5.5), (9., 18.5)]);
                    }
                    "play" => pen.shape(&[(8., 4.5), (20., 12.), (8., 19.5)], true, true),
                    "pause" => {
                        pen.rect(6.5, 5., 3.8, 14., 1.5, true);
                        pen.rect(13.7, 5., 3.8, 14., 1.5, true);
                    }
                    "previous" | "next" => {
                        let x = |v| if icon == "previous" { 24.0 - v } else { v };
                        pen.shape(&[(x(5.), 5.), (x(16.), 12.), (x(5.), 19.)], true, true);
                        pen.line(&[(x(19.), 5.5), (x(19.), 18.5)]);
                    }
                    "backward" | "forward" => {
                        let x = |v| if icon == "backward" { 24.0 - v } else { v };
                        for start in [3., 12.] {
                            pen.shape(
                                &[(x(start), 6.), (x(start + 9.), 12.), (x(start), 18.)],
                                true,
                                true,
                            );
                        }
                    }
                    "shuffle" => {
                        pen.line(&[(3., 6.), (7., 6.), (17., 18.), (21., 18.)]);
                        pen.line(&[(3., 18.), (7., 18.), (17., 6.), (21., 6.)]);
                        pen.line(&[(18., 3.), (21., 6.), (18., 9.)]);
                        pen.line(&[(18., 15.), (21., 18.), (18., 21.)]);
                    }
                    "repeat" | "repeat-once" => {
                        pen.line(&[(4., 10.), (4., 8.), (5.5, 6.5), (20., 6.5)]);
                        pen.line(&[(17., 3.5), (20., 6.5), (17., 9.5)]);
                        pen.line(&[(20., 14.), (20., 16.), (18.5, 17.5), (4., 17.5)]);
                        pen.line(&[(7., 14.5), (4., 17.5), (7., 20.5)]);
                        if icon == "repeat-once" {
                            pen.line(&[(10.7, 11.), (12.2, 9.8), (12.2, 14.3)]);
                        }
                    }
                    "lyrics" => {
                        pen.rect(3.5, 4.5, 17., 13., 3., false);
                        pen.line(&[(8., 17.5), (8., 21.), (12., 17.5)]);
                        pen.line(&[(7.5, 9.), (16.5, 9.)]);
                        pen.line(&[(7.5, 13.), (13.5, 13.)]);
                    }
                    "favorite" => {
                        let mut path = if active {
                            PathBuilder::fill()
                        } else {
                            pen.stroke()
                        };
                        path.move_to(pen.point(12., 20.));
                        path.cubic_bezier_to(
                            pen.point(3.5, 8.5),
                            pen.point(7., 16.),
                            pen.point(3.5, 13.),
                        );
                        path.cubic_bezier_to(
                            pen.point(12., 7.),
                            pen.point(3.5, 3.7),
                            pen.point(9.4, 3.1),
                        );
                        path.cubic_bezier_to(
                            pen.point(20.5, 8.5),
                            pen.point(14.6, 3.1),
                            pen.point(20.5, 3.7),
                        );
                        path.cubic_bezier_to(
                            pen.point(12., 20.),
                            pen.point(20.5, 13.),
                            pen.point(17., 16.),
                        );
                        path.close();
                        pen.paint(path);
                    }
                    "settings" => {
                        let mut outline = Vec::new();
                        for tooth in 0..8 {
                            for (offset, radius) in
                                [(0.08, 7.6), (0.25, 9.6), (0.65, 9.6), (0.82, 7.6)]
                            {
                                let angle = (tooth as f32 + offset) * std::f32::consts::TAU / 8.0;
                                outline.push((
                                    12.0 + radius * angle.cos(),
                                    12.0 + radius * angle.sin(),
                                ));
                            }
                        }
                        pen.shape(&outline, true, false);
                        pen.rect(8.7, 8.7, 6.6, 6.6, 3.3, false);
                    }
                    "playlist" => {
                        pen.rect(4., 4.5, 16., 15., 2.5, false);
                        for y in [8.5, 12., 15.5] {
                            pen.line(&[(8., y), (16., y)]);
                        }
                    }
                    "add" => {
                        pen.line(&[(5.5, 12.), (18.5, 12.)]);
                        pen.line(&[(12., 5.5), (12., 18.5)]);
                    }
                    "left" | "right" => {
                        let x = |v| if icon == "left" { 24.0 - v } else { v };
                        pen.line(&[(x(5.), 12.), (x(19.), 12.)]);
                        pen.line(&[(x(13.), 6.), (x(19.), 12.), (x(13.), 18.)]);
                    }
                    "edit" => {
                        pen.shape(
                            &[
                                (4., 20.),
                                (5.4, 14.5),
                                (16.4, 3.5),
                                (20.6, 7.7),
                                (9.6, 18.7),
                            ],
                            true,
                            false,
                        );
                        pen.line(&[(14.3, 5.6), (18.5, 9.8)]);
                    }
                    "close" => {
                        pen.line(&[(6., 6.), (18., 18.)]);
                        pen.line(&[(6., 18.), (18., 6.)]);
                    }
                    _ => {}
                }
            },
        )
        .w(px(edge))
        .h(px(edge))
        .flex_none()
        .into_any_element(),
    )
}

struct Pen<'a> {
    window: &'a mut Window,
    origin: Point<Pixels>,
    scale: f32,
    color: Rgba,
}

impl Pen<'_> {
    fn point(&self, x: f32, y: f32) -> Point<Pixels> {
        point(
            self.origin.x + px(x * self.scale),
            self.origin.y + px(y * self.scale),
        )
    }

    fn stroke(&self) -> PathBuilder {
        PathBuilder::stroke(px(1.7 * self.scale))
    }

    fn paint(&mut self, path: PathBuilder) {
        if let Ok(path) = path.build() {
            self.window.paint_path(path, self.color);
        }
    }

    fn shape(&mut self, points: &[(f32, f32)], closed: bool, filled: bool) {
        let points: Vec<_> = points.iter().map(|&(x, y)| self.point(x, y)).collect();
        let mut path = if filled {
            PathBuilder::fill()
        } else {
            self.stroke()
        };
        path.add_polygon(&points, closed);
        self.paint(path);
    }

    fn line(&mut self, points: &[(f32, f32)]) {
        self.shape(points, false, false);
        if let (Some(&(a, b)), Some(&(x, y))) = (points.first(), points.last()) {
            self.rect(a - 0.85, b - 0.85, 1.7, 1.7, 0.85, true);
            self.rect(x - 0.85, y - 0.85, 1.7, 1.7, 0.85, true);
        }
    }

    fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, radius: f32, filled: bool) {
        let bounds = Bounds {
            origin: self.point(x, y),
            size: size(px(w * self.scale), px(h * self.scale)),
        };
        self.window.paint_quad(quad(
            bounds,
            px(radius * self.scale),
            if filled { self.color } else { rgba(0) },
            px(if filled { 0.0 } else { 1.7 * self.scale }),
            self.color,
            BorderStyle::default(),
        ));
    }
}
