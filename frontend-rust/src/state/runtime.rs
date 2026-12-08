//! The tokio runtime that runs networking (and later media signalling) off the UI thread.
//!
//! GPUI has its own executor. Work that needs tokio (reqwest, tungstenite, timers) is spawned
//! here, and GPUI tasks await the returned handle, which works on any executor.

use std::future::Future;
use std::sync::OnceLock;

pub fn runtime() -> &'static tokio::runtime::Runtime {
    static RUNTIME: OnceLock<tokio::runtime::Runtime> = OnceLock::new();
    RUNTIME.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("korero-net")
            .enable_all()
            .build()
            .expect("failed to start the networking runtime")
    })
}

/// Runs `future` on the networking runtime and resolves with its output from any executor.
pub fn run<F>(future: F) -> impl Future<Output = F::Output> + 'static
where
    F: Future + Send + 'static,
    F::Output: Send + 'static,
{
    let handle = runtime().spawn(future);
    async move { handle.await.expect("networking task panicked") }
}
