use eframe::egui;

const ROW_HEIGHT: f32 = 36.;
const HANDLE: f32 = 28.;
const BUTTON: f32 = 30.;
const GAP: f32 = 4.;

pub(super) fn rows<T>(
    ui: &mut egui::Ui,
    salt: &'static str,
    list: &mut [T],
    info: impl Fn(&mut T) -> (&str, &mut bool),
) {
    let count = list.len();
    if count == 0 {
        return;
    }
    let size = egui::vec2(ui.available_width(), ROW_HEIGHT * count as f32);
    let (area, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let mut movement = None;
    let accent = ui.visuals().selection.stroke.color;
    let divider = ui.visuals().text_color().gamma_multiply(0.12);
    for (index, item) in list.iter_mut().enumerate() {
        let top = area.top() + ROW_HEIGHT * index as f32;
        let row = egui::Rect::from_min_size(
            egui::pos2(area.left(), top),
            egui::vec2(area.width(), ROW_HEIGHT),
        );
        if index > 0 {
            ui.painter().hline(row.x_range(), top, (1., divider));
        }

        let grip = row.split_left_right_at_x(row.left() + HANDLE).0;
        let id = ui.make_persistent_id((salt, index));
        let drag = ui.interact(grip, id, egui::Sense::drag());
        let active = drag.dragged_by(egui::PointerButton::Primary);
        let dropped = drag.drag_stopped_by(egui::PointerButton::Primary);
        if active {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
            ui.painter()
                .rect_filled(row.shrink(1.), 6., accent.gamma_multiply(0.16));
        }
        if active || dropped {
            if let Some(pos) = drag
                .interact_pointer_pos()
                .filter(|p| area.contains(*p) && ui.clip_rect().contains(*p))
            {
                let target = (((pos.y - area.top()) / ROW_HEIGHT) as usize).min(count - 1);
                if target != index {
                    // Moving down inserts after the target, moving up inserts before it.
                    let edge = target + usize::from(target > index);
                    let y = area.top() + edge as f32 * ROW_HEIGHT;
                    ui.painter().hline(area.x_range(), y, (2., accent));
                    if dropped {
                        movement = Some((index, target));
                    }
                }
            }
        }
        let color = if drag.hovered() || active {
            accent
        } else {
            ui.visuals().weak_text_color()
        };
        for dx in [-2.5, 2.5] {
            for dy in [-5., 0., 5.] {
                ui.painter()
                    .circle_filled(grip.center() + egui::vec2(dx, dy), 1.5, color);
            }
        }
        if !active {
            drag.on_hover_cursor(egui::CursorIcon::Grab)
                .on_hover_text("Seret untuk mengubah urutan");
        }

        let (title, visible) = info(item);
        let mut controls = ui.new_child(
            egui::UiBuilder::new()
                .id_salt(id)
                .max_rect(egui::Rect::from_min_max(grip.right_top(), row.max))
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        controls.spacing_mut().button_padding = egui::vec2(4., 2.);
        controls.spacing_mut().item_spacing.x = GAP;
        controls.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
        let label_width = (controls.available_width() - 2. * (BUTTON + GAP)).max(0.);
        controls.allocate_ui(egui::vec2(label_width, ROW_HEIGHT), |ui| {
            ui.set_min_width(label_width);
            ui.checkbox(visible, title).on_hover_text(title);
        });
        let button = |arrow| egui::Button::new(arrow).min_size(egui::Vec2::splat(BUTTON));
        if controls
            .add_enabled(index > 0, button("↑"))
            .on_hover_text("Pindahkan ke atas")
            .clicked()
        {
            movement = Some((index, index - 1));
        }
        if controls
            .add_enabled(index + 1 < count, button("↓"))
            .on_hover_text("Pindahkan ke bawah")
            .clicked()
        {
            movement = Some((index, index + 1));
        }
    }
    if let Some((from, to)) = movement {
        if from < to {
            list[from..=to].rotate_left(1);
        } else {
            list[to..=from].rotate_right(1);
        }
        ui.ctx().request_repaint();
    }
}

#[test]
fn dragging_moves_the_whole_row_and_cancels_outside_the_list() {
    use egui::{Event, PointerButton, Pos2};

    let ctx = egui::Context::default();
    let mut items = [("A", false), ("B", true), ("C", true)];
    let mut frame = |events| {
        let mut start = Pos2::ZERO;
        let _ = ctx.run(
            egui::RawInput {
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    ui.set_width(420.);
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        start =
                            ui.next_widget_position() + egui::vec2(HANDLE / 2., ROW_HEIGHT / 2.);
                        rows(ui, "test", &mut items, |item| (item.0, &mut item.1));
                    });
                });
            },
        );
        (start, items)
    };
    let (first, initial) = frame(vec![]);
    let last = first + egui::vec2(0., 2. * ROW_HEIGHT);
    let mut drag = |from, to| {
        let button = |pos, pressed| Event::PointerButton {
            pos,
            pressed,
            button: PointerButton::Primary,
            modifiers: egui::Modifiers::NONE,
        };
        frame(vec![Event::PointerMoved(from), button(from, true)]);
        frame(vec![Event::PointerMoved(to)]);
        frame(vec![button(to, false)]).1
    };
    assert_eq!(drag(first, last), [initial[1], initial[2], initial[0]]);
    assert_eq!(drag(last, first), initial);
    assert_eq!(drag(first, last + egui::vec2(0., ROW_HEIGHT)), initial);
}
