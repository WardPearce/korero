//! End-to-end screen sharing through the real mediasoup worker with a private X11 test display.

#![cfg(target_os = "linux")]

mod support;

use std::{sync::Arc, time::Duration};

use support::Backend;
use korero_screen::{
    list_sources, open_source, publish, watch, AudioOptions, Codec, Frame, FrameFormat, Options, ShareStatus, SourceKind, WatchSource,
};
use tokio::{sync::watch as mailbox, time::timeout};
use x11rb::{
    connection::Connection,
    protocol::xproto::{AtomEnum, ConnectionExt, CreateWindowAux, PropMode, WindowClass},
    wrapper::ConnectionExt as _,
};

#[tokio::test(flavor = "multi_thread")]
#[ignore = "requires the Bun backend, GStreamer WebRTC plugins, and a private X11 test display"]
async fn shares_and_watches_two_screens() {
    korero_screen::initialize_capture();
    let _test_window = capture_window();
    let backend = Backend::start().await;
    let (publisher, publishing_view) = backend.connect("publisher").await;
    let (viewer, _) = backend.connect("viewer").await;
    let channel = publishing_view.channels[0].id.clone();
    publisher.join(&channel).await;
    viewer.join(&channel).await;
    publisher.until("publisher joined", 10, |view| view.channel_id.as_deref() == Some(&channel)).await;
    viewer.until("viewer joined", 10, |view| view.channel_id.as_deref() == Some(&channel)).await;
    let sources = list_sources().await.unwrap();
    let display = sources.iter().find(|source| source.kind == SourceKind::Display).unwrap().clone();
    let window = sources.into_iter().find(|source| source.label == "Korero capture test window").unwrap();
    let display = open_source(display, Arc::new(|_| {})).await.unwrap();
    let window = open_source(window, Arc::new(|_| {})).await.unwrap();
    let send = publisher.room(&channel);
    let receive = viewer.room(&channel);
    // Enable only when running against a private PulseAudio-compatible virtual sink.
    let audio = std::env::var_os("KORERO_SCREEN_TEST_AUDIO")
        .is_some()
        .then_some(AudioOptions {
            bitrate: 128_000,
            volume: 100,
        });
    let mut vp8 = publish(
        send.clone(),
        display,
        Options {
            height: Some(480),
            fps: 60,
            codec: Some(Codec::Vp8),
            ..Options::default()
        },
    )
    .unwrap();
    let mut h264 = publish(
        send,
        window,
        Options {
            height: Some(360),
            codec: Some(Codec::H264),
            audio,
            ..Options::default()
        },
    )
    .unwrap();
    let first = wait_for_share(&mut vp8.status, Codec::Vp8).await;
    let second = wait_for_share(&mut h264.status, Codec::H264).await;

    let (first_watch, mut first_frames) = subscription(first.clone());
    let (mut second_watch, mut second_frames) = subscription(second.clone());
    if audio.is_some() {
        let view = viewer.until("screen audio announced", 10, |view| view.screens.iter().any(|entry|
            entry.producer_id == second && entry.audio_producer_id.is_some())).await;
        second_watch.audio_producer_id = view.screens.into_iter()
            .find(|entry| entry.producer_id == second).unwrap().audio_producer_id;
        second_watch.volume = 0;
    }
    let mut receiver = watch(receive, vec![first_watch.clone()]);
    wait_for_frame(&mut first_frames, &mut receiver.status, 480).await;
    // Exercise renegotiation on an already-connected, bundled receive transport.
    receiver.set_sources(vec![first_watch.clone(), second_watch.clone()]);
    wait_for_frame(&mut second_frames, &mut receiver.status, 360).await;
    receiver.set_sources(vec![second_watch.clone()]);
    viewer.until("first viewer stopped", 10, |view| view.screens.iter()
        .any(|entry| entry.producer_id == first && entry.viewer_count == 0)).await;
    first_frames.borrow_and_update();
    receiver.set_sources(vec![first_watch, second_watch.clone()]);
    wait_for_frame(&mut first_frames, &mut receiver.status, 480).await;
    viewer.until("both shares announced", 10, |view| view.screens.len() == 2).await;
    drop(vp8);
    viewer.until("stopped share removed", 10, |view| view.screens.iter()
        .all(|entry| entry.producer_id != first)).await;
    // The client drops ended shares from its watch list, as the snapshot no longer lists them.
    receiver.set_sources(vec![second_watch]);
    timeout(
        Duration::from_secs(10),
        receiver.status.wait_for(|status| status.stream_errors.is_empty()),
    )
    .await
    .expect("ended share still reported")
    .unwrap();
    second_frames.borrow_and_update();
    wait_for_frame(&mut second_frames, &mut receiver.status, 360).await;
    drop(receiver);
    drop(h264);
    backend.stop().await;
}

fn capture_window() -> x11rb::rust_connection::RustConnection {
    let (connection, screen) = x11rb::connect(None).unwrap();
    let root = &connection.setup().roots[screen];
    let id = connection.generate_id().unwrap();
    connection.create_window(
        x11rb::COPY_DEPTH_FROM_PARENT, id, root.root, 20, 20, 640, 480, 0,
        WindowClass::INPUT_OUTPUT, root.root_visual, &CreateWindowAux::new().background_pixel(root.white_pixel),
    ).unwrap().check().unwrap();
    connection.change_property8(
        PropMode::REPLACE, id, AtomEnum::WM_NAME, AtomEnum::STRING, b"Korero capture test window",
    ).unwrap().check().unwrap();
    connection.map_window(id).unwrap().check().unwrap();
    connection
}

fn subscription(id: String) -> (WatchSource, mailbox::Receiver<Option<u32>>) {
    let (sender, frames) = mailbox::channel(None);
    let source = WatchSource {
        producer_id: id,
        audio_producer_id: None,
        volume: 100,
        format: FrameFormat::Bgra,
        frames: Arc::new(move |frame| {
            if let Frame::Bgra { height, .. } = frame { sender.send_replace(Some(height)); }
        }),
    };
    (source, frames)
}

async fn wait_for_share(status: &mut mailbox::Receiver<ShareStatus>, expected: Codec) -> String {
    let status = timeout(
        Duration::from_secs(24),
        status.wait_for(|status| !matches!(status, ShareStatus::Connecting)),
    )
    .await
    .expect("screen share did not connect")
    .unwrap();
    match &*status {
        ShareStatus::Live { producer_id, codec, .. } => {
            assert_eq!(*codec, expected);
            producer_id.clone()
        }
        ShareStatus::Ended { error } => panic!("screen share ended: {error}"),
        ShareStatus::Connecting => unreachable!(),
    }
}

async fn wait_for_frame(
    frame: &mut mailbox::Receiver<Option<u32>>,
    status: &mut mailbox::Receiver<korero_screen::WatchStatus>,
    expected: u32,
) {
    tokio::select! {
        result = timeout(Duration::from_secs(12), frame.changed()) => {
            result.expect("no incoming screen frames").unwrap();
            assert_eq!(*frame.borrow(), Some(expected));
        }
        result = status.wait_for(|status| status.error.is_some() || !status.stream_errors.is_empty()) => {
            let status = result.unwrap();
            panic!("receive error: {:?} {:?}", status.error, status.stream_errors);
        }
    }
}
