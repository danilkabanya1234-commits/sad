//! Application state: pill ↔ expanded panel, window position, cached sensor data.

use crate::metrics::Metrics;

use eframe::egui;

/// Collapsed pill size in logical points: clock + battery.
pub const PILL_SIZE: [f32; 2] = [220.0, 44.0];
/// Expanded panel size: date, battery bar, volume slider.
pub const PANEL_SIZE: [f32; 2] = [360.0, 140.0];

#[derive(Debug)]
pub struct IslandApp {
    /// true = expanded panel, false = collapsed pill.
    pub expanded: bool,
    /// Current window outer position (top-left), once it has been placed.
    pub pos: Option<egui::Pos2>,
    /// Set on first frame, when the monitor size becomes known.
    pub placed: bool,
    /// Accumulated drag distance in points; a release under `CLICK_DRAG_TOLERANCE`
    /// counts as a click, not a drag.
    pub drag_accum: f32,
    pub dragging: bool,
    pub metrics: Metrics,
}

impl Default for IslandApp {
    fn default() -> Self {
        Self {
            expanded: false,
            pos: None,
            placed: false,
            drag_accum: 0.0,
            dragging: false,
            metrics: Metrics::new(),
        }
    }
}

/// A release below this drag distance is a click (toggle), above it — a drag.
pub const CLICK_DRAG_TOLERANCE: f32 = 6.0;

impl IslandApp {
    /// Toggle collapsed/expanded. Keeps the window visually centered:
    /// the wider state grows symmetrically around the pill's center.
    pub fn toggle(&mut self) {
        let (old_w, new_w) = if self.expanded {
            (PANEL_SIZE[0], PILL_SIZE[0])
        } else {
            (PILL_SIZE[0], PANEL_SIZE[0])
        };
        self.expanded = !self.expanded;
        if let Some(pos) = &mut self.pos {
            pos.x += (old_w - new_w) / 2.0;
        }
    }

    pub fn size(&self) -> egui::Vec2 {
        let [w, h] = if self.expanded { PANEL_SIZE } else { PILL_SIZE };
        egui::Vec2::new(w, h)
    }

    /// First frame: position the pill at the top center of the primary monitor.
    pub fn place_if_needed(&mut self, ctx: &egui::Context) {
        if self.placed {
            return;
        }
        let monitor = ctx
            .input(|i| i.viewport().monitor_size)
            .unwrap_or(egui::Vec2::new(1920.0, 1080.0));
        self.pos = Some(egui::Pos2::new((monitor.x - PILL_SIZE[0]) / 2.0, 40.0));
        self.placed = true;
        ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(self.pos.unwrap()));
    }

    /// Refresh sensor data; called at most once per repaint (~1 s).
    pub fn refresh_metrics(&mut self) {
        self.metrics.refresh();
    }
}

impl eframe::App for IslandApp {
    // Called before each UI pass (and while hidden, on repaint wake):
    // the place for viewport commands and sensor refresh.
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.place_if_needed(ctx);
        self.refresh_metrics();

        // Keep the viewport size in sync with the current state.
        let size = self.size();
        let matches = ctx
            .input(|i| i.viewport().outer_rect)
            .map(|r| (r.width() - size.x).abs() < 0.5 && (r.height() - size.y).abs() < 0.5)
            .unwrap_or(false);
        if !matches {
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(size));
        }

        // Clock/sensor refresh cadence.
        ctx.request_repaint_after(std::time::Duration::from_secs(1));
    }

    // The provided Ui has no margin and no background: paint the pill directly.
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        crate::ui::draw(self, ui);
    }

    // Fully transparent clear so nothing shows outside the rounded shape.
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 0.0]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn state_toggle() {
        let mut app = IslandApp::default();
        assert!(!app.expanded, "starts collapsed");
        app.toggle();
        assert!(app.expanded, "first click expands");
        app.toggle();
        assert!(!app.expanded, "second click collapses");
        app.toggle();
        assert!(app.expanded);
    }

    #[test]
    fn toggle_keeps_center() {
        let mut app = IslandApp {
            pos: Some(egui::Pos2::new(100.0, 40.0)),
            ..Default::default()
        };
        app.toggle(); // pill (220) -> panel (360): shift left by half the delta
        let pos = app.pos.unwrap();
        assert!((pos.x - (100.0 - 70.0)).abs() < 1e-3);
        assert!((pos.y - 40.0).abs() < 1e-3);
        app.toggle(); // and back
        assert!((app.pos.unwrap().x - 100.0).abs() < 1e-3);
    }

    #[test]
    fn size_follows_state() {
        let mut app = IslandApp::default();
        assert_eq!(app.size(), egui::Vec2::new(220.0, 44.0));
        app.toggle();
        assert_eq!(app.size(), egui::Vec2::new(360.0, 140.0));
    }
}
