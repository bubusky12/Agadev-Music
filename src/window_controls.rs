//! Desktop window controls. Windows owns the actual move and resize loops.
use super::*;
use egui::{CursorIcon, PointerButton, ResizeDirection, ViewportCommand};

pub(super) const WIDTH: f32 = 120.;
const HEIGHT: f32 = 34.;

fn maximized(ctx: &egui::Context) -> bool {
    ctx.input(|i| i.viewport().maximized == Some(true))
}

pub(crate) fn drag_area(ui: &Ui, rect: Rect) {
    if !rect.is_positive() {
        return;
    }
    let response = ui.interact(rect, ui.id().with("move-window"), Sense::click_and_drag());
    if response.double_clicked_by(PointerButton::Primary) {
        ui.ctx()
            .send_viewport_cmd(ViewportCommand::Maximized(!maximized(ui.ctx())));
    } else if response.drag_started_by(PointerButton::Primary) {
        ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
    }
}

pub(crate) fn buttons(ui: &mut Ui, glass: bool) {
    let (group, _) = ui.allocate_exact_size(vec2(WIDTH, HEIGHT), Sense::hover());
    if glass {
        ui.painter().add(liquid::control_surface(group, false));
    } else {
        ui.painter().vline(
            group.left() - 6.,
            group.shrink(8.).y_range(),
            Stroke::new(1_f32, ui.visuals().text_color().gamma_multiply(0.18)),
        );
    }
    let zoomed = maximized(ui.ctx());
    let controls = [
        ("Minimize", ViewportCommand::Minimized(true)),
        (
            if zoomed { "Restore" } else { "Maximize" },
            ViewportCommand::Maximized(!zoomed),
        ),
        ("Close", ViewportCommand::Close),
    ];
    for (index, (name, command)) in controls.into_iter().enumerate() {
        let size = vec2(WIDTH / 3., HEIGHT);
        let rect = Rect::from_min_size(group.min + vec2(index as f32 * size.x, 0.), size);
        let response = ui.interact(rect, ui.id().with(("window-button", index)), Sense::click());
        response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, name));
        let mut color = ui.visuals().text_color();
        if response.hovered() || response.is_pointer_button_down_on() {
            let fill = if command == ViewportCommand::Close {
                color = Color32::WHITE;
                Color32::from_rgb(200, 48, 62)
            } else {
                color.gamma_multiply(0.15)
            };
            ui.painter().rect_filled(rect.shrink(2.), 7., fill);
        }
        let painter = ui.painter();
        let center = rect.center();
        let stroke = Stroke::new(1.35_f32, color);
        let square = Rect::from_center_size(center, Vec2::splat(11.));
        match command {
            ViewportCommand::Minimized(_) => {
                painter.hline(square.x_range(), center.y, stroke);
            }
            ViewportCommand::Maximized(true) => {
                painter.rect_stroke(square, 2., stroke, egui::StrokeKind::Middle);
            }
            ViewportCommand::Maximized(false) => {
                let front =
                    Rect::from_min_max(square.min + vec2(0., 3.), square.max - vec2(3., 0.));
                painter.rect_stroke(front, 1., stroke, egui::StrokeKind::Middle);
                painter.add(egui::Shape::line(
                    vec![
                        front.left_top() + vec2(3., 0.),
                        square.left_top() + vec2(3., 0.),
                        square.right_top(),
                        square.right_bottom() - vec2(0., 3.),
                        front.right_bottom() - vec2(0., 3.),
                    ],
                    stroke,
                ));
            }
            _ => {
                painter.line_segment([square.left_top(), square.right_bottom()], stroke);
                painter.line_segment([square.right_top(), square.left_bottom()], stroke);
            }
        }
        if response.on_hover_text(name).clicked() {
            ui.ctx().send_viewport_cmd(command);
        }
    }
}

pub(super) fn window_edges(ctx: &egui::Context) {
    if ctx.input(|i| i.viewport().fullscreen == Some(true)) {
        return;
    }
    let screen = ctx.screen_rect();
    let ui = Ui::new(
        ctx.clone(),
        egui::Id::new("desktop-edges"),
        egui::UiBuilder::new()
            .max_rect(screen)
            .layer_id(egui::LayerId::background()),
    );
    let can_resize = !maximized(ctx);
    let edge = if can_resize { 5. } else { 0. };
    let corner = if can_resize { 10. } else { 0. };
    // The strip above search also works when the header is crowded.
    drag_area(
        &ui,
        Rect::from_min_max(
            screen.min + vec2(corner, edge),
            screen.right_top() + vec2(-corner, 11.),
        ),
    );
    if !can_resize {
        return;
    }
    let left = screen.left();
    let top = screen.top();
    let right = screen.right();
    let bottom = screen.bottom();
    // Disjoint hit regions keep edge gestures from winning at the corners.
    let grip = |direction: ResizeDirection, cursor, min, max| {
        let response = ui
            .interact(
                Rect::from_min_max(min, max),
                ui.id().with(direction as u8),
                Sense::drag(),
            )
            .on_hover_cursor(cursor);
        if response.drag_started_by(PointerButton::Primary) {
            ctx.send_viewport_cmd(ViewportCommand::BeginResize(direction));
        }
    };
    use ResizeDirection::*;
    grip(
        North,
        CursorIcon::ResizeVertical,
        pos2(left + corner, top),
        pos2(right - corner, top + edge),
    );
    grip(
        South,
        CursorIcon::ResizeVertical,
        pos2(left + corner, bottom - edge),
        pos2(right - corner, bottom),
    );
    grip(
        West,
        CursorIcon::ResizeHorizontal,
        pos2(left, top + corner),
        pos2(left + edge, bottom - corner),
    );
    grip(
        East,
        CursorIcon::ResizeHorizontal,
        pos2(right - edge, top + corner),
        pos2(right, bottom - corner),
    );
    grip(
        NorthWest,
        CursorIcon::ResizeNwSe,
        screen.min,
        screen.min + Vec2::splat(corner),
    );
    grip(
        NorthEast,
        CursorIcon::ResizeNeSw,
        pos2(right - corner, top),
        pos2(right, top + corner),
    );
    grip(
        SouthWest,
        CursorIcon::ResizeNeSw,
        pos2(left, bottom - corner),
        pos2(left + corner, bottom),
    );
    grip(
        SouthEast,
        CursorIcon::ResizeNwSe,
        screen.max - Vec2::splat(corner),
        screen.max,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Pos2};

    fn pointer(pos: Pos2, pressed: bool) -> Event {
        Event::PointerButton {
            pos,
            pressed,
            button: PointerButton::Primary,
            modifiers: Default::default(),
        }
    }

    fn frame(
        app: &mut App,
        ctx: &egui::Context,
        zoomed: bool,
        events: Vec<Event>,
    ) -> Vec<ViewportCommand> {
        let mut input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1040., 640.))),
            events,
            ..Default::default()
        };
        input
            .viewports
            .get_mut(&egui::ViewportId::ROOT)
            .unwrap()
            .maximized = Some(zoomed);
        let output = ctx.run(input, |ctx| app.interface(ctx));
        output.viewport_output[&egui::ViewportId::ROOT]
            .commands
            .clone()
    }

    #[test]
    fn desktop_buttons_and_drag_work_in_both_themes() {
        for glass in [false, true] {
            let ctx = egui::Context::default();
            let mut app = App::from_library(
                Library {
                    liquid_glass: glass,
                    offline: true,
                    discord: false,
                    ..Default::default()
                },
                false,
                String::new(),
            );
            app.theme(&ctx);
            app.page = Page::Home;
            frame(&mut app, &ctx, false, vec![]);
            for (x, zoomed, expected) in [
                (921., false, ViewportCommand::Minimized(true)),
                (961., false, ViewportCommand::Maximized(true)),
                (961., true, ViewportCommand::Maximized(false)),
                (1001., false, ViewportCommand::Close),
            ] {
                let at = pos2(x, 30.);
                frame(
                    &mut app,
                    &ctx,
                    zoomed,
                    vec![Event::PointerMoved(at), pointer(at, true)],
                );
                let commands = frame(&mut app, &ctx, zoomed, vec![pointer(at, false)]);
                assert!(
                    commands.contains(&expected),
                    "{expected:?} at {at:?}: {commands:?}"
                );
            }
            let at = pos2(811., 30.);
            frame(
                &mut app,
                &ctx,
                false,
                vec![Event::PointerMoved(at), pointer(at, true)],
            );
            let moved = at + vec2(18., 0.);
            let commands = frame(&mut app, &ctx, false, vec![Event::PointerMoved(moved)]);
            assert!(commands.contains(&ViewportCommand::StartDrag));
            frame(&mut app, &ctx, false, vec![pointer(moved, false)]);

            for (at, direction) in [
                (pos2(2., 220.), ResizeDirection::West),
                (pos2(1038., 320.), ResizeDirection::East),
                (pos2(520., 638.), ResizeDirection::South),
                (pos2(2., 638.), ResizeDirection::SouthWest),
                (pos2(2., 2.), ResizeDirection::NorthWest),
                (pos2(1038., 2.), ResizeDirection::NorthEast),
                (pos2(1038., 638.), ResizeDirection::SouthEast),
                (pos2(520., 1.), ResizeDirection::North),
            ] {
                let commands = frame(
                    &mut app,
                    &ctx,
                    false,
                    vec![Event::PointerMoved(at), pointer(at, true)],
                );
                assert!(
                    commands.contains(&ViewportCommand::BeginResize(direction)),
                    "{at:?}: {commands:?}"
                );
                frame(&mut app, &ctx, false, vec![pointer(at, false)]);
            }
            // Start with a fresh click history after the rapid resize gestures.
            let ctx = egui::Context::default();
            app.theme(&ctx);
            frame(&mut app, &ctx, false, vec![]);
            let at = pos2(773., 30.);
            let mut click_gap = || {
                frame(
                    &mut app,
                    &ctx,
                    false,
                    vec![Event::PointerMoved(at), pointer(at, true)],
                );
                frame(&mut app, &ctx, false, vec![pointer(at, false)])
            };
            assert!(!click_gap().contains(&ViewportCommand::Maximized(true)));
            assert!(click_gap().contains(&ViewportCommand::Maximized(true)));

            app.page = Page::NowPlaying;
            app.show_queue = true;
            let at = pos2(1012., 29.);
            frame(&mut app, &ctx, false, vec![]);
            frame(
                &mut app,
                &ctx,
                false,
                vec![Event::PointerMoved(at), pointer(at, true)],
            );
            let commands = frame(&mut app, &ctx, false, vec![pointer(at, false)]);
            assert!(commands.contains(&ViewportCommand::Close));
        }
    }
}
