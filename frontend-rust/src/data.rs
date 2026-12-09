//! The view models the workspace renders, plus static sample data for `--demo` and `--view`.
//!
//! Live servers fill the same types from their snapshots (`state::live`), so the views draw both
//! the same way. The sample data stands in for what a server would send, and is only used in demo
//! mode. Chat, contacts and administration still show sample data in every mode until those
//! features are connected.

use gpui::SharedString;

/// A row in the server rail.
pub struct Server {
    pub name: SharedString,
    pub connected: bool,
    pub subtitle: Option<SharedString>,
}

pub const SERVERS: &[(&str, bool, Option<&str>)] = &[
    ("Kōrero Dev", true, None),
    ("Friends & Whānau", true, None),
    ("Gaming Night", false, Some("Select to connect")),
    ("Book Club", false, None),
];

pub fn demo_servers() -> Vec<Server> {
    SERVERS
        .iter()
        .map(|(name, connected, subtitle)| Server { name: SharedString::new_static(name), connected: *connected, subtitle: subtitle.map(SharedString::new_static) })
        .collect()
}

#[derive(Clone)]
pub struct Member {
    pub name: SharedString,
    pub role: Option<SharedString>,
    pub badge: Option<SharedString>,
    pub speaking: bool,
    pub muted: bool,
    pub deafened: bool,
    pub afk: Option<SharedString>,
    pub sharing_screen: bool,
    pub talk_request: bool,
    /// The server's connection ID in live mode, to find our own row.
    pub connection_id: Option<String>,
    /// The member's account in live mode, for per-person volume.
    pub account_id: Option<String>,
}

const fn member(name: &'static str) -> Member {
    Member {
        name: SharedString::new_static(name),
        role: None,
        badge: None,
        speaking: false,
        muted: false,
        deafened: false,
        afk: None,
        sharing_screen: false,
        talk_request: false,
        connection_id: None,
        account_id: None,
    }
}

const fn some(text: &'static str) -> Option<SharedString> {
    Some(SharedString::new_static(text))
}

/// A channel in the tree. `id` and `parent` index `KoreroApp::channels`; `remote_id` is the
/// server's channel ID for live channels.
#[derive(Clone)]
pub struct Channel {
    pub id: usize,
    pub parent: Option<usize>,
    pub name: SharedString,
    pub icon: Option<SharedString>,
    pub description: SharedString,
    pub password: bool,
    pub members: Vec<Member>,
    pub remote_id: Option<String>,
}

pub fn channels() -> Vec<Channel> {
    vec![
        Channel {
            id: 0,
            parent: None,
            name: "Lobby".into(),
            icon: Some("🏠".into()),
            description: "Hang out, say kia ora, and find people to play with.".into(),
            password: false,
            members: vec![
                Member { role: some("Owner"), speaking: true, ..member("Aroha Ngata") },
                Member { muted: true, ..member("Tama Wiremu") },
                Member { role: some("Moderator"), sharing_screen: true, ..member("Ward") },
            ],
            remote_id: None,
        },
        Channel {
            id: 1,
            parent: Some(0),
            name: "Games".into(),
            icon: Some("🎮".into()),
            description: "Voice for whoever is gaming right now.".into(),
            password: false,
            members: vec![
                Member { afk: some("brb, dinner"), ..member("Mere Tūhoe") },
                Member { deafened: true, muted: true, ..member("Sam Carter") },
            ],
            remote_id: None,
        },
        Channel {
            id: 2,
            parent: Some(1),
            name: "Strategy room".into(),
            icon: None,
            description: "Planning for the weekend tournament.".into(),
            password: true,
            members: vec![],
            remote_id: None,
        },
        Channel {
            id: 3,
            parent: Some(0),
            name: "Quiet corner".into(),
            icon: Some("📚".into()),
            description: "Co-working and study. Keep it low.".into(),
            password: false,
            members: vec![Member { talk_request: true, ..member("Hemi Parata") }],
            remote_id: None,
        },
        Channel {
            id: 4,
            parent: None,
            name: "Music".into(),
            icon: Some("🎵".into()),
            description: "Queue songs with /play.".into(),
            password: false,
            members: vec![Member { badge: some("Bot"), speaking: true, ..member("DJ Kiwi") }],
            remote_id: None,
        },
        Channel {
            id: 5,
            parent: None,
            name: "Staff".into(),
            icon: Some("🛡️".into()),
            description: "Moderators only.".into(),
            password: true,
            members: vec![],
            remote_id: None,
        },
        Channel {
            id: 6,
            parent: None,
            name: "AFK".into(),
            icon: Some("💤".into()),
            description: "Idle members land here.".into(),
            password: false,
            members: vec![],
            remote_id: None,
        },
    ]
}

pub struct Reaction {
    pub emoji: &'static str,
    pub count: u32,
    pub mine: bool,
}

pub struct Message {
    pub author: &'static str,
    pub time: &'static str,
    pub text: &'static str,
    pub reply_to: Option<(&'static str, &'static str)>,
    pub reactions: Vec<Reaction>,
    pub pinned: bool,
    pub mentions_me: bool,
    pub attachment: Option<&'static str>,
}

const fn msg(author: &'static str, time: &'static str, text: &'static str) -> Message {
    Message {
        author,
        time,
        text,
        reply_to: None,
        reactions: Vec::new(),
        pinned: false,
        mentions_me: false,
        attachment: None,
    }
}

pub fn messages() -> Vec<Message> {
    vec![
        Message { pinned: true, ..msg("Aroha Ngata", "9:02 AM", "Kia ora koutou! Voice is back up after the server move. Let me know if anything sounds off.") },
        msg("Tama Wiremu", "9:05 AM", "Sounds crisp on my end."),
        msg("Tama Wiremu", "9:05 AM", "The new noise suppression is way better too."),
        Message {
            reply_to: Some(("Aroha Ngata", "Voice is back up after the server move.")),
            reactions: vec![
                Reaction { emoji: "🎉", count: 4, mine: true },
                Reaction { emoji: "❤️", count: 2, mine: false },
            ],
            ..msg("Mere Tūhoe", "9:11 AM", "Nice work! Did the channel passwords carry over?")
        },
        Message {
            mentions_me: true,
            ..msg("Aroha Ngata", "9:14 AM", "@Ward can you double-check the Staff channel permissions when you get a sec?")
        },
        Message {
            attachment: Some("tournament-bracket.png"),
            ..msg("Sam Carter", "9:20 AM", "Bracket for Saturday. Strategy room is password protected, ask a mod for it.")
        },
        msg("Ward", "9:23 AM", "On it. Also shared my screen in Lobby if anyone wants to see the new admin metrics."),
        Message {
            reactions: vec![Reaction { emoji: "👀", count: 3, mine: false }],
            ..msg("Hemi Parata", "9:24 AM", "See you in voice.")
        },
    ]
}

pub struct Contact {
    pub name: &'static str,
    pub online: bool,
    pub unread: u32,
    pub blocked: bool,
}

pub const CONTACTS: &[Contact] = &[
    Contact { name: "Aroha Ngata", online: true, unread: 2, blocked: false },
    Contact { name: "Mere Tūhoe", online: false, unread: 0, blocked: false },
    Contact { name: "Spam Account", online: false, unread: 0, blocked: true },
];

pub fn direct_messages() -> Vec<Message> {
    vec![
        msg("Aroha Ngata", "8:40 AM", "Hey! Got a minute to verify safety codes before the meeting?"),
        msg("Ward", "8:42 AM", "Yep, comparing now. Mine reads 4821 0937 5512."),
        msg("Aroha Ngata", "8:43 AM", "Matches. Verified on my side."),
        msg("Aroha Ngata", "8:44 AM", "Can you send me the invitation link for the book club server?"),
    ]
}

pub struct Role {
    pub name: &'static str,
    pub built_in: bool,
    pub summary: &'static str,
    pub members: u32,
}

pub const ROLES: &[Role] = &[
    Role { name: "Owner", built_in: true, summary: "All permissions", members: 1 },
    Role { name: "Admin", built_in: true, summary: "All permissions", members: 2 },
    Role { name: "Moderator", built_in: true, summary: "14 of 22 permissions", members: 4 },
    Role { name: "Member", built_in: true, summary: "8 of 22 permissions", members: 118 },
    Role { name: "Presenter", built_in: false, summary: "10 of 22 permissions", members: 3 },
    Role { name: "Listener", built_in: false, summary: "3 of 22 permissions", members: 9 },
];

pub struct Account {
    pub name: &'static str,
    pub id: &'static str,
    pub roles: &'static [&'static str],
    pub banned: bool,
}

pub const ACCOUNTS: &[Account] = &[
    Account { name: "Aroha Ngata", id: "k1a9…f3e2", roles: &["Owner"], banned: false },
    Account { name: "Ward", id: "k7c2…09ab", roles: &["Admin", "Moderator"], banned: false },
    Account { name: "Tama Wiremu", id: "k3d1…77c0", roles: &["Member"], banned: false },
    Account { name: "Mere Tūhoe", id: "k8e0…12fd", roles: &["Moderator"], banned: false },
    Account { name: "Spam Account", id: "k0ff…dead", roles: &["Member"], banned: true },
];

