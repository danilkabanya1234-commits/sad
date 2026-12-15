//! Mapping tablet view coordinates onto the Windows virtual desktop.
//!
//! The tablet normalizes stylus position into 0..=65535 over its view; the PC
//! maps that onto the entire virtual desktop (all monitors), the same space
//! SendInput/Synthetic Pointer absolute coordinates live in.

/// Virtual-desktop geometry in pixels: origin can be negative when a monitor
/// sits left of / above the primary one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DesktopLayout {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl DesktopLayout {
    pub fn single_monitor(width: i32, height: i32) -> Self {
        Self {
            x: 0,
            y: 0,
            width,
            height,
        }
    }
}

/// Map a normalized tablet coordinate (0..=65535) onto one axis of the
/// virtual desktop, in absolute pixel coordinates.
///
/// Endpoints are exact: 0 → left/top edge, 65535 → right/bottom edge of the
/// desktop rectangle, so the tablet corners hit the desktop corners.
pub fn normalized_to_desktop(normalized: u16, origin: i32, span: i32) -> i32 {
    if span <= 0 {
        return origin;
    }
    // Map 0..=65535 onto the pixel range origin..=origin+span-1, endpoints
    // exact: the tablet corners land on the desktop corners.
    origin + ((i64::from(normalized) * i64::from(span - 1)) / 65_535) as i32
}

/// Map a [`PenEvent`](crate::protocol::PenEvent) position onto virtual-desktop
/// pixel coordinates.
pub fn pen_position(ev: &crate::protocol::PenEvent, layout: &DesktopLayout) -> (i32, i32) {
    (
        normalized_to_desktop(ev.x, layout.x, layout.width),
        normalized_to_desktop(ev.y, layout.y, layout.height),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::PenEvent;

    fn ev(x: u16, y: u16) -> PenEvent {
        PenEvent {
            x,
            y,
            pressure: 0,
            tilt_x: 0,
            tilt_y: 0,
            flags: 0,
        }
    }

    #[test]
    fn corners_hit_desktop_corners_single_monitor() {
        let layout = DesktopLayout::single_monitor(1920, 1080);
        assert_eq!(pen_position(&ev(0, 0), &layout), (0, 0));
        assert_eq!(pen_position(&ev(65_535, 65_535), &layout), (1919, 1079));
    }

    #[test]
    fn corners_hit_desktop_corners_negative_origin() {
        // Secondary monitor left of / above the primary: origin is negative.
        let layout = DesktopLayout {
            x: -1920,
            y: -1080,
            width: 3840,
            height: 2160,
        };
        assert_eq!(pen_position(&ev(0, 0), &layout), (-1920, -1080));
        assert_eq!(
            pen_position(&ev(65_535, 65_535), &layout),
            (-1920 + 3839, -1080 + 2159)
        );
    }

    #[test]
    fn all_four_corners_map_exactly() {
        let layout = DesktopLayout::single_monitor(2560, 1440);
        assert_eq!(pen_position(&ev(0, 0), &layout), (0, 0));
        assert_eq!(pen_position(&ev(65_535, 0), &layout), (2559, 0));
        assert_eq!(pen_position(&ev(0, 65_535), &layout), (0, 1439));
        assert_eq!(pen_position(&ev(65_535, 65_535), &layout), (2559, 1439));
    }

    #[test]
    fn midpoint_is_close_to_center() {
        let layout = DesktopLayout::single_monitor(1920, 1080);
        let (x, y) = pen_position(&ev(32_768, 32_768), &layout);
        assert!((x - 960).abs() <= 1, "x = {x}");
        assert!((y - 540).abs() <= 1, "y = {y}");
    }

    #[test]
    fn monotonic_mapping() {
        let mut last = -1;
        for n in 0..=u16::MAX {
            let x = normalized_to_desktop(n, 0, 1920);
            assert!(x >= last, "x must be non-decreasing, broke at {n}");
            last = x;
        }
    }

    /// Pressure passes through 0..=1024 unchanged end to end: the protocol
    /// field is the digitizer value and must not be rescaled anywhere on the
    /// PC side.
    #[test]
    fn pressure_passes_through_without_rescaling() {
        let _layout = DesktopLayout::single_monitor(1920, 1080);
        for pressure in [0u16, 1, 511, 512, 1023, 1024] {
            let e = PenEvent {
                x: 100,
                y: 100,
                pressure,
                tilt_x: 0,
                tilt_y: 0,
                flags: crate::protocol::PEN_FLAG_CONTACT,
            };
            match crate::protocol::Packet::decode(&crate::protocol::Packet::Pen(e).encode())
                .expect("decode")
            {
                crate::protocol::Packet::Pen(decoded) => {
                    assert_eq!(
                        decoded.pressure, pressure,
                        "pressure {pressure} changed in transit"
                    );
                }
                other => panic!("expected Pen, got {other:?}"),
            }
        }
    }
}
