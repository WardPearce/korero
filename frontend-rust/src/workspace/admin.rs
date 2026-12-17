//! `ServerAdministration.svelte` (server settings tabs) and `ChannelForm.svelte` (channel settings).

use gpui::{div, prelude::*, px, AnyElement, Context, Div, FontWeight, IntoElement};

use crate::app::{AdminTab, ChannelTab, KoreroApp, Modal, RoomView};
use crate::data::{ACCOUNTS, ROLES};
use crate::theme::{self, *};
use crate::ui::{self, Size, Variant};

pub(super) const ADMIN_TABS: &[(AdminTab, &str)] = &[
    (AdminTab::Overview, "Overview"),
    (AdminTab::Users, "Users"),
    (AdminTab::Roles, "Roles"),
    (AdminTab::Metrics, "Metrics"),
    (AdminTab::Audit, "Audit log"),
    (AdminTab::Invitations, "Invitations"),
    (AdminTab::Emojis, "Emojis & stickers"),
];

/// `.admin-panel`: a bordered section with a heading and hint.
pub(super) fn panel(title: &str, hint: &str) -> Div {
    ui::card()
        .gap(px(12.))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(div().font_weight(FontWeight::SEMIBOLD).child(title.to_string()))
                .when(!hint.is_empty(), |this| this.child(ui::hint_text(hint.to_string()))),
        )
}

pub(super) fn scroll_workspace(id: &'static str) -> gpui::Stateful<Div> {
    div()
        .id(id)
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .gap(ui_gap())
        .p(ui_gap())
}

impl KoreroApp {
    pub fn demo_server_settings(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let header = ui::workspace_header()
            .child(ui::heading_icon("settings-2"))
            .child(ui::header_title(Some(&self.server_name()), "Server settings"))
            .child(ui::icon_button("admin-close", "x").on_click(cx.listener(|this, _, _, cx| this.show_room(RoomView::Chat, cx))));

        let tabs = div().flex().flex_wrap().gap(px(8.)).children(ADMIN_TABS.iter().map(|&(tab, label)| {
            ui::toggle_button(gpui::SharedString::from(format!("admin-tab-{label}")), self.admin_tab == tab, label)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.admin_tab = tab;
                    cx.notify();
                }))
        }));

        let content: AnyElement = match self.admin_tab {
            AdminTab::Overview => self.admin_overview().into_any_element(),
            AdminTab::Users => admin_users().into_any_element(),
            AdminTab::Roles => self.admin_roles(cx).into_any_element(),
            AdminTab::Metrics => admin_metrics().into_any_element(),
            AdminTab::Audit => admin_audit().into_any_element(),
            AdminTab::Invitations => admin_invitations().into_any_element(),
            AdminTab::Emojis => admin_emojis().into_any_element(),
        };

        div()
            .flex()
            .flex_col()
            .size_full()
            .child(header)
            .child(scroll_workspace("admin-scroll").child(tabs).child(content))
    }

    fn admin_overview(&self) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(
                panel("General", "What members see when they connect, and the role new accounts start with.")
                    .child(ui::field(
                        "Message of the day",
                        ui::textarea(
                            "Welcome to Kōrero Dev! Be kind, keep voice channels on-topic, and check #Staff for moderation questions.",
                            "",
                            3,
                        ),
                    ))
                    .child(ui::hint_text("Appears above the chat for connected members."))
                    .child(ui::select_field("default-role", "Default role for new members", "Member"))
                    .child(ui::hint_text("New accounts get this role when they register.")),
            )
            .child(
                panel("Voice and chat", "Defaults for voice quality and file uploads.")
                    .child(ui::select_field("bitrate", "Default voice bitrate", "64 kbps (Server configuration)"))
                    .child(ui::hint_text("Used by voice channels that inherit the default."))
                    .child(ui::field("Maximum chat attachment size (MiB)", ui::input("25", "")))
                    .child(ui::field("AFK inactive timer (minutes)", ui::input("15", "")))
                    .child(ui::hint_text(
                        "People in a voice channel who don’t speak or interact for this long are marked AFK. Set to 0 to turn it off.",
                    )),
            )
            .child(
                panel("Appearance", "The image shown at the top of the channel list.")
                    .child(ui::field("Banner image URL", ui::input("", "https://example.com/banner.jpg")))
                    .child(ui::hint_text("Clear the URL to remove the banner.")),
            )
            .child(div().flex().justify_end().child(ui::button("admin-save", Variant::Default, Size::Default).opacity(0.5).child("Save settings")))
    }

    fn admin_roles(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let toolbar = div()
            .flex()
            .flex_wrap()
            .gap(px(8.))
            .child(div().flex_1().min_w(px(200.)).child(ui::input("", "Search roles").flex_row_reverse().child(ui::icon("search", 16., muted_foreground()))))
            .child(div().w(px(220.)).child(ui::select("role-filter", "Any permission")))
            .child(ui::button_with("create-role", Variant::Default, Some("plus"), "Create role"));

        let rows = ROLES.iter().enumerate().map(|(index, role)| {
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(px(8.))
                .py(px(10.))
                .border_b_1()
                .border_color(border())
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.))
                                .child(div().font_weight(FontWeight::SEMIBOLD).child(role.name))
                                .child(ui::badge(if role.built_in { "Built-in" } else { "Custom" }, !role.built_in))
                                .when(role.name == "Member", |this| this.child(ui::badge("Default", true))),
                        )
                        .child(ui::hint_text(format!("{} · {} members", role.summary, role.members))),
                )
                .child(
                    div()
                        .flex()
                        .gap(px(6.))
                        .when(role.name == "Owner", |this| this.child(ui::hint_text("Not editable")))
                        .when(role.name != "Owner", |this| {
                            this.child(ui::button_with(("role-edit", index), Variant::Outline, Some("pencil"), "Edit"))
                        })
                        .when(!role.built_in, |this| {
                            this.child(
                                ui::button(("role-delete", index), Variant::Destructive, Size::Icon)
                                    .child(ui::icon("trash-2", 16., destructive())),
                            )
                        }),
                )
        });

        let _ = cx;
        div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(toolbar)
            .child(
                panel("Roles", "Built-in roles cover most servers. Custom roles let you fine-tune permissions.")
                    .gap(px(0.))
                    .children(rows)
                    .child(div().pt(px(10.)).child(ui::hint_text("Showing 6 of 6 roles."))),
            )
            .child(
                panel("Create a role", "Start from a template or pick permissions yourself.")
                    .child(ui::select_field("role-template", "Start from a template", "Choose a template (optional)"))
                    .child(ui::field("Role name", ui::input("", "")))
                    .child(self_checkbox_row("Do not display", false))
                    .child(ui::field("Talk power", ui::input("10", "")))
                    .child(ui::hint_text(
                        "Members can speak in channels whose needed talk power is at most the highest talk power among their roles (0 to 1000).",
                    ))
                    .child(permission_grid()),
            )
    }

    pub fn demo_channel_settings(&mut self, id: usize, cx: &mut Context<Self>) -> impl IntoElement {
        let channel = self.channel(id).clone();
        let parent = channel.parent.map(|p| self.channel(p).name.clone()).unwrap_or("Top level".into());

        let header = ui::workspace_header()
            .child(ui::heading_icon("pencil"))
            .child(ui::header_title(Some(&channel.name), "Channel settings"))
            .child(ui::icon_button("channel-close", "x").on_click(cx.listener(|this, _, _, cx| this.show_room(RoomView::Chat, cx))));

        let tabs = div().flex().gap(px(8.)).children([(ChannelTab::Overview, "Overview"), (ChannelTab::Roles, "Roles")].map(|(tab, label)| {
            ui::toggle_button(gpui::SharedString::from(format!("channel-tab-{label}")), self.channel_tab == tab, label).on_click(
                cx.listener(move |this, _, _, cx| {
                    this.channel_tab = tab;
                    cx.notify();
                }),
            )
        }));

        let form: AnyElement = match self.channel_tab {
            ChannelTab::Overview => div()
                .flex()
                .flex_col()
                .gap(px(12.))
                .child(
                    div()
                        .flex()
                        .gap(px(8.))
                        .items_end()
                        .child(ui::field(
                            "Channel emoji",
                            ui::button("channel-emoji", Variant::Outline, Size::Icon).child(ui::emoji(channel.icon.as_ref().map(|i| i.as_ref()).unwrap_or("➕"), 16.)),
                        ).w(px(130.)))
                        .child(ui::field("Channel name", ui::input(&channel.name, ""))),
                )
                .child(ui::field("Description", ui::textarea(&channel.description, "", 2)))
                .child(ui::select_field("channel-parent", "Parent channel", parent))
                .child(
                    div()
                        .flex()
                        .gap(px(12.))
                        .child(ui::field("Capacity", ui::input("", "Unlimited")))
                        .child(ui::field("Needed talk power", ui::input("0", ""))),
                )
                .child(ui::hint_text(
                    "Members need at least this much talk power from their roles to speak here. 0 lets everyone who may speak talk.",
                ))
                .child(ui::field(
                    if channel.password { "New password" } else { "Channel password" },
                    ui::input("", if channel.password { "Leave blank to keep current password" } else { "Optional" }),
                ))
                .when(channel.password, |this| this.child(self_checkbox_row("Remove channel password", false)))
                .child(ui::select_field("channel-bitrate", "Voice bitrate", "Server default"))
                .child(ui::field("Background image URL", ui::input("", "https://example.com/background.jpg")))
                .child(ui::hint_text("Clear the URL to remove the background."))
                .child(
                    div()
                        .flex()
                        .justify_between()
                        .child(ui::button_with("channel-delete", Variant::Destructive, Some("trash-2"), "Delete channel")
                                .on_click(cx.listener(move |this, _, _, cx| this.open_modal(Modal::DeleteChannel(id), cx))))
                        .child(ui::button("channel-save", Variant::Default, Size::Default).child("Save channel")),
                )
                .into_any_element(),
            ChannelTab::Roles => panel(
                "Role permissions",
                "Override what each role can do in this channel. Unset permissions inherit the server role.",
            )
            .children(["Owner", "Admin", "Moderator", "Member", "Presenter", "Listener"].iter().enumerate().map(|(i, role)| {
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .py(px(8.))
                    .border_b_1()
                    .border_color(border())
                    .child(div().font_weight(FontWeight::MEDIUM).child(*role))
                    .child(div().w(px(200.)).child(ui::select(("channel-role", i), if i < 2 { "Full access" } else { "Inherit from server" })))
            }))
            .into_any_element(),
        };

        div()
            .flex()
            .flex_col()
            .size_full()
            .child(header)
            .child(scroll_workspace("channel-form").child(tabs).child(form))
    }
}

/// A static (not stateful) checkbox row, for forms whose state we don't track.
fn self_checkbox_row(label: &str, checked: bool) -> Div {
    div().child(ui::checkbox(gpui::SharedString::from(format!("static-{label}")), label.to_string(), checked))
}

fn permission_grid() -> impl IntoElement {
    let groups: &[(&str, &[(&str, bool)])] = &[
        (
            "Channel access and voice",
            &[("Join voice", true), ("Speak", true), ("Share screen", true), ("Camera", true), ("Whisper", false), ("Chat", true), ("Attachments", true)],
        ),
        ("Channel management", &[("Create channels", false), ("Edit channels", false), ("Delete channels", false), ("Pin messages", false)]),
        ("Server administration", &[("Manage roles", false), ("Manage settings", false), ("Ban members", false), ("View audit log", false)]),
    ];
    div().flex().flex_col().gap(px(12.)).children(groups.iter().map(|(title, perms)| {
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(div().text_size(text_small()).font_weight(FontWeight::SEMIBOLD).child(*title))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(8.))
                    .p(px(8.))
                    .rounded(radius_md())
                    .border_1()
                    .border_color(border())
                    .children(perms.iter().map(|(name, on)| div().w(px(190.)).child(self_checkbox_row(name, *on)))),
            )
    }))
}

fn admin_users() -> impl IntoElement {
    let toolbar = div()
        .flex()
        .flex_wrap()
        .gap(px(8.))
        .child(div().flex_1().min_w(px(220.)).child(ui::input("", "Search name or ID").flex_row_reverse().child(ui::icon("search", 16., muted_foreground()))))
        .child(div().w(px(160.)).child(ui::select("user-role-filter", "All roles")))
        .child(div().w(px(160.)).child(ui::select("user-ban-filter", "Any status")));

    let rows = ACCOUNTS.iter().enumerate().map(|(index, account)| {
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap(px(8.))
            .py(px(8.))
            .border_b_1()
            .border_color(border())
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(ui::avatar(account.name, 32., false, false))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(6.))
                                    .child(div().font_weight(FontWeight::SEMIBOLD).child(account.name))
                                    .when(account.banned, |this| {
                                        this.child(ui::badge("Banned", false).text_color(destructive()))
                                    }),
                            )
                            .child(div().text_size(text_caption()).text_color(muted_foreground()).font_family("monospace").child(account.id)),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(4.))
                    .children(account.roles.iter().map(|role| {
                        ui::badge(*role, true).flex().items_center().gap(px(2.)).child(ui::icon("x", 12., muted_foreground()))
                    }))
                    .child(ui::button(("add-role", index), Variant::Ghost, Size::Small).child(ui::icon("plus", 14., foreground())).child("Role"))
                    .child(ui::button(("badge", index), Variant::Ghost, Size::Small).child("Badge"))
                    .child(if account.banned {
                        ui::button(("unban", index), Variant::Outline, Size::Small).child("Unban")
                    } else {
                        ui::button(("ban", index), Variant::Destructive, Size::Small).child("Ban")
                    }),
            )
    });

    div()
        .flex()
        .flex_col()
        .gap(px(12.))
        .child(toolbar)
        .child(panel("Users", "Users on this page").gap(px(0.)).children(rows))
}

fn stat(label: &str, value: &str, hint: &str) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(2.))
        .flex_1()
        .min_w(px(150.))
        .p(px(12.))
        .rounded(radius_md())
        .border_1()
        .border_color(border())
        .bg(background())
        .child(div().text_size(text_small()).text_color(muted_foreground()).child(label.to_string()))
        .child(div().text_size(px(21.)).font_weight(FontWeight::SEMIBOLD).child(value.to_string()))
        .when(!hint.is_empty(), |this| this.child(div().text_size(text_caption()).text_color(muted_foreground()).child(hint.to_string())))
}

fn meter(label: &str, used: &str, fraction: f32) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(6.))
        .child(
            div()
                .flex()
                .justify_between()
                .text_size(text_small())
                .child(label.to_string())
                .child(div().text_color(muted_foreground()).child(used.to_string())),
        )
        .child(ui::progress(fraction))
}

fn admin_metrics() -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .gap(px(12.))
        .child(ui::hint_text("Updated 9:31:04 AM · refreshes every 10 seconds"))
        .child(
            panel("Connected users", "One account can be connected from several devices.").child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(8.))
                    .child(stat("Users online", "12", ""))
                    .child(stat("Connections", "15", ""))
                    .child(stat("Voice channels", "4", ""))
                    .child(stat("Capacity", "12%", "of 128")),
            ),
        )
        .child(
            panel("Bandwidth", "Live voice, camera and screen share traffic.").child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(8.))
                    .child(stat("Inbound", "1.8 Mbit/s", ""))
                    .child(stat("Outbound", "6.2 Mbit/s", ""))
                    .child(stat("Media transports", "22", ""))
                    .child(stat("Outbound capacity", "6%", "of 100 Mbit/s")),
            ),
        )
        .child(
            panel("Storage", "Usage against the storage budgets in the server configuration.")
                .child(meter("Messages", "18,204", 0.18))
                .child(meter("Attachments", "1.2 GiB of 10 GiB", 0.12))
                .child(meter("Hosted accounts", "128 of 500 accounts", 0.26))
                .child(meter("Custom emojis and stickers", "42 of 200 items", 0.21))
                .child(ui::hint_text("Database 48 MiB")),
        )
}

fn admin_audit() -> impl IntoElement {
    let entries = [
        ("Aroha Ngata", "changed server settings", "9:28 AM", "settings-2"),
        ("Ward", "gave Mere Tūhoe the Moderator role", "9:12 AM", "shield-check"),
        ("Ward", "created channel Strategy room", "Yesterday", "plus"),
        ("Mere Tūhoe", "banned Spam Account", "Yesterday", "ban"),
        ("Aroha Ngata", "created an invitation", "Mon", "user-plus"),
    ];
    div()
        .flex()
        .flex_col()
        .gap(px(12.))
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap(px(8.))
                .child(div().flex_1().min_w(px(200.)).child(ui::input("", "Search the audit log")))
                .child(div().w(px(180.)).child(ui::select("audit-category", "All categories"))),
        )
        .child(panel("Audit log", "Moderation and configuration changes on this server.").gap(px(0.)).children(entries.iter().map(
            |(who, what, when, icon)| {
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .py(px(10.))
                    .border_b_1()
                    .border_color(border())
                    .child(ui::heading_icon(icon))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(div().flex().gap(px(4.)).child(div().font_weight(FontWeight::SEMIBOLD).child(*who)).child(*what)),
                    )
                    .child(div().text_size(text_caption()).text_color(muted_foreground()).child(*when))
            },
        )))
}

fn admin_invitations() -> impl IntoElement {
    let invites = [("Book club friends", "3 of 10 uses", "Active"), ("Weekend LAN", "10 of 10 uses", "Out of uses"), ("Old link", "1 use", "Expired")];
    div()
        .flex()
        .flex_col()
        .gap(px(12.))
        .child(
            panel("Create an invitation", "Invitation links let people join without the server password.")
                .child(ui::field("Label", ui::input("", "Optional")))
                .child(
                    div()
                        .flex()
                        .gap(px(12.))
                        .child(ui::field("Maximum uses", ui::input("", "Unlimited")))
                        .child(ui::select_field("invite-expiry", "Expires", "In 7 days")),
                )
                .child(ui::select_field("invite-role", "Role", "Member"))
                .child(div().flex().justify_end().child(ui::button_with("invite-create", Variant::Default, Some("user-plus"), "Create invitation"))),
        )
        .child(
            panel("Existing invitations", "")
                .gap(px(0.))
                .children(invites.iter().enumerate().map(|(index, (label, uses, status))| {
                    let color = if *status == "Active" { success() } else { muted_foreground() };
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .justify_between()
                        .gap(px(8.))
                        .py(px(10.))
                        .border_b_1()
                        .border_color(border())
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .child(div().font_weight(FontWeight::SEMIBOLD).child(*label))
                                .child(ui::hint_text(*uses)),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.))
                                .child(div().text_size(text_small()).text_color(color).child(*status))
                                .child(ui::button_with(("invite-copy", index), Variant::Outline, Some("copy"), "Copy link"))
                                .child(ui::button(("invite-revoke", index), Variant::Destructive, Size::Icon).child(ui::icon("trash-2", 16., destructive()))),
                        )
                })),
        )
}

fn admin_emojis() -> impl IntoElement {
    let emojis = ["party_kiwi", "pounamu", "haka", "tui", "pōhutukawa", "kumara", "hāngī", "waka"];
    div()
        .flex()
        .flex_col()
        .gap(px(12.))
        .child(
            panel("Upload", "PNG, GIF or WebP. Emojis appear inline in messages; stickers are sent on their own.")
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(px(8.))
                        .child(ui::field("Name", ui::input("", "e.g. party_kiwi")).w(px(240.)))
                        .child(ui::select_field("emoji-kind", "Kind", "Emoji").w(px(160.))),
                )
                .child(div().flex().gap(px(8.)).child(ui::button_with("emoji-upload", Variant::Outline, Some("upload"), "Choose image"))),
        )
        .child(panel("Emojis", "42 of 200 items").child(div().flex().flex_wrap().gap(px(8.)).children(emojis.iter().map(|name| {
            div()
                .flex()
                .flex_col()
                .items_center()
                .gap(px(6.))
                .w(px(96.))
                .p(px(8.))
                .rounded(radius_md())
                .border_1()
                .border_color(border())
                .bg(background())
                .child(div().size(px(36.)).rounded(radius_sm()).bg(theme::mix(accent(), 0.35, card())))
                .child(div().w_full().truncate().text_center().text_size(text_caption()).child(format!(":{name}:")))
        }))))
}
