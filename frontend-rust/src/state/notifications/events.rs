use crate::i18n::t;
use std::collections::{HashMap, HashSet};

use korero_client::{Event, Phase, SessionView, Snapshot};

use super::preferences::Sound;

pub fn voice_changes(before: Option<&SessionView>, after: &SessionView) -> Vec<Sound> {
    let Some(before) = before else { return Vec::new() };
    if before.phase == Phase::Online && after.phase != Phase::Online {
        return vec![Sound::Disconnect];
    }
    let Some(now) = after.snapshot.as_deref().filter(|_| after.phase == Phase::Online) else { return Vec::new() };
    if before.phase == Phase::Reconnecting && before.generation > 0 && now.channel_id.is_some() {
        return vec![Sound::Connect];
    }
    let Some(was) = before.snapshot.as_deref().filter(|was| was.connection_id == now.connection_id) else { return Vec::new() };
    if was.channel_id != now.channel_id {
        return vec![if now.channel_id.is_some() { Sound::Channel } else { Sound::Disconnect }];
    }
    let Some(channel_id) = now.channel_id.as_deref() else { return Vec::new() };

    let mut cues = Vec::new();
    screen_changes(was, now, &mut cues);
    if let (Some(was), Some(now)) = (was.me(), now.me()) {
        let was_deaf = was.deafened || was.admin_deafened;
        let now_deaf = now.deafened || now.admin_deafened;
        let was_muted = was.muted || was.admin_muted;
        let now_muted = now.muted || now.admin_muted;
        if was_deaf != now_deaf {
            cues.push(if now_deaf { Sound::Deafen } else { Sound::Undeafen });
        } else if was_muted != now_muted {
            cues.push(if now_muted { Sound::Mute } else { Sound::Unmute });
        }
        if was.afk != now.afk {
            cues.push(if now.afk { Sound::Afk } else { Sound::Back });
        }
    }

    let others_before: HashMap<_, _> = was.members.iter()
        .filter(|member| member.connection_id != was.connection_id)
        .map(|member| (member.connection_id.as_str(), member.talk_request.as_ref().map(|talk| talk.requested_at)))
        .collect();
    let others_after: HashSet<_> = now.members.iter()
        .filter(|member| member.connection_id != now.connection_id)
        .map(|member| member.connection_id.as_str())
        .collect();
    if others_after.iter().any(|id| !others_before.contains_key(id)) {
        cues.push(Sound::MemberJoined);
    }
    if others_before.keys().any(|id| !others_after.contains(id)) {
        cues.push(Sound::MemberLeft);
    }
    if now.channel(channel_id).is_some_and(|channel| channel.can_grant_talk == Some(true)) && now.members.iter().any(|member| {
        member.connection_id != now.connection_id && member.talk_request.as_ref().is_some_and(|talk| {
            others_before.get(member.connection_id.as_str()).copied().flatten() != Some(talk.requested_at)
        })
    }) {
        cues.push(Sound::TalkRequest);
    }
    cues
}

fn screen_changes(was: &Snapshot, now: &Snapshot, cues: &mut Vec<Sound>) {
    let before = was.screens.as_deref().unwrap_or_default();
    let after = now.screens.as_deref().unwrap_or_default();
    if after.iter().any(|share| !before.iter().any(|old| old.producer_id == share.producer_id)) {
        cues.push(Sound::ScreenShareStart);
    }
    if before.iter().any(|share| !after.iter().any(|new| new.producer_id == share.producer_id)) {
        cues.push(Sound::ScreenShareStop);
    }
    let mut joined = false;
    let mut left = false;
    for share in after.iter().filter(|share| share.connection_id == now.connection_id) {
        if let Some(old) = before.iter().find(|old| old.producer_id == share.producer_id) {
            joined |= share.viewer_account_ids.iter().any(|id| !old.viewer_account_ids.contains(id));
            left |= old.viewer_account_ids.iter().any(|id| !share.viewer_account_ids.contains(id));
        }
    }
    if joined {
        cues.push(Sound::ScreenShareViewerJoined);
    }
    if left {
        cues.push(Sound::ScreenShareViewerLeft);
    }
}

pub struct Alert {
    pub sound: Sound,
    pub sender_id: String,
    pub sender_name: String,
    pub channel_id: Option<String>,
    pub channel_name: Option<String>,
    pub message: Option<String>,
}

pub enum Incoming {
    Cue(Sound),
    Alert(Alert),
}

/// Live pushes already reach the native session even where the corresponding workspace UI is pending.
pub fn from_push(snapshot: &Snapshot, event: &Event) -> Option<Incoming> {
    let payload = &event.payload;
    let channel_id = payload["channelId"].as_str();
    let our_channel = channel_id.is_some() && channel_id == snapshot.channel_id.as_deref();
    let sound = match event.kind.as_str() {
        // The server sends new messages to channel members and active chat subscribers.
        "message.created" if channel_id.is_some() && payload["senderId"].as_str().is_some_and(|id| id != snapshot.account.id)
            && !mentions_us(snapshot, &payload["mentions"]) => Sound::Message,
        "media.cameraAvailable" if our_channel => Sound::CameraStart,
        "media.cameraClosed" if our_channel => Sound::CameraStop,
        "direct.poked" | "direct.created" | "message.mentioned" => return alert(snapshot, event).map(Incoming::Alert),
        _ => return None,
    };
    Some(Incoming::Cue(sound))
}

fn mentions_us(snapshot: &Snapshot, mentions: &serde_json::Value) -> bool {
    let account = &snapshot.account;
    mentions["accounts"].as_array().is_some_and(|ids| ids.iter().any(|id| id.as_str() == Some(&account.id)))
        || mentions["roles"].as_array().is_some_and(|roles| roles.iter().filter_map(|role| role.as_str()).any(|role| {
            role == account.role || account.roles.iter().any(|held| held == role)
        }))
}

fn alert(snapshot: &Snapshot, event: &Event) -> Option<Alert> {
    let payload = &event.payload;
    let sender_id = payload["senderId"].as_str()?;
    if sender_id == snapshot.account.id {
        return None;
    }
    let addressed_to_us = payload["recipientId"].as_str() == Some(snapshot.account.id.as_str());
    let (sound, message) = match event.kind.as_str() {
        "direct.poked" if addressed_to_us => (Sound::Poke, payload["message"].as_str()),
        "direct.created" if addressed_to_us => (Sound::DirectMessage, None),
        "message.mentioned" => (Sound::Mention, payload["text"].as_str()),
        _ => return None,
    };
    let channel_id = payload["channelId"].as_str();
    let sender_name = payload["senderName"].as_str().or_else(|| {
        snapshot.presence.iter().find(|person| person.account_id == sender_id).map(|person| person.display_name.as_str())
    });
    Some(Alert {
        sound,
        sender_id: sender_id.to_owned(),
        sender_name: sender_name.filter(|name| !name.trim().is_empty()).unwrap_or(t("app.someone")).to_owned(),
        channel_id: channel_id.map(str::to_owned),
        channel_name: channel_id.and_then(|id| snapshot.channel(id)).map(|channel| channel.name.clone()),
        message: message.filter(|text| !text.trim().is_empty()).map(|text| text.chars().take(1_200).collect()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    fn view(channel: Option<&str>, screens: Value) -> SessionView {
        let snapshot: Snapshot = serde_json::from_value(json!({
            "connectionId": "me",
            "account": { "id": "me", "displayName": "Me", "role": "role1" },
            "channelId": channel,
            "screens": screens,
            "channels": []
        })).unwrap();
        SessionView { phase: Phase::Online, generation: 1, snapshot: Some(snapshot.into()), error: None, failure: None, attempt: 0 }
    }

    #[test]
    fn joining_a_channel_ignores_existing_shares_and_announces_changes_to_our_viewers() {
        let outside = view(None, json!([]));
        let shared = view(Some("room"), json!([
            { "producerId": "share", "connectionId": "me", "viewerAccountIds": ["first"] }
        ]));
        let viewers_changed = view(Some("room"), json!([
            { "producerId": "share", "connectionId": "me", "viewerAccountIds": ["second"] }
        ]));
        assert!(voice_changes(None, &shared).is_empty());
        assert_eq!(voice_changes(Some(&outside), &shared), [Sound::Channel]);
        assert_eq!(voice_changes(Some(&shared), &viewers_changed), [Sound::ScreenShareViewerJoined, Sound::ScreenShareViewerLeft]);
        assert!(voice_changes(Some(&shared), &shared).is_empty());
    }

    #[test]
    fn a_mention_does_not_also_play_the_channel_message_sound() {
        let view = view(Some("room"), json!([]));
        let snapshot = view.snapshot.as_deref().unwrap();
        let mut event = Event { kind: "message.created".into(), payload: json!({ "channelId": "room", "senderId": "other" }) };
        assert!(matches!(from_push(snapshot, &event), Some(Incoming::Cue(Sound::Message))));
        event.payload["mentions"] = json!({ "roles": ["role1"] });
        assert!(from_push(snapshot, &event).is_none());
    }

    #[test]
    fn direct_alerts_accept_only_incoming_packets_and_never_preview_ciphertext() {
        let view = view(None, json!([]));
        let snapshot = view.snapshot.as_deref().unwrap();
        let mut event = Event { kind: "direct.created".into(), payload: json!({ "senderId": "other", "recipientId": "me", "ciphertext": "encrypted", "text": "unverified" }) };
        let Some(Incoming::Alert(alert)) = from_push(snapshot, &event) else { panic!("missing direct message alert") };
        assert_eq!(alert.sound, Sound::DirectMessage);
        assert!(alert.message.is_none());
        event.payload["recipientId"] = json!("someone else");
        assert!(from_push(snapshot, &event).is_none());
    }
}
