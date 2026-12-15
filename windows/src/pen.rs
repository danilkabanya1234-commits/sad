//! Pen injection: pure event→injection-parameter mapping plus the injector
//! abstraction.
//!
//! The Windows API calls live in `pen_windows.rs`; this module holds the
//! cross-platform, unit-testable logic: what position/pressure/tilt/flags a
//! [`PenEvent`] becomes, and which injector mode is active. The mouse
//! fallback is an explicit, user-visible mode (spec: not a silent
//! degradation) — it carries no pressure and the UI labels it.

use crate::coords::{pen_position, DesktopLayout};
use crate::protocol::{PenEvent, PEN_FLAG_CONTACT};

/// Injection parameters for one stylus sample.
///
/// `x`/`y` are absolute virtual-desktop pixels; `pressure` is the raw
/// 0..=1024 digitizer value passed through untouched (spec: no rescaling);
/// tilts are the protocol i8 values widened.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Injection {
    pub x: i32,
    pub y: i32,
    pub pressure: u16,
    pub tilt_x: i8,
    pub tilt_y: i8,
    /// Pen tip touching the screen.
    pub contact: bool,
    /// Barrel button held.
    pub button: bool,
    /// Eraser end of the stylus.
    pub eraser: bool,
}

/// Compute injection parameters for one PEN packet on the given layout.
pub fn plan_injection(ev: &PenEvent, layout: &DesktopLayout) -> Injection {
    let (x, y) = pen_position(ev, layout);
    Injection {
        x,
        y,
        pressure: ev.pressure,
        tilt_x: ev.tilt_x,
        tilt_y: ev.tilt_y,
        contact: ev.flags & PEN_FLAG_CONTACT != 0,
        button: ev.is_button(),
        eraser: ev.is_eraser(),
    }
}

/// Which input path is actually active — surfaced in the tray UI verbatim.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PenMode {
    /// Synthetic Pointer API (PT_PEN): full pressure, tilt, buttons.
    SyntheticPen,
    /// SendInput mouse fallback: position only, no pressure. The UI must
    /// state this explicitly — spec forbids silent degradation.
    MouseFallback,
}

impl PenMode {
    pub fn label(self) -> &'static str {
        match self {
            PenMode::SyntheticPen => "перо: Synthetic Pointer (давление и наклон работают)",
            PenMode::MouseFallback => {
                "РЕЖИМ МЫШИ: давление и наклон недоступны (Synthetic Pointer API недоступен)"
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::{PEN_FLAG_BUTTON, PEN_FLAG_CONTACT, PEN_FLAG_ERASER};

    fn layout() -> DesktopLayout {
        DesktopLayout::single_monitor(1920, 1080)
    }

    #[test]
    fn corners_map_to_injection_corners() {
        let l = layout();
        let a = plan_injection(
            &PenEvent {
                x: 0,
                y: 0,
                pressure: 10,
                tilt_x: 0,
                tilt_y: 0,
                flags: PEN_FLAG_CONTACT,
            },
            &l,
        );
        assert_eq!((a.x, a.y), (0, 0));
        assert!(a.contact);

        let b = plan_injection(
            &PenEvent {
                x: 65_535,
                y: 65_535,
                pressure: 1024,
                tilt_x: 0,
                tilt_y: 0,
                flags: PEN_FLAG_CONTACT,
            },
            &l,
        );
        assert_eq!((b.x, b.y), (1919, 1079));
    }

    #[test]
    fn pressure_is_never_rescaled() {
        let l = layout();
        for pressure in [0u16, 1, 257, 512, 1023, 1024] {
            let inj = plan_injection(
                &PenEvent {
                    x: 0,
                    y: 0,
                    pressure,
                    tilt_x: 0,
                    tilt_y: 0,
                    flags: PEN_FLAG_CONTACT,
                },
                &l,
            );
            assert_eq!(inj.pressure, pressure);
        }
    }

    #[test]
    fn flags_decode_into_booleans() {
        let l = layout();
        let inj = plan_injection(
            &PenEvent {
                x: 1,
                y: 1,
                pressure: 5,
                tilt_x: -42,
                tilt_y: 42,
                flags: PEN_FLAG_CONTACT | PEN_FLAG_BUTTON | PEN_FLAG_ERASER,
            },
            &l,
        );
        assert!(inj.contact && inj.button && inj.eraser);
        assert_eq!(inj.tilt_x, -42);
        assert_eq!(inj.tilt_y, 42);

        let no_flags = plan_injection(
            &PenEvent {
                x: 1,
                y: 1,
                pressure: 5,
                tilt_x: 0,
                tilt_y: 0,
                flags: 0,
            },
            &l,
        );
        assert!(!no_flags.contact && !no_flags.button && !no_flags.eraser);
    }

    #[test]
    fn mouse_fallback_mode_is_labeled_explicitly() {
        // The label must warn, per spec: explicit, not silent.
        assert!(PenMode::MouseFallback.label().contains("РЕЖИМ МЫШИ"));
        assert!(PenMode::MouseFallback.label().contains("давление"));
        assert!(PenMode::SyntheticPen.label().contains("давление"));
    }
}
