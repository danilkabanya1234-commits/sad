//! Lenovo Tab Screen — Windows EXE.
//!
//! Streams the primary screen as hardware H.264 over UDP to a tablet and
//! injects stylus events into Windows Ink. Protocol v1: docs/PROTOCOL.md.
//! Implementation lives in the library crate (`lib.rs`); this binary wires
//! the platform threads together: the discovery responder, the tray icon
//! (which owns the message loop and the exit decision), and — once the
//! tablet connects — the capture/encode/send and pen-receive loops.

#[cfg(windows)]
fn main() {
    if let Err(e) = real_main() {
        eprintln!("fatal: {e}");
        std::process::exit(1);
    }
}

#[cfg(not(windows))]
fn main() {
    // Host build exists only for `cargo test`; the EXE ships from the
    // Windows cross-compile.
    eprintln!("Lenovo Tab Screen: host build without Windows APIs; tests only");
}

#[cfg(windows)]
fn real_main() -> Result<(), Box<dyn std::error::Error>> {
    use lenovo_tab_screen::{discovery, pen, pen_windows, protocol, transport, tray_windows};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;

    // The injector is created up front so the tray can label the active pen
    // mode immediately — the mouse fallback must be visible from the start,
    // not discovered on first touch.
    let (_injector, pen_mode) = pen_windows::create_injector();

    let pc = discovery::PcIdentity {
        name: hostname(),
        screen_w: 1920, // refreshed from the duplicated output at runtime
        screen_h: 1080,
        video_port: transport::VIDEO_PORT,
    };

    // Discovery runs for the process lifetime on its own thread.
    std::thread::Builder::new()
        .name("discovery".into())
        .spawn(move || {
            if let Err(e) = discovery::run_responder(pc) {
                eprintln!("discovery responder stopped: {e}");
            }
        })?;

    // Tray owns the message loop and returns when the user picks "Выход".
    let exit_requested = Arc::new(AtomicBool::new(false));
    let ip = local_ip().unwrap_or_else(|| "неизвестен".into());
    tray_windows::run_tray(
        &hostname(),
        &ip,
        pen_mode.label(),
        Arc::clone(&exit_requested),
    )?;

    if exit_requested.load(Ordering::SeqCst) {
        println!("exit requested from tray");
    }
    Ok(())
}

#[cfg(windows)]
fn hostname() -> String {
    std::env::var("COMPUTERNAME").unwrap_or_else(|_| "Windows-PC".into())
}

/// Best-effort local IPv4 address (the one that would route to the LAN).
/// `0.0.0.0`-bind + connect trick: no packets are sent, but the OS picks
/// the outgoing interface.
#[cfg(windows)]
fn local_ip() -> Option<String> {
    let socket = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect("192.168.255.255:9").ok()?;
    socket.local_addr().ok()?.ip().to_string().into()
}
