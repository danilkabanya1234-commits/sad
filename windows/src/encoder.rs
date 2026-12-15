//! Hardware H.264 encoding through Media Foundation.
//!
//! Windows-only. Low latency from the start: no B-frames, low-latency codec
//! mode, a keyframe every 2 s driven by the capture loop, CBR rate control,
//! and a bitrate the transport adapts on loss.

use windows::core::{Error as WindowsError, Interface};
use windows::Win32::Media::MediaFoundation::{
    eAVEncCommonRateControlMode_CBR, CODECAPI_AVEncCommonLowLatency,
    CODECAPI_AVEncCommonMeanBitRate, CODECAPI_AVEncCommonRateControlMode,
    CODECAPI_AVEncMPVDefaultBPictureCount, CODECAPI_AVEncMPVGOPSize, ICodecAPI, IMFActivate,
    IMFMediaType, IMFTransform, MFMediaType_Video, MFStartup, MFVideoFormat_ARGB32,
    MFVideoFormat_H264, MFSTARTUP_NOSOCKET, MFT_CATEGORY_VIDEO_ENCODER, MFT_ENUM_FLAG_HARDWARE,
    MFT_ENUM_FLAG_SORTANDFILTER, MFT_MESSAGE_NOTIFY_BEGIN_STREAMING,
    MFT_MESSAGE_NOTIFY_START_OF_STREAM, MFT_REGISTER_TYPE_INFO, MF_MT_ALL_SAMPLES_INDEPENDENT,
    MF_MT_AVG_BITRATE, MF_MT_FRAME_RATE, MF_MT_FRAME_SIZE, MF_MT_MAJOR_TYPE, MF_MT_SUBTYPE,
    MF_VERSION,
};

/// Encoder settings; the transport updates the bitrate at runtime.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EncoderConfig {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    /// Starting bitrate in bits per second (spec: 25 Mbit/s).
    pub bitrate_bps: u32,
    /// Keyframe cadence in frames (2 s * fps per spec).
    pub keyframe_interval_frames: u32,
}

impl EncoderConfig {
    pub fn new(width: u32, height: u32) -> Self {
        Self {
            width,
            height,
            fps: 60,
            bitrate_bps: crate::transport::BITRATE_START,
            keyframe_interval_frames: 60 * 2,
        }
    }
}

/// Errors from encoder creation and encoding.
#[derive(Debug)]
pub enum EncoderError {
    MfStartup(WindowsError),
    NoHardwareEncoder,
    Activate(WindowsError),
    Configure(WindowsError),
    InputSample(WindowsError),
    Encode(WindowsError),
}

/// H.264 encoder over an enumerated hardware Media Foundation Transform.
///
/// Input: BGRA (ARGB32) frames from DXGI duplication. Output: H.264 access
/// units as raw byte chunks handed to the fragmenter.
pub struct H264Encoder {
    transform: IMFTransform,
    codec: Option<ICodecAPI>,
    width: u32,
    height: u32,
    bitrate_bps: u32,
    keyframe_interval_frames: u32,
    frames_since_keyframe: u32,
    output_buffer: Vec<u8>,
}

impl H264Encoder {
    /// Enumerate hardware H.264 encoder MFTs and activate the first one.
    pub fn new(config: EncoderConfig) -> Result<Self, EncoderError> {
        // SAFETY: MFStartup is reference-counted; NOSOCKET as we never use
        // the network parts of MF.
        unsafe { MFStartup(MF_VERSION, MFSTARTUP_NOSOCKET) }.map_err(EncoderError::MfStartup)?;

        let in_info = MFT_REGISTER_TYPE_INFO {
            guidMajorType: MFMediaType_Video,
            guidSubtype: MFVideoFormat_ARGB32,
        };
        let out_info = MFT_REGISTER_TYPE_INFO {
            guidMajorType: MFMediaType_Video,
            guidSubtype: MFVideoFormat_H264,
        };
        // SAFETY: valid in/out type descriptors; the returned activate array
        // is freed with CoTaskMemFree below.
        let mut activates: *mut Option<IMFActivate> = std::ptr::null_mut();
        let mut count: u32 = 0;
        unsafe {
            windows::Win32::Media::MediaFoundation::MFTEnumEx(
                MFT_CATEGORY_VIDEO_ENCODER,
                MFT_ENUM_FLAG_HARDWARE | MFT_ENUM_FLAG_SORTANDFILTER,
                Some(&in_info),
                Some(&out_info),
                &mut activates,
                &mut count,
            )
        }
        .map_err(EncoderError::Activate)?;
        let transform = unsafe {
            // Read the first activation before freeing the CoTaskMem array.
            let first = (count > 0)
                .then(|| {
                    let slice = std::slice::from_raw_parts(activates, count as usize);
                    slice[0].as_ref().cloned()
                })
                .flatten();
            windows::Win32::System::Com::CoTaskMemFree(Some(activates.cast::<core::ffi::c_void>()));
            let activate = first.ok_or(EncoderError::NoHardwareEncoder)?;
            activate
                .ActivateObject::<IMFTransform>()
                .map_err(EncoderError::Activate)?
        };

        let mut enc = Self {
            transform,
            codec: None,
            width: config.width,
            height: config.height,
            bitrate_bps: config.bitrate_bps,
            keyframe_interval_frames: config.keyframe_interval_frames,
            frames_since_keyframe: 0,
            output_buffer: Vec::with_capacity(1024 * 1024),
        };
        enc.configure(&config)?;
        enc.start_streaming()?;
        Ok(enc)
    }

    fn start_streaming(&mut self) -> Result<(), EncoderError> {
        // SAFETY: transform is alive; messages are plain enum values.
        unsafe {
            self.transform
                .ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)
                .map_err(EncoderError::Configure)?;
            self.transform
                .ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0)
                .map_err(EncoderError::Configure)?;
        }
        Ok(())
    }

    fn configure(&mut self, config: &EncoderConfig) -> Result<(), EncoderError> {
        // SAFETY: freshly created COM objects and valid attribute GUIDs.
        unsafe {
            let input_type: IMFMediaType =
                windows::Win32::Media::MediaFoundation::MFCreateMediaType()
                    .map_err(EncoderError::Configure)?;
            input_type
                .SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)
                .map_err(EncoderError::Configure)?;
            input_type
                .SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_ARGB32)
                .map_err(EncoderError::Configure)?;
            input_type
                .SetUINT64(
                    &MF_MT_FRAME_SIZE,
                    u64::from(config.width) << 32 | u64::from(config.height),
                )
                .map_err(EncoderError::Configure)?;
            input_type
                .SetUINT64(&MF_MT_FRAME_RATE, u64::from(config.fps) << 32 | 1)
                .map_err(EncoderError::Configure)?;
            input_type
                .SetUINT32(&MF_MT_ALL_SAMPLES_INDEPENDENT, 1)
                .map_err(EncoderError::Configure)?;
            self.transform
                .SetInputType(0, &input_type, 0)
                .map_err(EncoderError::Configure)?;

            let output_type: IMFMediaType =
                windows::Win32::Media::MediaFoundation::MFCreateMediaType()
                    .map_err(EncoderError::Configure)?;
            output_type
                .SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)
                .map_err(EncoderError::Configure)?;
            output_type
                .SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_H264)
                .map_err(EncoderError::Configure)?;
            output_type
                .SetUINT32(&MF_MT_AVG_BITRATE, config.bitrate_bps)
                .map_err(EncoderError::Configure)?;
            self.transform
                .SetOutputType(0, &output_type, 0)
                .map_err(EncoderError::Configure)?;

            // Low-latency configuration through ICodecAPI: CBR rate control,
            // no B-frames, small GOP, low-latency mode. Failures here are
            // configuration errors, not fatal — but reported, not swallowed.
            let codec: ICodecAPI = self.transform.cast().map_err(EncoderError::Configure)?;
            codec
                .SetValue(
                    &CODECAPI_AVEncCommonRateControlMode,
                    &windows::core::VARIANT::from(eAVEncCommonRateControlMode_CBR.0 as u32),
                )
                .map_err(EncoderError::Configure)?;
            codec
                .SetValue(
                    &CODECAPI_AVEncCommonLowLatency,
                    &windows::core::VARIANT::from(true),
                )
                .map_err(EncoderError::Configure)?;
            codec
                .SetValue(
                    &CODECAPI_AVEncMPVDefaultBPictureCount,
                    &windows::core::VARIANT::from(0u32),
                )
                .map_err(EncoderError::Configure)?;
            codec
                .SetValue(
                    &CODECAPI_AVEncMPVGOPSize,
                    &windows::core::VARIANT::from(config.keyframe_interval_frames),
                )
                .map_err(EncoderError::Configure)?;
            self.codec = Some(codec);
        }
        Ok(())
    }

    /// Encode one BGRA frame (row stride in bytes). Returns the H.264 bytes
    /// produced for this frame. When the 2 s cadence is due, a keyframe is
    /// forced through the codec API before this frame goes in.
    pub fn encode_bgra(
        &mut self,
        bgra: &[u8],
        row_stride: usize,
        timestamp_us: u64,
    ) -> Result<Vec<u8>, EncoderError> {
        let expected = self.height as usize * row_stride;
        if bgra.len() < expected {
            return Err(EncoderError::InputSample(
                WindowsError::from_hresult(windows::core::HRESULT(0x8000_4005_u32 as _)), // E_INVALIDARG
            ));
        }

        let force_keyframe = self.frames_since_keyframe >= self.keyframe_interval_frames;
        self.frames_since_keyframe = if force_keyframe {
            0
        } else {
            self.frames_since_keyframe + 1
        };
        if force_keyframe {
            self.force_keyframe();
        }

        self.output_buffer.clear();
        // SAFETY: freshly created buffer/sample; the byte slice is valid for
        // `expected` bytes; the transform is driven from this thread only.
        unsafe {
            let buffer =
                windows::Win32::Media::MediaFoundation::MFCreateMemoryBuffer(expected as u32)
                    .map_err(EncoderError::InputSample)?;
            {
                let mut dst: *mut u8 = std::ptr::null_mut();
                let mut max_len: u32 = 0;
                buffer
                    .Lock(&mut dst, Some(&mut max_len), None)
                    .map_err(EncoderError::InputSample)?;
                std::ptr::copy_nonoverlapping(bgra.as_ptr(), dst, expected);
                buffer
                    .SetCurrentLength(expected as u32)
                    .map_err(EncoderError::InputSample)?;
                buffer.Unlock().map_err(EncoderError::InputSample)?;
            }

            let sample = windows::Win32::Media::MediaFoundation::MFCreateSample()
                .map_err(EncoderError::InputSample)?;
            sample
                .AddBuffer(&buffer)
                .map_err(EncoderError::InputSample)?;
            sample
                .SetSampleTime(timestamp_us as i64 * 10) // 100 ns units
                .map_err(EncoderError::InputSample)?;
            self.transform
                .ProcessInput(0, &sample, 0)
                .map_err(EncoderError::Encode)?;
            self.drain_output()?;
        }
        Ok(std::mem::take(&mut self.output_buffer))
    }

    /// Drain every pending output sample into `self.output_buffer`.
    unsafe fn drain_output(&mut self) -> Result<(), EncoderError> {
        use windows::Win32::Media::MediaFoundation::MF_E_TRANSFORM_NEED_MORE_INPUT;

        loop {
            let mut outputs = [
                windows::Win32::Media::MediaFoundation::MFT_OUTPUT_DATA_BUFFER {
                    dwStreamID: 0,
                    pSample: std::mem::ManuallyDrop::new(None),
                    dwStatus: 0,
                    pEvents: std::mem::ManuallyDrop::new(None),
                },
            ];
            let mut status: u32 = 0;
            let result = self.transform.ProcessOutput(0, &mut outputs, &mut status);
            match result {
                Ok(()) => {
                    // Take ownership of the returned references: the sample
                    // carries the encoded bytes, the event collection is
                    // dropped (releasing its COM reference) when it falls
                    // out of scope.
                    // Option::take via DerefMut moves the COM reference out
                    // and leaves None behind, so ManuallyDrop cannot
                    // double-release it.
                    let sample = outputs[0].pSample.take();
                    let _events = outputs[0].pEvents.take();
                    if let Some(sample) = sample {
                        let contiguous = sample
                            .ConvertToContiguousBuffer()
                            .map_err(EncoderError::Encode)?;
                        let mut data: *mut u8 = std::ptr::null_mut();
                        let mut max_len: u32 = 0;
                        let mut cur_len: u32 = 0;
                        contiguous
                            .Lock(&mut data, Some(&mut max_len), Some(&mut cur_len))
                            .map_err(EncoderError::Encode)?;
                        self.output_buffer
                            .extend_from_slice(std::slice::from_raw_parts(data, cur_len as usize));
                        contiguous.Unlock().map_err(EncoderError::Encode)?;
                    }
                }
                Err(e) if e.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => {
                    return Ok(());
                }
                Err(e) => return Err(EncoderError::Encode(e)),
            }
        }
    }

    /// Request a keyframe on the next frame via the codec API.
    pub fn force_keyframe(&mut self) {
        // GOP size re-assertion restarts the GOP; the low-latency key stays
        // set from configure.
        if let Some(codec) = &self.codec {
            // SAFETY: codec api call on a valid interface.
            unsafe {
                let _ = codec.SetValue(
                    &CODECAPI_AVEncMPVGOPSize,
                    &windows::core::VARIANT::from(self.keyframe_interval_frames),
                );
            }
        }
    }

    /// Update the target bitrate (transport adaptation).
    pub fn set_bitrate(&mut self, bitrate_bps: u32) {
        self.bitrate_bps = bitrate_bps;
        if let Some(codec) = &self.codec {
            // SAFETY: codec api call on a valid interface.
            unsafe {
                let _ = codec.SetValue(
                    &CODECAPI_AVEncCommonMeanBitRate,
                    &windows::core::VARIANT::from(bitrate_bps),
                );
            }
        }
    }

    pub fn bitrate(&self) -> u32 {
        self.bitrate_bps
    }

    pub fn dimensions(&self) -> (u32, u32) {
        (self.width, self.height)
    }
}

impl Drop for H264Encoder {
    fn drop(&mut self) {
        // SAFETY: balanced with MFStartup in `new`.
        unsafe {
            let _ = windows::Win32::Media::MediaFoundation::MFShutdown();
        }
    }
}
