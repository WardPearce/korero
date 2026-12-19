//! Asking for and withdrawing talk power in a channel that needs it, against a real backend.

mod common;

use common::*;
use korero_client::*;
use serde_json::{json, Value};

#[tokio::test]
#[ignore = "requires bun and the backend"]
async fn requests_and_cancels_talk_power() {
    let backend = Backend::start(&[]).await;
    let owner = backend.owner(&Identity::generate()).await;
    let member = backend.register(&Identity::generate(), "Quiet member").await;
    let (moderator, mut moderating) = start_session(&backend, &owner);
    let (speaker, mut speaking) = start_session(&backend, &member);
    let online = moderating.online().await;
    speaking.online().await;

    let created: Value = moderator
        .request_on(online.generation, "channel.create", json!({ "name": "Stage", "neededTalkPower": 100 }))
        .await
        .unwrap();
    let stage = created["channelId"].as_str().expect("created channel ID").to_owned();
    moderator.join(&stage, None).await.unwrap();
    speaker.join(&stage, None).await.unwrap();
    let me = |view: &SessionView| view.snapshot.as_ref().and_then(|snapshot| snapshot.me().cloned());
    let view = speaking
        .until("joined without talk power", 10, |view| me(view).is_some_and(|me| me.can_talk == Some(false)))
        .await;
    let connection = view.snapshot.as_ref().unwrap().connection_id.clone();

    speaker.request_talk(Some("  May I speak?  ")).await.unwrap();
    let view = moderating
        .until("talk request shown", 10, |view| {
            view.snapshot.as_ref().is_some_and(|snapshot| snapshot.members.iter().any(|member| member.connection_id == connection && member.talk_request.is_some()))
        })
        .await;
    let request = view.snapshot.as_ref().unwrap().members.iter().find(|member| member.connection_id == connection).unwrap().talk_request.clone().unwrap();
    assert_eq!(request.message, "May I speak?", "the message is trimmed");

    speaker.cancel_talk_request().await.unwrap();
    moderating
        .until("talk request withdrawn", 10, |view| {
            view.snapshot.as_ref().is_some_and(|snapshot| snapshot.members.iter().any(|member| member.connection_id == connection && member.talk_request.is_none()))
        })
        .await;

    // An empty message is left out rather than sent blank.
    speaker.request_talk(Some("   ")).await.unwrap();
    let view = moderating
        .until("second request shown", 10, |view| {
            view.snapshot.as_ref().is_some_and(|snapshot| snapshot.members.iter().any(|member| member.connection_id == connection && member.talk_request.is_some()))
        })
        .await;
    let request = view.snapshot.as_ref().unwrap().members.iter().find(|member| member.connection_id == connection).unwrap().talk_request.clone().unwrap();
    assert_eq!(request.message, "");
}
