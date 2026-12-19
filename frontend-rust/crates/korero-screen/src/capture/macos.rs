//! ScreenCaptureKit supplies permission-scoped frames and loopback audio. Its NV12 IOSurfaces
//! go straight to the GPUI preview and the same read-only planes can feed GStreamer.

use std::{
    ptr::{self, NonNull},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};

use anyhow::{anyhow, ensure, Context, Result};
use block2::RcBlock;
use dispatch2::DispatchQueue;
use gst::prelude::*;
use objc2::{
    define_class,
    rc::{autoreleasepool, Retained},
    AnyThread, DefinedClass,
};
use objc2_core_audio_types::{
    kAudioFormatFlagIsBigEndian, kAudioFormatFlagIsFloat, kAudioFormatLinearPCM, AudioBuffer, AudioBufferList,
};
use objc2_core_foundation::CFRetained;
use objc2_core_media::{CMAudioFormatDescriptionGetStreamBasicDescription, CMBlockBuffer, CMSampleBuffer, CMTime};
use objc2_core_video::*;
use objc2_foundation::{NSArray, NSError, NSObject, NSObjectProtocol, NSProcessInfo};
use objc2_screen_capture_kit::{
    SCContentFilter, SCShareableContent, SCStream, SCStreamConfiguration, SCStreamDelegate, SCStreamOutput,
    SCStreamOutputType,
};
use tokio::sync::oneshot;

use super::{Source, SourceKind};
use crate::{
    pipeline,
    video::{Frame, FrameHandler},
};

#[derive(Clone)]
pub(super) enum SourceId {
    Display(u32),
    Window(u32),
}

pub(crate) struct Input {
    pub element: gst::Element,
    pub fixed_rate: bool,
    _stream: Stream,
}

/// Retains a read-only IOSurface independently of the GStreamer buffer.
#[derive(Clone)]
pub struct Surface(CFRetained<CVPixelBuffer>);

// ScreenCaptureKit owns the producer. A retained pixel buffer keeps its pool entry live, and
// Korero uses read-only locks and Metal textures. CoreVideo's retain/release is thread safe.
unsafe impl Send for Surface {}
unsafe impl Sync for Surface {}

impl Surface {
    pub fn pixel_buffer(&self) -> CFRetained<CVPixelBuffer> {
        self.0.clone()
    }
}

struct Shareable(Retained<SCShareableContent>);
// The completion returns a snapshot of the available sources. It is read on a single worker.
unsafe impl Send for Shareable {}

async fn shareable() -> Result<Shareable> {
    let (sender, receiver) = oneshot::channel();
    {
        let sender = Mutex::new(Some(sender));
        let block = RcBlock::new(move |content: *mut SCShareableContent, error: *mut NSError| {
            let result = unsafe { Retained::retain(content) }
                .map(Shareable)
                .ok_or_else(|| error_text(error, "Screen Recording permission is required in System Settings"));
            if let Some(sender) = sender.lock().unwrap().take() {
                let _ = sender.send(result);
            }
        });
        // ScreenCaptureKit copies the completion block before returning.
        unsafe {
            SCShareableContent::getShareableContentExcludingDesktopWindows_onScreenWindowsOnly_completionHandler(
                true, true, &block,
            )
        };
    }
    tokio::time::timeout(Duration::from_secs(90), receiver)
        .await
        .context("Waiting for Screen Recording permission")??
}

pub(super) async fn list() -> Result<Vec<Source>> {
    let Shareable(content) = shareable().await?;
    Ok(autoreleasepool(|_| unsafe {
        let mut sources = Vec::new();
        for (index, display) in content.displays().iter().enumerate() {
            sources.push(Source {
                label: format!("Display {} ({} × {})", index + 1, display.width(), display.height()),
                kind: SourceKind::Display,
                id: SourceId::Display(display.displayID()),
            });
        }
        for window in content.windows().iter() {
            let Some(app) = window.owningApplication() else {
                continue;
            };
            if window.windowLayer() != 0 || app.processID() as u32 == std::process::id() {
                continue;
            }
            let label = window
                .title()
                .map(|title| title.to_string())
                .filter(|title| !title.trim().is_empty())
                .unwrap_or_else(|| app.applicationName().to_string());
            sources.push(Source {
                label,
                kind: SourceKind::Window,
                id: SourceId::Window(window.windowID()),
            });
        }
        sources
    }))
}

struct Preview {
    frames: FrameHandler,
    visible: Arc<AtomicBool>,
    last: Mutex<Instant>,
}

struct OutputState {
    source: gst_app::AppSrc,
    preview: Option<Preview>,
    failed: AtomicBool,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[ivars = OutputState]
    struct StreamOutput;

    unsafe impl NSObjectProtocol for StreamOutput {}

    unsafe impl SCStreamOutput for StreamOutput {
        #[allow(non_snake_case)]
        #[unsafe(method(stream:didOutputSampleBuffer:ofType:))]
        unsafe fn stream_didOutputSampleBuffer_ofType(
            &self,
            _: &SCStream,
            sample: &CMSampleBuffer,
            kind: SCStreamOutputType,
        ) {
            if !unsafe { sample.data_is_ready() } {
                return;
            }
            let state = self.ivars();
            match kind {
                SCStreamOutputType::Screen => video_frame(state, sample),
                SCStreamOutputType::Audio => {
                    if let Err(error) = audio_frame(state, sample) {
                        if !state.failed.swap(true, Ordering::Relaxed) {
                            gst::element_error!(state.source, gst::StreamError::Format, ("Screen audio: {error:#}"));
                        }
                    }
                }
                _ => {}
            }
        }
    }

    unsafe impl SCStreamDelegate for StreamOutput {
        #[allow(non_snake_case)]
        #[unsafe(method(stream:didStopWithError:))]
        unsafe fn stream_didStopWithError(&self, _: &SCStream, error: &NSError) {
            let source = &self.ivars().source;
            gst::element_error!(source, gst::ResourceError::Read, ("{}", error.localizedDescription()));
        }
    }
);

struct Stream {
    stream: Retained<SCStream>,
    _output: Retained<StreamOutput>,
    geometry: crate::surface::Geometry,
}

// After setup the session is driven by ScreenCaptureKit on its serial callback queue. The
// owning worker only submits start/stop requests to the system's asynchronous API.
unsafe impl Send for Stream {}
unsafe impl Sync for Stream {}

impl Input {
    pub(super) fn configure_video(&self, fps: u32, height: Option<u32>) -> Result<()> {
        let size = self._stream.geometry.fit(7680, height.unwrap_or(4320) as i32);
        autoreleasepool(|_| unsafe {
            let config = video_configuration(size, fps)?;
            let complete = RcBlock::new(|error: *mut NSError| {
                if !error.is_null() {
                    log::warn!("{}", error_text(error, "ScreenCaptureKit could not resize the source"));
                }
            });
            self._stream
                .stream
                .updateConfiguration_completionHandler(&config, Some(&complete));
            Ok(())
        })
    }
}

unsafe fn video_configuration(size: crate::surface::Geometry, fps: u32) -> Result<Retained<SCStreamConfiguration>> {
    let config = unsafe { SCStreamConfiguration::new() };
    unsafe {
        config.setWidth(size.width.try_into()?);
        config.setHeight(size.height.try_into()?);
        config.setMinimumFrameInterval(CMTime::new(1, fps.try_into()?));
        config.setShowsCursor(true);
        // Request SDR NV12. ScreenCaptureKit handles scaling and color conversion before
        // providing the IOSurface. The NV12 planes are then shared with GStreamer.
        config.setPixelFormat(kCVPixelFormatType_420YpCbCr8BiPlanarFullRange);
        config.setQueueDepth(5);
    }
    Ok(config)
}

impl Drop for Stream {
    fn drop(&mut self) {
        unsafe { self.stream.stopCaptureWithCompletionHandler(None) };
    }
}

pub(super) async fn video(id: &SourceId, frames: FrameHandler, visible: Arc<AtomicBool>) -> Result<Input> {
    let preview = Preview {
        frames,
        visible,
        last: Mutex::new(Instant::now() - Duration::from_secs(1)),
    };
    open(id.clone(), SCStreamOutputType::Screen, Some(preview)).await
}

pub(crate) async fn audio(id: &SourceId) -> Result<Input> {
    ensure!(
        NSProcessInfo::processInfo().operatingSystemVersion().majorVersion >= 13,
        "System audio sharing requires macOS 13 or later"
    );
    open(id.clone(), SCStreamOutputType::Audio, None).await
}

async fn open(selected: SourceId, kind: SCStreamOutputType, preview: Option<Preview>) -> Result<Input> {
    let content = shareable().await?;
    let source = pipeline::source();
    let stream = autoreleasepool(|_| unsafe { configure(&content.0, selected, kind, preview, source.clone()) })?;
    let (sender, receiver) = oneshot::channel();
    {
        let sender = Mutex::new(Some(sender));
        let complete = RcBlock::new(move |error: *mut NSError| {
            let result = if error.is_null() {
                Ok(())
            } else {
                Err(error_text(error, "ScreenCaptureKit could not start"))
            };
            if let Some(sender) = sender.lock().unwrap().take() {
                let _ = sender.send(result);
            }
        });
        unsafe { stream.stream.startCaptureWithCompletionHandler(Some(&complete)) };
    }
    tokio::time::timeout(Duration::from_secs(10), receiver)
        .await
        .context("Starting ScreenCaptureKit")???;
    Ok(Input {
        element: source.upcast(),
        fixed_rate: false,
        _stream: stream,
    })
}

unsafe fn configure(
    content: &SCShareableContent,
    selected: SourceId,
    kind: SCStreamOutputType,
    preview: Option<Preview>,
    source: gst_app::AppSrc,
) -> Result<Stream> {
    let (filter, width, height) = unsafe {
        match selected {
            SourceId::Window(id) => {
                let window = content
                    .windows()
                    .iter()
                    .find(|window| window.windowID() == id)
                    .context("The selected window is gone")?;
                if kind == SCStreamOutputType::Audio {
                    let app = window.owningApplication().context("The selected application is gone")?;
                    let display = content.displays().iter().next().context("No display is available")?;
                    let filter = SCContentFilter::initWithDisplay_includingApplications_exceptingWindows(
                        SCContentFilter::alloc(),
                        &display,
                        &NSArray::from_retained_slice(&[app]),
                        &NSArray::new(),
                    );
                    (filter, 16, 16)
                } else {
                    let size = window.frame().size;
                    let filter = SCContentFilter::initWithDesktopIndependentWindow(SCContentFilter::alloc(), &window);
                    (filter, size.width as usize, size.height as usize)
                }
            }
            SourceId::Display(id) => {
                let display = content
                    .displays()
                    .iter()
                    .find(|display| display.displayID() == id)
                    .context("The selected display is gone")?;
                let filter = SCContentFilter::initWithDisplay_excludingWindows(
                    SCContentFilter::alloc(),
                    &display,
                    &NSArray::new(),
                );
                (filter, display.width() as usize, display.height() as usize)
            }
        }
    };
    let geometry = crate::surface::Geometry {
        width: width.try_into()?,
        height: height.try_into()?,
    };
    let config = unsafe {
        if kind == SCStreamOutputType::Screen {
            video_configuration(geometry.fit(7680, 4320), 15)?
        } else {
            let config = SCStreamConfiguration::new();
            config.setWidth(16);
            config.setHeight(16);
            config.setCapturesAudio(true);
            config.setExcludesCurrentProcessAudio(true);
            config.setSampleRate(48_000);
            config.setChannelCount(2);
            config
        }
    };
    let output: Retained<StreamOutput> = unsafe {
        objc2::msg_send![
            super(StreamOutput::alloc().set_ivars(OutputState {
                source,
                preview,
                failed: AtomicBool::new(false),
            })),
            init
        ]
    };
    let stream = unsafe {
        SCStream::initWithFilter_configuration_delegate(
            SCStream::alloc(),
            &filter,
            &config,
            Some(objc2::runtime::ProtocolObject::from_ref(&*output)),
        )
    };
    let queue = DispatchQueue::new("chat.korero.capture", None);
    unsafe {
        stream.addStreamOutput_type_sampleHandlerQueue_error(
            objc2::runtime::ProtocolObject::from_ref(&*output),
            kind,
            Some(&queue),
        )
    }
    .map_err(|error| anyhow!("{}", error.localizedDescription()))?;
    Ok(Stream {
        stream,
        _output: output,
        geometry,
    })
}

fn error_text(error: *mut NSError, fallback: &str) -> anyhow::Error {
    let description = unsafe { error.as_ref() }.map(|error| error.localizedDescription().to_string());
    anyhow!("{}", description.as_deref().unwrap_or(fallback))
}

fn video_frame(state: &OutputState, sample: &CMSampleBuffer) {
    let Some(image) = (unsafe { sample.image_buffer() }) else {
        return;
    };
    // ScreenCaptureKit returns a CVPixelBuffer for SCStreamOutputType::Screen.
    let surface = Surface(unsafe { CFRetained::cast_unchecked(image) });
    if CVPixelBufferGetPixelFormatType(&surface.0) != kCVPixelFormatType_420YpCbCr8BiPlanarFullRange {
        return;
    }
    if let Some(preview) = &state.preview {
        let mut last = preview.last.lock().unwrap();
        if preview.visible.load(Ordering::Relaxed) && last.elapsed() >= Duration::from_millis(66) {
            (preview.frames)(Frame::Surface(surface.clone()));
            *last = Instant::now();
        }
    }
    if let Ok(sample) = nv12(surface) {
        let _ = state.source.push_sample(&sample);
    }
}

struct ReadLock(Surface);

impl Drop for ReadLock {
    fn drop(&mut self) {
        unsafe { CVPixelBufferUnlockBaseAddress(&self.0 .0, CVPixelBufferLockFlags::ReadOnly) };
    }
}

struct Plane {
    lock: Arc<ReadLock>,
    index: usize,
    size: usize,
}

impl AsRef<[u8]> for Plane {
    fn as_ref(&self) -> &[u8] {
        // The plane was validated while acquiring the lock. The immutable buffer and its
        // read lock live until the last GstMemory referencing either plane is released.
        let base = CVPixelBufferGetBaseAddressOfPlane(&self.lock.0 .0, self.index);
        unsafe { std::slice::from_raw_parts(base.cast::<u8>(), self.size) }
    }
}

fn nv12(surface: Surface) -> Result<gst::Sample> {
    let width = u32::try_from(CVPixelBufferGetWidth(&surface.0))?;
    let height = u32::try_from(CVPixelBufferGetHeight(&surface.0))?;
    ensure!(
        CVPixelBufferGetPlaneCount(&surface.0) == 2,
        "Invalid ScreenCaptureKit pixel buffer"
    );
    let status = unsafe { CVPixelBufferLockBaseAddress(&surface.0, CVPixelBufferLockFlags::ReadOnly) };
    ensure!(status == kCVReturnSuccess, "Locking a screen capture frame failed");
    let lock = Arc::new(ReadLock(surface));
    let mut buffer = gst::Buffer::new();
    let buffer_mut = buffer.get_mut().unwrap();
    let mut offsets = [0; 2];
    let mut strides = [0; 2];
    for index in 0..2 {
        let surface = &lock.0 .0;
        ensure!(
            !CVPixelBufferGetBaseAddressOfPlane(surface, index).is_null(),
            "Missing ScreenCaptureKit image plane"
        );
        let stride = CVPixelBufferGetBytesPerRowOfPlane(surface, index);
        let rows = CVPixelBufferGetHeightOfPlane(surface, index);
        let size = stride
            .checked_mul(rows)
            .context("Invalid ScreenCaptureKit image plane")?;
        strides[index] = i32::try_from(stride)?;
        offsets[index] = buffer_mut.size();
        buffer_mut.append_memory(gst::Memory::from_slice(Plane {
            lock: lock.clone(),
            index,
            size,
        }));
    }
    use gst_video::{
        VideoColorMatrix, VideoColorPrimaries, VideoColorRange, VideoColorimetry, VideoFormat, VideoFrameFlags,
        VideoMeta, VideoTransferFunction,
    };
    VideoMeta::add_full(
        buffer_mut,
        VideoFrameFlags::empty(),
        VideoFormat::Nv12,
        width,
        height,
        &offsets,
        &strides,
    )?;
    let color = VideoColorimetry::new(
        VideoColorRange::Range0_255,
        VideoColorMatrix::Bt709,
        VideoTransferFunction::Bt709,
        VideoColorPrimaries::Bt709,
    );
    let caps = gst::Caps::builder("video/x-raw")
        .field("format", "NV12")
        .field("colorimetry", color.to_string())
        .field("width", width as i32)
        .field("height", height as i32)
        .field("framerate", gst::Fraction::new(0, 1))
        .build();
    Ok(gst::Sample::builder().buffer(&buffer).caps(&caps).build())
}

#[repr(C)]
struct StereoBufferList {
    count: u32,
    buffers: [AudioBuffer; 2],
}

fn audio_frame(state: &OutputState, sample: &CMSampleBuffer) -> Result<()> {
    let format = unsafe { sample.format_description() }.context("Missing audio format")?;
    let format =
        unsafe { CMAudioFormatDescriptionGetStreamBasicDescription(&format).as_ref() }.context("Missing PCM format")?;
    ensure!(
        format.mFormatID == kAudioFormatLinearPCM
            && format.mFormatFlags & kAudioFormatFlagIsFloat != 0
            && format.mFormatFlags & kAudioFormatFlagIsBigEndian == 0
            && format.mBitsPerChannel == 32,
        "Unsupported ScreenCaptureKit audio format"
    );
    let channels = format.mChannelsPerFrame as usize;
    let rate = format.mSampleRate as i32;
    ensure!(
        (1..=2).contains(&channels) && rate > 0,
        "Unsupported ScreenCaptureKit audio layout"
    );
    let mut list = StereoBufferList {
        count: 0,
        buffers: [AudioBuffer {
            mNumberChannels: 0,
            mDataByteSize: 0,
            mData: ptr::null_mut(),
        }; 2],
    };
    let mut block: *mut CMBlockBuffer = ptr::null_mut();
    let status = unsafe {
        sample.audio_buffer_list_with_retained_block_buffer(
            ptr::null_mut(),
            ptr::from_mut(&mut list).cast::<AudioBufferList>(),
            std::mem::size_of::<StereoBufferList>(),
            None,
            None,
            0,
            &mut block,
        )
    };
    let block = NonNull::new(block).map(|block| unsafe { CFRetained::from_raw(block) });
    ensure!(status == 0, "Could not read ScreenCaptureKit audio samples");
    let block = block.context("Missing ScreenCaptureKit audio sample block")?;
    let data = match list.count {
        1 => audio_bytes(&list.buffers[0], &block)?.to_vec(),
        2 if channels == 2 => {
            let a = audio_bytes(&list.buffers[0], &block)?;
            let b = audio_bytes(&list.buffers[1], &block)?;
            ensure!(a.len() == b.len(), "Mismatched stereo audio samples");
            let mut data = Vec::with_capacity(a.len() + b.len());
            for (left, right) in a.chunks_exact(4).zip(b.chunks_exact(4)) {
                data.extend_from_slice(left);
                data.extend_from_slice(right);
            }
            data
        }
        _ => anyhow::bail!("Unsupported ScreenCaptureKit audio channel count"),
    };
    let mut buffer = gst::Buffer::from_mut_slice(data);
    let duration = (buffer.size() / (channels * 4)) as u64 * 1_000_000_000 / rate as u64;
    buffer.make_mut().set_duration(gst::ClockTime::from_nseconds(duration));
    let caps = gst::Caps::builder("audio/x-raw")
        .field("format", "F32LE")
        .field("layout", "interleaved")
        .field("rate", rate)
        .field("channels", channels as i32)
        .build();
    let _ = state
        .source
        .push_sample(&gst::Sample::builder().buffer(&buffer).caps(&caps).build());
    Ok(())
}

fn audio_bytes<'a>(buffer: &'a AudioBuffer, _block: &'a CMBlockBuffer) -> Result<&'a [u8]> {
    ensure!(!buffer.mData.is_null(), "Missing audio samples");
    // ScreenCaptureKit owns the sample data through the retained block buffer.
    Ok(unsafe { std::slice::from_raw_parts(buffer.mData.cast::<u8>(), buffer.mDataByteSize as usize) })
}

pub(super) fn available() -> (bool, bool) {
    let version = NSProcessInfo::processInfo().operatingSystemVersion();
    (
        version.majorVersion > 12 || (version.majorVersion == 12 && version.minorVersion >= 3),
        version.majorVersion >= 13,
    )
}
