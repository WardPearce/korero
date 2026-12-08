//! Static sample data so every page has something realistic to show. Nothing here talks to a
//! server; it stands in for the snapshots the Svelte client receives over its WebSocket.

pub struct Server {
    pub name: &'static str,
    pub connected: bool,
    pub subtitle: Option<&'static str>,
}

pub const SERVERS: &[Server] = &[
    Server { name: "Kōrero Dev", connected: true, subtitle: None },
    Server { name: "Friends & Whānau", connected: true, subtitle: None },
    Server { name: "Gaming Night", connected: false, subtitle: Some("Select to connect") },
    Server { name: "Book Club", connected: false, subtitle: None },
];

pub struct Member {
    pub name: &'static str,
    pub role: Option<&'static str>,
    pub badge: Option<&'static str>,
    pub speaking: bool,
    pub muted: bool,
    pub deafened: bool,
    pub afk: Option<&'static str>,
    pub sharing_screen: bool,
    pub talk_request: bool,
}

const fn member(name: &'static str) -> Member {
    Member {
        name,
        role: None,
        badge: None,
        speaking: false,
        muted: false,
        deafened: false,
        afk: None,
        sharing_screen: false,
        talk_request: false,
    }
}

pub struct Channel {
    pub id: usize,
    pub parent: Option<usize>,
    pub name: &'static str,
    pub icon: Option<&'static str>,
    pub description: &'static str,
    pub password: bool,
    pub members: Vec<Member>,
}

pub fn channels() -> Vec<Channel> {
    vec![
        Channel {
            id: 0,
            parent: None,
            name: "Lobby",
            icon: Some("🏠"),
            description: "Hang out, say kia ora, and find people to play with.",
            password: false,
            members: vec![
                Member { role: Some("Owner"), speaking: true, ..member("Aroha Ngata") },
                Member { muted: true, ..member("Tama Wiremu") },
                Member { role: Some("Moderator"), sharing_screen: true, ..member("Ward") },
            ],
        },
        Channel {
            id: 1,
            parent: Some(0),
            name: "Games",
            icon: Some("🎮"),
            description: "Voice for whoever is gaming right now.",
            password: false,
            members: vec![
                Member { afk: Some("brb, dinner"), ..member("Mere Tūhoe") },
                Member { deafened: true, muted: true, ..member("Sam Carter") },
            ],
        },
        Channel {
            id: 2,
            parent: Some(1),
            name: "Strategy room",
            icon: None,
            description: "Planning for the weekend tournament.",
            password: true,
            members: vec![],
        },
        Channel {
            id: 3,
            parent: Some(0),
            name: "Quiet corner",
            icon: Some("📚"),
            description: "Co-working and study. Keep it low.",
            password: false,
            members: vec![Member { talk_request: true, ..member("Hemi Parata") }],
        },
        Channel {
            id: 4,
            parent: None,
            name: "Music",
            icon: Some("🎵"),
            description: "Queue songs with /play.",
            password: false,
            members: vec![Member { badge: Some("Bot"), speaking: true, ..member("DJ Kiwi") }],
        },
        Channel {
            id: 5,
            parent: None,
            name: "Staff",
            icon: Some("🛡️"),
            description: "Moderators only.",
            password: true,
            members: vec![],
        },
        Channel {
            id: 6,
            parent: None,
            name: "AFK",
            icon: Some("💤"),
            description: "Idle members land here.",
            password: false,
            members: vec![],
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

