//! Sensor data: clock, battery (sysinfo) and system volume (IAudioEndpointVolume on Windows).
//!
//! Sensor failures degrade to `None` and render as "—"; the app keeps running.

use chrono::{DateTime, Local};

#[derive(Debug)]
pub struct Metrics {
    pub now: DateTime<Local>,
    /// 0.0..=1.0, None when unavailable.
    pub battery: Option<f32>,
    /// 0.0..=1.0, None when unavailable or read-only.
    pub volume: Option<f32>,
}

impl Metrics {
    pub fn new() -> Self {
        Self {
            now: Local::now(),
            battery: None,
            volume: None,
        }
    }

    pub fn refresh(&mut self) {
        self.now = Local::now();
        self.battery = battery_level();
        self.volume = volume::get();
    }

    /// Apply a new system volume; the value stays as requested on failure.
    pub fn set_volume(&mut self, v: f32) {
        self.volume = volume::set(v.clamp(0.0, 1.0));
    }
}

pub fn battery_level() -> Option<f32> {
    let manager = starship_battery::Manager::new().ok()?;
    let battery = manager.batteries().ok()?.next()?.ok()?;
    let value = battery.state_of_charge().value; // fraction 0.0..=1.0
    value.is_finite().then(|| value.clamp(0.0, 1.0))
}

/// Date line for the expanded panel: "Monday, 14 December 2026".
pub fn format_date(d: &DateTime<Local>) -> String {
    d.format("%A, %d %B %Y").to_string()
}

/// Clock line for the pill: "09:07".
pub fn format_time(d: &DateTime<Local>) -> String {
    d.format("%H:%M").to_string()
}

/// Percentage with a "—" fallback for unavailable sensors.
pub fn format_percent(v: Option<f32>) -> String {
    match v {
        Some(x) if x.is_finite() => format!("{}%", (x.clamp(0.0, 1.0) * 100.0).round() as i32),
        _ => "—".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn at(y: i32, mo: u32, d: u32, h: u32, mi: u32) -> DateTime<Local> {
        Local.with_ymd_and_hms(y, mo, d, h, mi, 0).unwrap()
    }

    #[test]
    fn formats_date_and_time() {
        assert_eq!(
            format_date(&at(2026, 12, 14, 9, 7)),
            "Monday, 14 December 2026"
        );
        assert_eq!(format_time(&at(2026, 12, 14, 9, 7)), "09:07");
        assert_eq!(format_time(&at(2026, 1, 1, 23, 59)), "23:59");
    }

    #[test]
    fn formats_percent_with_fallback() {
        assert_eq!(format_percent(Some(0.0)), "0%");
        assert_eq!(format_percent(Some(0.678)), "68%");
        assert_eq!(format_percent(Some(1.0)), "100%");
        assert_eq!(format_percent(Some(1.25)), "100%", "clamped above 1.0");
        assert_eq!(format_percent(Some(-0.2)), "0%", "clamped below 0.0");
        assert_eq!(format_percent(Some(f32::NAN)), "—");
        assert_eq!(format_percent(None), "—");
    }
}

#[cfg(windows)]
pub mod volume {
    //! System volume through the WASAPI endpoint volume interface (COM).

    use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
    use windows::Win32::Media::Audio::{
        eConsole, eRender, IMMDeviceEnumerator, MMDeviceEnumerator,
    };
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED,
    };

    fn endpoint() -> windows::core::Result<IAudioEndpointVolume> {
        unsafe {
            // Ignore the result: another COM init mode on this thread is fine.
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let enumerator: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let device = enumerator.GetDefaultAudioEndpoint(eRender, eConsole)?;
            device.Activate(CLSCTX_ALL, None)
        }
    }

    pub fn get() -> Option<f32> {
        unsafe { endpoint().ok()?.GetMasterVolumeLevelScalar().ok() }
    }

    pub fn set(v: f32) -> Option<f32> {
        unsafe {
            let ep = endpoint().ok()?;
            ep.SetMasterVolumeLevelScalar(v, std::ptr::null_mut())
                .ok()?;
            Some(v)
        }
    }
}

#[cfg(not(windows))]
pub mod volume {
    //! Non-Windows hosts (tests, dev): volume is simply unavailable.

    pub fn get() -> Option<f32> {
        None
    }

    pub fn set(_v: f32) -> Option<f32> {
        None
    }
}
