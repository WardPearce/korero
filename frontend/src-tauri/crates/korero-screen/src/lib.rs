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
pub use capture::{capabilities, Capabilities, initialize_capture, list_sources, open_source, open_source_with_format, Capture, Source, SourceKind};
pub use codec::{AudioOptions, Codec, Options};
pub use receive::{watch, Watch, WatchSource, WatchStatus};
pub use send::{publish, Publication, ShareStats, ShareStatus};
pub use signaling::{Room, RoomKey, Signaling};
pub use video::{Frame, FrameFormat, FrameHandler};

pub use surface::Memory as CaptureMemory;
