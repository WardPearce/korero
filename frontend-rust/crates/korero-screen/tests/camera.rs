//! End-to-end camera video through the real mediasoup worker, using the synthetic test camera.

#![cfg(target_os = "linux")]

#[path = "../../korero-client/tests/common/mod.rs"]
mod common;

use std::{sync::Arc, time::Duration};

use common::{start_session, Backend};
use korero_client::Identity;
use korero_screen::{open_camera, publish, watch, Camera, Codec, Frame, Options, Room, ShareStatus, WatchSource};
use tokio::{sync::watch as mailbox, time::timeout};

#[tokio::test(flavor = "multi_thread")]
#[ignore = "requires the Bun backend and GStreamer WebRTC plugins"]
async fn shares_and_watches_a_camera() {
    let backend = Backend::start(&[]).await;
    let owner = backend.owner(&Identity::generate()).await;
    let member = backend.register(&Identity::generate(), "Camera viewer").await;
    let (publisher, mut publishing) = start_session(&backend, &owner);
    let (viewer, mut viewing) = start_session(&backend, &member);
    let publishing_view = publishing.online().await;
    let viewing_view = viewing.online().await;
    let channel = publishing_view.snapshot.unwrap().channels[0].id.clone();
    publisher.join(&channel, None).await.unwrap();
    viewer.join(&channel, None).await.unwrap();
    let joined = |view: &korero_client::SessionView| view.snapshot.as_ref().is_some_and(|view| view.channel_id.as_deref() == Some(&channel));
    publishing.until("joined channel", 10, joined).await;
    let view = viewing.until("joined channel", 10, joined).await;
    assert_eq!(view.snapshot.as_ref().unwrap().can_use_camera, Some(true));

    let (preview, mut preview_frames) = mailbox::channel(None);
    let capture = open_camera(
        Camera::synthetic(),
        Arc::new(move |frame| {
            let Frame::Bgra { width, height, .. } = frame;
            preview.send_replace(Some((width, height)));
        }),
    )
    .await
    .unwrap();
    timeout(Duration::from_secs(5), preview_frames.wait_for(Option::is_some)).await.expect("no camera preview").unwrap();

    let send = Room::camera(publisher.clone(), publishing_view.generation, channel.clone());
    let mut publication = publish(send, capture, Options { height: Some(360), fps: 30, bitrate: 1_000_000, codec: Some(Codec::Vp8), audio: None }).unwrap();
    let status = timeout(Duration::from_secs(24), publication.status.wait_for(|status| !matches!(status, ShareStatus::Connecting)))
        .await
        .expect("camera did not connect")
        .unwrap()
        .clone();
    let ShareStatus::Live { producer_id, .. } = status else { panic!("camera ended: {status:?}") };

    // The viewer sees it as a camera, not a screen share.
    let view = viewing
        .until("camera announced", 10, |view| {
            view.snapshot.as_ref().is_some_and(|snapshot| snapshot.cameras.iter().flatten().any(|camera| camera.producer_id == producer_id))
        })
        .await;
    assert!(view.snapshot.as_ref().unwrap().screens.iter().flatten().all(|share| share.producer_id != producer_id));

    let (sender, mut frames) = mailbox::channel(None);
    let source = WatchSource {
        producer_id: producer_id.clone(),
        audio_producer_id: None,
        volume: 0,
        frames: Arc::new(move |frame| {
            let Frame::Bgra { height, .. } = frame;
            sender.send_replace(Some(height));
        }),
    };
    let receive = Room::camera(viewer.clone(), viewing_view.generation, channel.clone());
    let watching = watch(receive, vec![source]);
    let mut watch_status = watching.status.clone();
    tokio::select! {
        result = timeout(Duration::from_secs(12), frames.wait_for(Option::is_some)) => {
            let height = result.expect("no incoming camera frames").unwrap().unwrap();
            assert_eq!(height, 360);
        }
        status = watch_status.wait_for(|status| status.error.is_some()) => {
            panic!("watching failed: {:?}", status.map(|status| status.error.clone()));
        }
    }

    drop(watching);
    drop(publication);
    viewing
        .until("camera closed", 10, |view| {
            view.snapshot.as_ref().is_some_and(|snapshot| snapshot.cameras.iter().flatten().all(|camera| camera.producer_id != producer_id))
        })
        .await;
}
