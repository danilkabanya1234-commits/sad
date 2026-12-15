//! Lenovo Tab Screen library — protocol codec, coordinate mapping, session
//! logic, pen-event planning, discovery and tray text.
//!
//! Split from the binary so that items used only by tests (on the host) or
//! only by the Windows binary stay public API and are not flagged dead.

pub mod coords;
pub mod discovery;
pub mod pen;
pub mod protocol;
pub mod transport;
pub mod tray;

#[cfg(windows)]
pub mod capture;
#[cfg(windows)]
pub mod encoder;
#[cfg(windows)]
pub mod pen_windows;
#[cfg(windows)]
pub mod tray_windows;
