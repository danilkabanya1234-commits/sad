# Dynamic Island

A floating dark pill overlay for Windows, in the style of the iPhone Dynamic Island: a clock on the desktop, expandable into a panel with date, battery charge and volume.

## Build

```bash
rustup target add x86_64-pc-windows-gnu   # one-time
cargo build --release --target x86_64-pc-windows-gnu
```

The build needs `mingw-w64` (provides `x86_64-w64-mingw32-gcc`; see `.cargo/config.toml`). The result is a self-contained `target/x86_64-pc-windows-gnu/release/dynamic-island.exe` — no installation, no extra DLLs (static CRT).

## Behaviour

- Starts collapsed: a ~220x44 pill with the clock and battery, top center of the primary monitor, always on top.
- Click: expands to a ~360x140 panel (date, battery bar, volume slider). A second click collapses it.
- Drag: move the pill anywhere; drag works in both states.
- Unavailable sensors (battery/volume) render as "—" instead of failing.

Stack: Rust, eframe/egui with the glow backend. Volume uses the WASAPI endpoint (`IAudioEndpointVolume`); battery uses `starship-battery` (the `sysinfo` crate no longer ships a battery module).
