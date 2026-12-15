//! Windows-side injectors: Synthetic Pointer (primary) and SendInput mouse
//! (explicit fallback).
//!
//! Both implement [`PenInjector`], so the session loop is mode-agnostic and
//! the active mode is reported to the tray UI. The fallback is never silent:
//! it is chosen only when `CreateSyntheticPointerDevice` fails, and the UI
//! labels it (see [`crate::pen::PenMode`]).

#![cfg(windows)]

use windows::Win32::Foundation::{GetLastError, POINT};
use windows::Win32::UI::Controls::{
    CreateSyntheticPointerDevice, HSYNTHETICPOINTERDEVICE, POINTER_FEEDBACK_DEFAULT,
    POINTER_TYPE_INFO,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_MOUSE, MOUSEEVENTF_ABSOLUTE, MOUSEEVENTF_LEFTDOWN,
    MOUSEEVENTF_LEFTUP, MOUSEINPUT,
};
use windows::Win32::UI::Input::Pointer::{
    InjectSyntheticPointerInput, POINTER_FLAG_DOWN, POINTER_FLAG_INCONTACT, POINTER_FLAG_UP,
    POINTER_INFO, POINTER_PEN_INFO,
};
use windows::Win32::UI::WindowsAndMessaging::{
    PEN_FLAG_BARREL, PEN_FLAG_ERASER, PEN_MASK_PRESSURE, PEN_MASK_TILT_X, PEN_MASK_TILT_Y, PT_PEN,
};

use crate::pen::{Injection, PenMode};

/// Behaviour of one injection backend.
pub trait PenInjector {
    fn mode(&self) -> PenMode;
    /// Apply one sample. Errors are reported, never swallowed.
    fn inject(&mut self, inj: &Injection) -> Result<(), windows::core::Error>;
}

/// Primary path: Synthetic Pointer API (PT_PEN), Windows 10 1809+.
///
/// Injection runs in absolute virtual-desktop space: Windows pointer
/// injection works in desktop pixels through `ptPixelLocation`, so the
/// coordinate mapping in [`crate::coords`] is the single source of truth —
/// tablet 0,0/65535,65535 land exactly on the desktop corners.
pub struct SyntheticPenInjector {
    device: HSYNTHETICPOINTERDEVICE,
    frame_id: u32,
    prev_contact: bool,
}

impl SyntheticPenInjector {
    pub fn new() -> Result<Self, windows::core::Error> {
        // SAFETY: plain syscall with a fixed pointer type; returns a handle
        // we own and never close while the injector lives.
        let device = unsafe {
            CreateSyntheticPointerDevice(
                PT_PEN,
                1, // one concurrent pointer
                POINTER_FEEDBACK_DEFAULT,
            )
        }?;
        Ok(Self {
            device,
            frame_id: 0,
            prev_contact: false,
        })
    }
}

impl PenInjector for SyntheticPenInjector {
    fn mode(&self) -> PenMode {
        PenMode::SyntheticPen
    }

    fn inject(&mut self, inj: &Injection) -> Result<(), windows::core::Error> {
        // One pointer frame per call: DOWN on contact-start, INCONTACT while
        // the tip stays down, UP on lift-off.
        let prev_contact = self.prev_contact;
        let pointer_flags = if inj.contact && !prev_contact {
            POINTER_FLAG_DOWN | POINTER_FLAG_INCONTACT
        } else if inj.contact {
            POINTER_FLAG_INCONTACT
        } else {
            POINTER_FLAG_UP
        };
        self.prev_contact = inj.contact;
        self.frame_id = self.frame_id.wrapping_add(1);

        let pen_flags = if inj.eraser { PEN_FLAG_ERASER } else { 0 }
            | if inj.button { PEN_FLAG_BARREL } else { 0 };
        let pen_mask = PEN_MASK_PRESSURE | PEN_MASK_TILT_X | PEN_MASK_TILT_Y;

        let info = POINTER_PEN_INFO {
            pointerInfo: POINTER_INFO {
                pointerType: PT_PEN,
                pointerId: 1,
                frameId: self.frame_id,
                pointerFlags: pointer_flags,
                ptPixelLocation: POINT { x: inj.x, y: inj.y },
                ..Default::default()
            },
            penFlags: pen_flags,
            penMask: pen_mask,
            pressure: u32::from(inj.pressure),
            tiltX: i32::from(inj.tilt_x),
            tiltY: i32::from(inj.tilt_y),
            rotation: 0,
        };

        let frame = POINTER_TYPE_INFO {
            r#type: PT_PEN,
            Anonymous: windows::Win32::UI::Controls::POINTER_TYPE_INFO_0 { penInfo: info },
        };
        // SAFETY: valid device handle and a properly initialized frame.
        unsafe {
            InjectSyntheticPointerInput(self.device, &[frame])?;
        }
        Ok(())
    }
}

// Keep GetLastError referenced: it is the canonical way to inspect a failed
// injection when debugging; windows::core::Error::from_win32 already embeds
// it for the Result path.
#[allow(dead_code)]
fn last_error_context() -> u32 {
    unsafe { GetLastError() }.0
}

/// Explicit fallback: SendInput mouse, no pressure. Chosen only when the
/// Synthetic Pointer device cannot be created, and labeled in the UI.
pub struct MouseFallbackInjector {
    prev_down: bool,
}

impl Default for MouseFallbackInjector {
    fn default() -> Self {
        Self { prev_down: false }
    }
}

impl PenInjector for MouseFallbackInjector {
    fn mode(&self) -> PenMode {
        PenMode::MouseFallback
    }

    fn inject(&mut self, inj: &Injection) -> Result<(), windows::core::Error> {
        // Absolute desktop pixels; the fallback carries no pressure — the
        // tray labels this mode explicitly.
        let down = inj.contact;
        let mut flags = MOUSEEVENTF_ABSOLUTE;
        if down && !self.prev_down {
            flags |= MOUSEEVENTF_LEFTDOWN;
        } else if !down && self.prev_down {
            flags |= MOUSEEVENTF_LEFTUP;
        }
        self.prev_down = down;

        let input = INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT {
                    dx: inj.x,
                    dy: inj.y,
                    mouseData: 0,
                    dwFlags: flags,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        };
        // SAFETY: a single well-formed INPUT struct.
        let sent = unsafe { SendInput(&[input], std::mem::size_of::<INPUT>() as i32) };
        if sent != 1 {
            return Err(windows::core::Error::from_win32());
        }
        Ok(())
    }
}

/// Create the best available injector; the mode is always reported so the
/// UI can label the fallback (never silent).
pub fn create_injector() -> (Box<dyn PenInjector>, PenMode) {
    match SyntheticPenInjector::new() {
        Ok(inj) => {
            let mode = inj.mode();
            (Box::new(inj), mode)
        }
        Err(e) => {
            eprintln!(
                "Synthetic Pointer API недоступен ({e}); переход в явный режим мыши без давления"
            );
            let inj = MouseFallbackInjector::default();
            let mode = inj.mode();
            (Box::new(inj), mode)
        }
    }
}
