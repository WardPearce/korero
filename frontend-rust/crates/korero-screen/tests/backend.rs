//! End-to-end screen sharing through the real mediasoup worker with a private X11 test display.

#![cfg(target_os = "linux")]

#[path = "../../korero-client/tests/common/mod.rs"]
mod common;

use std::{sync::Arc, time::Duration};

use common::{start_session, Backend};
use korero_client::Identity;
use korero_screen::{
    list_sources, open_source, publish, watch, AudioOptions, CaptureMemory, Codec, Frame, Options, Room, ShareStatus,
    SourceKind, WatchSource,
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
    let mut backend = Backend::start(&[]).await;
    let owner = backend.owner(&Identity::generate()).await;
    let member = backend.register(&Identity::generate(), "Screen viewer").await;
    let (publisher, mut publishing) = start_session(&backend, &owner);
    let (viewer, mut viewing) = start_session(&backend, &member);
    let publishing_view = publishing.online().await;
    let viewing_view = viewing.online().await;
    let channel = publishing_view.snapshot.unwrap().channels[0].id.clone();
    publisher.join(&channel, None).await.unwrap();
    viewer.join(&channel, None).await.unwrap();
    publishing
        .until("joined channel", 10, |view| {
            view.snapshot
                .as_ref()
                .is_some_and(|view| view.channel_id.as_deref() == Some(&channel))
        })
        .await;
    viewing
        .until("joined channel", 10, |view| {
            view.snapshot
                .as_ref()
                .is_some_and(|view| view.channel_id.as_deref() == Some(&channel))
        })
        .await;
    let sources = list_sources().await.unwrap();
    let display = sources
        .iter()
        .find(|source| source.kind == SourceKind::Display)
        .unwrap()
        .clone();
    let window = sources
        .into_iter()
        .find(|source| source.label == "Korero capture test window")
        .unwrap();
    let (preview, mut preview_frames) = mailbox::channel(None);
    let display = open_source(
        display,
        Arc::new(move |frame| {
            let Frame::Bgra { width, height, .. } = frame;
            preview.send_replace(Some((width, height)));
        }),
    )
    .await
    .unwrap();
    {
        let frame = timeout(Duration::from_secs(5), preview_frames.wait_for(Option::is_some))
            .await
            .expect("no local preview")
            .unwrap();
        let (width, height) = frame.unwrap();
        assert!(width <= 960 && height <= 540);
    }
    display.show_preview(false);
    let window = open_source(window, Arc::new(|_| {})).await.unwrap();
    let send = Room::new(publisher.clone(), publishing_view.generation, channel.clone());
    let receive = Room::new(viewer.clone(), viewing_view.generation, channel);
    // Enable only when running against a private PulseAudio-compatible virtual sink.
    let audio = std::env::var_os("KORERO_SCREEN_TEST_AUDIO")
        .is_some()
        .then_some(AudioOptions {
            bitrate: 128_000,
            volume: 100,
        });
    let mut vp8 = publish(
        send.clone(),
        display.clone(),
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
        let view = viewing
            .until("screen audio announced", 10, |view| {
                view.snapshot
                    .as_ref()
                    .and_then(|snapshot| snapshot.screens.as_ref())
                    .is_some_and(|screens| {
                        screens
                            .iter()
                            .any(|entry| entry.producer_id == second && entry.audio_producer_id.is_some())
                    })
            })
            .await;
        second_watch.audio_producer_id = view
            .snapshot
            .unwrap()
            .screens
            .as_ref()
            .unwrap()
            .iter()
            .find(|entry| entry.producer_id == second)
            .unwrap()
            .audio_producer_id
            .clone();
        second_watch.volume = 0;
    }
    let mut receiver = watch(receive, vec![first_watch.clone()]);
    wait_for_frame(&mut first_frames, &mut receiver.status, 480).await;
    preview_frames.borrow_and_update();
    assert!(
        timeout(Duration::from_millis(250), preview_frames.changed())
            .await
            .is_err(),
        "a hidden preview still produced frames"
    );
    display.show_preview(true);
    timeout(Duration::from_secs(5), preview_frames.changed())
        .await
        .expect("local preview did not resume")
        .unwrap();
    {
        let stats = timeout(Duration::from_secs(8), vp8.stats.wait_for(|stats| stats.bytes_sent > 0))
            .await
            .expect("no WebRTC send statistics")
            .unwrap();
        assert_eq!(stats.capture_memory, Some(CaptureMemory::System));
        assert!(!stats.encoder.is_empty());
    }
    if audio.is_some() {
        h264.set_volume(50);
    }
    // Exercise renegotiation on an already-connected, bundled receive transport.
    receiver.set_sources(vec![first_watch.clone(), second_watch.clone()]);
    wait_for_frame(&mut second_frames, &mut receiver.status, 360).await;
    receiver.set_sources(vec![second_watch.clone()]);
    viewing
        .until("first viewer stopped", 10, |view| {
            view.snapshot
                .as_ref()
                .and_then(|snapshot| snapshot.screens.as_ref())
                .is_some_and(|screens| {
                    screens
                        .iter()
                        .any(|entry| entry.producer_id == first && entry.viewer_count == 0)
                })
        })
        .await;
    first_frames.borrow_and_update();
    receiver.set_sources(vec![first_watch, second_watch.clone()]);
    wait_for_frame(&mut first_frames, &mut receiver.status, 480).await;
    viewing
        .until("both shares announced", 10, |view| {
            view.snapshot
                .as_ref()
                .and_then(|snapshot| snapshot.screens.as_ref())
                .is_some_and(|screens| screens.len() == 2)
        })
        .await;
    drop(vp8);
    viewing
        .until("stopped share removed", 10, |view| {
            view.snapshot
                .as_ref()
                .and_then(|snapshot| snapshot.screens.as_ref())
                .is_some_and(|screens| screens.iter().all(|entry| entry.producer_id != first))
        })
        .await;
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
    viewer.close().await;
    publisher.close().await;
    backend.stop().await;
}

fn capture_window() -> x11rb::rust_connection::RustConnection {
    let (connection, screen) = x11rb::connect(None).unwrap();
    let root = &connection.setup().roots[screen];
    let id = connection.generate_id().unwrap();
    connection
        .create_window(
            x11rb::COPY_DEPTH_FROM_PARENT,
            id,
            root.root,
            20,
            20,
            640,
            480,
            0,
            WindowClass::INPUT_OUTPUT,
            root.root_visual,
            &CreateWindowAux::new().background_pixel(root.white_pixel),
        )
        .unwrap()
        .check()
        .unwrap();
    connection
        .change_property8(
            PropMode::REPLACE,
            id,
            AtomEnum::WM_NAME,
            AtomEnum::STRING,
            b"Korero capture test window",
        )
        .unwrap()
        .check()
        .unwrap();
    connection.map_window(id).unwrap().check().unwrap();
    connection
}

fn subscription(id: String) -> (WatchSource, mailbox::Receiver<Option<u32>>) {
    let (sender, frames) = mailbox::channel(None);
    let source = WatchSource {
        producer_id: id,
        audio_producer_id: None,
        volume: 100,
        frames: Arc::new(move |frame| {
            let Frame::Bgra { height, .. } = frame;
            sender.send_replace(Some(height));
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
        ShareStatus::Ended(error) => panic!("screen share ended: {error}"),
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
