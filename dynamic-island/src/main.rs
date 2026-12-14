//! Dynamic Island — a floating dark pill overlay with clock, battery and volume.
//!
//! Single always-on-top window; expanded state only changes its size and content.

mod app;
mod metrics;
mod ui;

use eframe::egui;

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_decorations(false) // no title bar, no frame
            .with_transparent(true) // nothing is drawn outside the rounded shape
            .with_always_on_top()
            .with_resizable(false)
            .with_inner_size(app::PILL_SIZE),
        ..Default::default()
    };

    eframe::run_native(
        "Dynamic Island",
        options,
        Box::new(|cc| {
            cc.egui_ctx.set_visuals(egui::Visuals::dark());
            Ok(Box::<app::IslandApp>::default())
        }),
    )
}
