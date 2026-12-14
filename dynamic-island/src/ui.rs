//! Drawing and input: the rounded dark shape, pill and expanded panel content.

use eframe::egui;

use crate::app::{IslandApp, CLICK_DRAG_TOLERANCE};
use crate::metrics::{format_date, format_percent, format_time};

// Color32 constructors are not const fn — build the palette in functions.
fn bg() -> egui::Color32 {
    egui::Color32::from_rgba_unmultiplied(20, 20, 20, 235)
}
fn text_color() -> egui::Color32 {
    egui::Color32::from_rgb(245, 245, 245)
}
fn muted() -> egui::Color32 {
    egui::Color32::from_rgb(165, 165, 165)
}
fn accent() -> egui::Color32 {
    egui::Color32::from_rgb(90, 200, 250)
}

pub fn draw(app: &mut IslandApp, ui: &mut egui::Ui) {
    let rect = ui.max_rect();
    let response = ui.allocate_response(rect.size(), egui::Sense::click_and_drag());
    handle_input(app, ui.ctx(), &response);

    let radius = if app.expanded { 18.0 } else { 22.0 };
    ui.painter()
        .rect_filled(rect, egui::CornerRadius::same(radius as u8), bg());

    if app.expanded {
        draw_panel(app, ui, rect);
    } else {
        draw_pill(app, ui, rect);
    }
}

fn handle_input(app: &mut IslandApp, ctx: &egui::Context, response: &egui::Response) {
    if response.dragged() {
        let delta = response.drag_delta();
        app.drag_accum += delta.length();
        if app.drag_accum > CLICK_DRAG_TOLERANCE {
            app.dragging = true;
            if let Some(pos) = &mut app.pos {
                *pos += delta;
                ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(*pos));
            }
        }
    }
    if response.drag_stopped() {
        app.drag_accum = 0.0;
        app.dragging = false;
    }
    // A click (press+release without a real drag) toggles the panel.
    if response.clicked() {
        app.toggle();
    }
}

fn draw_pill(app: &IslandApp, ui: &mut egui::Ui, rect: egui::Rect) {
    let painter = ui.painter();
    painter.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        format_time(&app.metrics.now),
        egui::FontId::proportional(18.0),
        text_color(),
    );
    painter.text(
        egui::Pos2::new(rect.right() - 16.0, rect.center().y),
        egui::Align2::RIGHT_CENTER,
        format_percent(app.metrics.battery),
        egui::FontId::proportional(13.0),
        muted(),
    );
}

fn draw_panel(app: &mut IslandApp, ui: &mut egui::Ui, rect: egui::Rect) {
    let painter = ui.painter();

    // Date, centered at the top of the panel.
    painter.text(
        egui::Pos2::new(rect.center().x, rect.top() + 26.0),
        egui::Align2::CENTER_CENTER,
        format_date(&app.metrics.now),
        egui::FontId::proportional(15.0),
        text_color(),
    );

    // Battery: label + percent + progress bar.
    let row_y = rect.top() + 66.0;
    painter.text(
        egui::Pos2::new(rect.left() + 20.0, row_y),
        egui::Align2::LEFT_CENTER,
        "Battery",
        egui::FontId::proportional(12.0),
        muted(),
    );
    painter.text(
        egui::Pos2::new(rect.right() - 20.0, row_y),
        egui::Align2::RIGHT_CENTER,
        format_percent(app.metrics.battery),
        egui::FontId::proportional(12.0),
        text_color(),
    );
    let bar = egui::Rect::from_min_max(
        egui::Pos2::new(rect.left() + 90.0, row_y - 5.0),
        egui::Pos2::new(rect.right() - 60.0, row_y + 5.0),
    );
    painter.rect_filled(
        bar,
        egui::CornerRadius::same(5),
        egui::Color32::from_rgb(60, 60, 60),
    );
    if let Some(b) = app.metrics.battery {
        let fill_w = bar.width() * b.clamp(0.0, 1.0);
        if fill_w > 0.0 {
            painter.rect_filled(
                egui::Rect::from_min_max(bar.min, egui::Pos2::new(bar.min.x + fill_w, bar.max.y)),
                egui::CornerRadius::same(5),
                accent(),
            );
        }
    }

    // Volume: label + slider (or a dash when the endpoint is unavailable).
    let vol_y = rect.top() + 106.0;
    painter.text(
        egui::Pos2::new(rect.left() + 20.0, vol_y),
        egui::Align2::LEFT_CENTER,
        "Volume",
        egui::FontId::proportional(12.0),
        muted(),
    );
    match app.metrics.volume {
        Some(mut value) => {
            let slider_rect = egui::Rect::from_min_max(
                egui::Pos2::new(rect.left() + 90.0, vol_y - 10.0),
                egui::Pos2::new(rect.right() - 20.0, vol_y + 10.0),
            );
            let slider = egui::Slider::new(&mut value, 0.0..=1.0)
                .show_value(false)
                .handle_shape(egui::style::HandleShape::Circle);
            let response = ui
                .new_child(egui::UiBuilder::new().max_rect(slider_rect))
                .add(slider);
            if response.changed() {
                app.metrics.set_volume(value);
            }
        }
        None => {
            painter.text(
                egui::Pos2::new(rect.left() + 90.0, vol_y),
                egui::Align2::LEFT_CENTER,
                "—",
                egui::FontId::proportional(12.0),
                muted(),
            );
        }
    }
}
