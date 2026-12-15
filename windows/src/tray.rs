//! Tray UI: a single icon in the notification area with status, IP, and
//! exit. Spec: no settings screens. Windows-only; the state text lives in a
//! cross-platform helper so tests cover the wording.

/// Session status surfaced in the tray tooltip and menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayStatus {
    /// Started, no tablet connected yet.
    Waiting,
    /// A tablet is streaming.
    Connected,
}

/// Build the tray tooltip line shown to the user.
pub fn tooltip(status: TrayStatus, pc_name: &str, ip: &str, pen_mode_label: &str) -> String {
    let state = match status {
        TrayStatus::Waiting => "ожидание планшета",
        TrayStatus::Connected => "планшет подключён",
    };
    format!("{pc_name} · {state}\nIP: {ip}\n{pen_mode_label}")
}

/// Menu item labels. Exit is the only action besides status display.
pub const MENU_EXIT: &str = "Выход";

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pen::PenMode;

    #[test]
    fn tooltip_shows_status_states() {
        let t = tooltip(
            TrayStatus::Waiting,
            "DESKTOP-01",
            "192.168.1.10",
            PenMode::SyntheticPen.label(),
        );
        assert!(t.contains("ожидание планшета"));
        assert!(t.contains("192.168.1.10"));

        let t = tooltip(
            TrayStatus::Connected,
            "DESKTOP-01",
            "192.168.1.10",
            PenMode::MouseFallback.label(),
        );
        assert!(t.contains("планшет подключён"));
        // Fallback labeling is explicit, not silent.
        assert!(t.contains("РЕЖИМ МЫШИ"));
    }
}
