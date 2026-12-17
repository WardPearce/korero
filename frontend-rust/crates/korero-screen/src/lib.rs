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
mod video;

#[cfg(target_os = "macos")]
pub use capture::Surface;
pub use capture::{initialize_capture, list_sources, open_source, Capture, Source, SourceKind};
pub use codec::{AudioOptions, Codec, Options};
pub use receive::{watch, Watch, WatchSource, WatchStatus};
pub use send::{publish, Publication, ShareStatus};
pub use signaling::Room;
pub use video::{Frame, FrameHandler};
