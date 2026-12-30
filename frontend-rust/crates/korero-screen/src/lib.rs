//! Native capture, encoding and DTLS-SRTP screen sharing with Korero's mediasoup server.
//! Construct and run media on a Tokio runtime. Frame callbacks run on media threads.

mod capture;
mod codec;
mod pipeline;
mod receive;
mod rtc;
mod sdp;
mod send;
mod signaling;
mod surface;
mod video;

#[cfg(target_os = "macos")]
pub use capture::Surface;
pub use capture::{
    capabilities, initialize_capture, list_cameras, list_sources, open_camera, open_source, Camera, Capabilities, Capture,
    Source, SourceKind,
};
pub use codec::{AudioOptions, Codec, Options};
pub use receive::{watch, Watch, WatchSource, WatchStatus};
pub use send::{publish, Publication, ShareStats, ShareStatus};
pub use signaling::Room;
pub use surface::Memory as CaptureMemory;
pub use video::{Frame, FrameHandler};
