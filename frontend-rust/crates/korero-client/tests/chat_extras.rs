//! Stickers, mentions and server emojis against a real Bun backend:
//!
//! ```sh
//! cargo test -p korero-client --test chat_extras -- --ignored
//! ```

mod common;

use base64::{engine::general_purpose::STANDARD, Engine};
use common::*;
use korero_client::administration::EmojiKind;
use korero_client::chat::{ChatConnection, Mentions};
use korero_client::*;

#[tokio::test]
#[ignore = "starts the Bun backend"]
async fn stickers_mentions_and_emojis_reach_the_channel() {
    let backend = Backend::start(&[]).await;
    let owner = backend.owner(&Identity::generate()).await;
    let member = backend.register(&Identity::generate(), "Mere").await;
    let (session, mut events) = start_session(&backend, &owner);
    let online = events.online().await;
    let (member_session, mut member_events) = start_session(&backend, &member);
    let member_online = member_events.online().await;
    let member_id = member_online.snapshot.as_ref().unwrap().account.id.clone();

    let pixel = STANDARD.decode("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNkYAAAAAYAAjCB0C8AAAAASUVORK5CYII=").unwrap();
    let emoji = session.upload_custom_emoji(EmojiKind::Emoji, "wave", &pixel).await.unwrap();
    let sticker = session.upload_custom_emoji(EmojiKind::Sticker, "party", &pixel).await.unwrap();
    events.until("custom emoji catalog", 5, |view| view.snapshot.as_ref().is_some_and(|state| {
        state.custom_emoji_catalog || state.custom_emojis.as_ref().is_some_and(|items| items.iter().any(|item| item.id == sticker.id))
    })).await;

    let snapshot = online.snapshot.as_ref().unwrap();
    let channel = snapshot.channel_id.clone().unwrap_or_else(|| snapshot.channels[0].id.clone());
    let chat = ChatConnection::new(session.clone(), online.generation, snapshot.connection_id.clone(), channel.clone());
    let text = "hi @Mere :wave:";
    let html = format!("<p>hi <span data-mention=\"account:{member_id}\">@Mere</span> <span data-emoji=\"{}\">:wave:</span></p>", emoji.id);
    let mentions = Mentions { accounts: vec![member_id.clone()], roles: Vec::new() };
    let sent = chat.send(text, Some(&html), None, Some(&mentions), Vec::new()).await.unwrap();
    let sticker_message = chat.send_sticker(&sticker.id, Some(&sent)).await.unwrap();

    let history = chat.history(None, true).await.unwrap();
    let message = history.iter().find(|message| message.id == sent).expect("the sent message");
    assert_eq!(message.text, text);
    assert_eq!(message.mentions, mentions);
    assert!(message.html.as_deref().is_some_and(|html| html.contains("data-emoji") && html.contains("data-mention")));
    let stuck = history.iter().find(|message| message.id == sticker_message).expect("the sticker message");
    assert_eq!(stuck.sticker_id.as_deref(), Some(sticker.id.as_str()));
    assert_eq!(stuck.reply_to.as_ref().map(|reply| reply.id.as_str()), Some(sent.as_str()));

    chat.edit(&sent, "hi Mere", None, &Mentions::default()).await.unwrap();
    let edited = chat.history(None, true).await.unwrap().into_iter().find(|message| message.id == sent).unwrap();
    assert!(edited.mentions.accounts.is_empty(), "an empty mention set clears the old mentions");

    member_session.close().await;
    session.close().await;
}
