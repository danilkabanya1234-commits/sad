//! Screen capture via DXGI Desktop Duplication, targeting 60 FPS.
//!
//! Windows-only. The acquire step is separated from the loop so that the
//! device/duplication setup can fail with a typed error and so that the
//! frame pacing policy (drop stale frames, never queue latency) is explicit.

use std::time::{Duration, Instant};

use windows::core::{Error as WindowsError, Interface};
use windows::Win32::Foundation::HMODULE;
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D,
    D3D11_CREATE_DEVICE_SINGLETHREADED, D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, IDXGIOutput1, IDXGIOutputDuplication, IDXGIResource,
    DXGI_ERROR_ACCESS_LOST, DXGI_ERROR_WAIT_TIMEOUT, DXGI_OUTDUPL_FRAME_INFO,
};

/// Capture loop configuration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CaptureConfig {
    /// Longest blocking wait for a new desktop frame before giving the
    /// caller a turn (timeout returns `Ok(None)`).
    pub acquire_timeout: Duration,
}

impl Default for CaptureConfig {
    fn default() -> Self {
        // One frame interval at 60 FPS; AcquireNextFrame resolves earlier
        // when a new frame arrives.
        Self {
            acquire_timeout: Duration::from_millis(16),
        }
    }
}

/// One captured desktop frame. The texture stays valid until the next
/// acquire/release.
pub struct CapturedFrame {
    pub texture: ID3D11Texture2D,
    pub width: u32,
    pub height: u32,
    pub timestamp: Instant,
}

/// Errors from duplication setup and the acquire loop.
#[derive(Debug)]
pub enum CaptureError {
    /// Could not create the D3D11 device (no GPU, headless session, etc.).
    DeviceCreation(WindowsError),
    /// Could not duplicate the output (another app owns duplication,
    /// secure desktop, etc.).
    DuplicationCreation(WindowsError),
    /// Desktop switching / UAC prompt: the duplication must be recreated.
    AccessLost,
    /// AcquireNextFrame failed for another reason.
    Other(WindowsError),
}

/// Owns the D3D device and the duplication for one output.
pub struct ScreenCapture {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    duplication: IDXGIOutputDuplication,
    config: CaptureConfig,
}

impl ScreenCapture {
    /// Create a duplication session for output `output_index` (0 = primary).
    pub fn new(output_index: u32, config: CaptureConfig) -> Result<Self, CaptureError> {
        let device = create_d3d_device()?;
        let duplication = create_duplication(&device, output_index)?;
        // SAFETY: the immediate context is valid for the lifetime of `device`
        // and used from this single thread only.
        let context =
            unsafe { device.GetImmediateContext() }.map_err(CaptureError::DeviceCreation)?;
        Ok(Self {
            device,
            context,
            duplication,
            config,
        })
    }

    /// Block up to `acquire_timeout` for the next desktop frame.
    /// `Ok(None)` means "no new frame in time" — the loop should just wait
    /// again, not treat it as an error.
    pub fn acquire_next_frame(&mut self) -> Result<Option<CapturedFrame>, CaptureError> {
        let mut frame_info = DXGI_OUTDUPL_FRAME_INFO::default();
        let mut resource: Option<IDXGIResource> = None;
        let timeout_ms = self.config.acquire_timeout.as_millis().max(1) as u32;
        // SAFETY: out-params are valid; single-threaded use per device.
        let result = unsafe {
            self.duplication
                .AcquireNextFrame(timeout_ms, &mut frame_info, &mut resource)
        };
        let resource = match result {
            // A present without an image update (mouse-only) is not a frame.
            Ok(()) => resource.ok_or(CaptureError::AccessLost)?,
            Err(e) if e.code() == DXGI_ERROR_WAIT_TIMEOUT => return Ok(None),
            Err(e) if e.code() == DXGI_ERROR_ACCESS_LOST => return Err(CaptureError::AccessLost),
            Err(e) => return Err(CaptureError::Other(e)),
        };
        let texture: ID3D11Texture2D = resource.cast().map_err(CaptureError::Other)?;
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        // SAFETY: desc is a valid out-param for this texture.
        unsafe { texture.GetDesc(&mut desc) };
        Ok(Some(CapturedFrame {
            texture,
            width: desc.Width,
            height: desc.Height,
            timestamp: Instant::now(),
        }))
    }

    /// Release the frame acquired earlier; required before the next acquire.
    pub fn release_frame(&self) {
        // SAFETY: pairing ReleaseFrame with a successful AcquireNextFrame.
        unsafe {
            let _ = self.duplication.ReleaseFrame();
        }
    }

    /// Access to the device context, for the encoder's GPU copy stage.
    pub fn context(&self) -> &ID3D11DeviceContext {
        &self.context
    }

    pub fn device(&self) -> &ID3D11Device {
        &self.device
    }
}

fn create_d3d_device() -> Result<ID3D11Device, CaptureError> {
    let mut device: Option<ID3D11Device> = None;
    let mut context: Option<ID3D11DeviceContext> = None;
    // SAFETY: standard device creation, out-params are valid local slots.
    unsafe {
        D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_HARDWARE,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_SINGLETHREADED,
            None,
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            Some(&mut context),
        )
    }
    .map_err(CaptureError::DeviceCreation)?;
    device.ok_or_else(|| CaptureError::DeviceCreation(WindowsError::from_win32()))
}

fn create_duplication(
    device: &ID3D11Device,
    output_index: u32,
) -> Result<IDXGIOutputDuplication, CaptureError> {
    // SAFETY: factory creation and enumeration with valid params.
    let factory: windows::Win32::Graphics::Dxgi::IDXGIFactory1 =
        unsafe { CreateDXGIFactory1() }.map_err(CaptureError::Other)?;
    let adapter = unsafe { factory.EnumAdapters1(0) }.map_err(CaptureError::Other)?;
    let output = unsafe { adapter.EnumOutputs(output_index) }.map_err(CaptureError::Other)?;
    let output1: IDXGIOutput1 = output.cast().map_err(CaptureError::Other)?;
    unsafe { output1.DuplicateOutput(device) }.map_err(CaptureError::DuplicationCreation)
}
