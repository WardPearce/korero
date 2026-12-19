//! `ServerAdministration.svelte` (server settings tabs) and `ChannelForm.svelte` (channel settings).

use crate::i18n::{t, t_with};
use gpui::{div, prelude::*, px, AnyElement, Context, Div, FontWeight, IntoElement};

use crate::app::{AdminTab, ChannelTab, KoreroApp, Modal, RoomView};
use crate::data::{ACCOUNTS, ROLES};
use crate::theme::{self, *};
use crate::ui::{self, Size, Variant};

/// Each tab and its label's translation key.
pub(super) const ADMIN_TABS: &[(AdminTab, &str)] = &[
    (AdminTab::Overview, "native.admin.tabs.overview"),
    (AdminTab::Users, "admin.tabs.users"),
    (AdminTab::Roles, "native.admin.tabs.roles"),
    (AdminTab::Metrics, "admin.tabs.metrics"),
    (AdminTab::Audit, "audit.label"),
    (AdminTab::Invitations, "native.admin.tabs.invitations"),
    (AdminTab::Emojis, "admin.tabs.emojis"),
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
            .child(ui::header_title(Some(&self.server_name()), t("audit.categories.server")))
            .child(ui::icon_button("admin-close", "x").on_click(cx.listener(|this, _, _, cx| this.show_room(RoomView::Chat, cx))));

        let tabs = div().flex().flex_wrap().gap(px(8.)).children(ADMIN_TABS.iter().map(|&(tab, key)| {
            let label = t(key);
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
                panel(t("native.admin.general"), t("admin.generalHint"))
                    .child(ui::field(
                        t("server.motd.label"),
                        ui::textarea(
                            "Welcome to Kōrero Dev! Be kind, keep voice channels on-topic, and check #Staff for moderation questions.",
                            "",
                            3,
                        ),
                    ))
                    .child(ui::hint_text(t("admin.motdHint")))
                    .child(ui::select_field("default-role", t("admin.defaultRole"), "Member"))
                    .child(ui::hint_text(t("admin.defaultRoleHint"))),
            )
            .child(
                panel(t("admin.voiceAndChat"), t("admin.voiceAndChatHint"))
                    .child(ui::select_field("bitrate", t("admin.defaultBitrate"), "64 kbps (Server configuration)"))
                    .child(ui::hint_text(t("admin.bitrateInherit")))
                    .child(ui::field(t("admin.maxAttachment"), ui::input("25", "")))
                    .child(ui::field(t("admin.afkTimeout"), ui::input("15", "")))
                    .child(ui::hint_text(
                        t("admin.afkTimeoutHint"),
                    )),
            )
            .child(
                panel(t("native.admin.appearance"), t("admin.appearanceHint"))
                    .child(ui::field(t("admin.banner"), ui::input("", "https://example.com/banner.jpg")))
                    .child(ui::hint_text(t("admin.bannerClear"))),
            )
            .child(div().flex().justify_end().child(ui::button("admin-save", Variant::Default, Size::Default).opacity(0.5).child(t("admin.saveSettings"))))
    }

    fn admin_roles(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let toolbar = div()
            .flex()
            .flex_wrap()
            .gap(px(8.))
            .child(div().flex_1().min_w(px(200.)).child(ui::input("", t("admin.searchRoles")).flex_row_reverse().child(ui::icon("search", 16., muted_foreground()))))
            .child(div().w(px(220.)).child(ui::select("role-filter", t("admin.anyPermission"))))
            .child(ui::button_with("create-role", Variant::Default, Some("plus"), t("admin.createRole")));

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
                                .child(ui::badge(if role.built_in { t("admin.builtIn") } else { t("admin.custom") }, !role.built_in))
                                .when(role.name == "Member", |this| this.child(ui::badge(t("admin.default"), true))),
                        )
                        .child(ui::hint_text(t_with("native.admin.members", &[("summary", &role.summary), ("members", &role.members)]))),
                )
                .child(
                    div()
                        .flex()
                        .gap(px(6.))
                        .when(role.name == "Owner", |this| this.child(ui::hint_text(t("admin.notEditable"))))
                        .when(role.name != "Owner", |this| {
                            this.child(ui::button_with(("role-edit", index), Variant::Outline, Some("pencil"), t("common.edit")))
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
                panel(t("audit.categories.role"), t("native.admin.builtInRolesCoverMost"))
                    .gap(px(0.))
                    .children(rows)
                    .child(div().pt(px(10.)).child(ui::hint_text("Showing 6 of 6 roles."))),
            )
            .child(
                panel(t("admin.createRoleTitle"), t("admin.createRoleHint"))
                    .child(ui::select_field("role-template", t("admin.template"), t("admin.templatePlaceholder")))
                    .child(ui::field(t("admin.roleName"), ui::input("", "")))
                    .child(self_checkbox_row(t("admin.badgeHidden"), false))
                    .child(ui::field(t("admin.talkPower"), ui::input("10", "")))
                    .child(ui::hint_text(
                        t("admin.talkPowerHint"),
                    ))
                    .child(permission_grid()),
            )
    }

    pub fn demo_channel_settings(&mut self, id: usize, cx: &mut Context<Self>) -> impl IntoElement {
        let channel = self.channel(id).clone();
        let parent = channel.parent.map(|p| self.channel(p).name.clone()).unwrap_or(t("native.admin.topLevel").into());

        let header = ui::workspace_header()
            .child(ui::heading_icon("pencil"))
            .child(ui::header_title(Some(&channel.name), t("native.admin.channelSettings")))
            .child(ui::icon_button("channel-close", "x").on_click(cx.listener(|this, _, _, cx| this.show_room(RoomView::Chat, cx))));

        let tabs = div().flex().gap(px(8.)).children([(ChannelTab::Overview, t("native.admin.overview")), (ChannelTab::Roles, t("audit.categories.role"))].map(|(tab, label)| {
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
                            t("native.admin.channelEmoji"),
                            ui::button("channel-emoji", Variant::Outline, Size::Icon).child(ui::emoji(channel.icon.as_ref().map(|i| i.as_ref()).unwrap_or("➕"), 16.)),
                        ).w(px(130.)))
                        .child(ui::field(t("native.admin.channelName"), ui::input(&channel.name, ""))),
                )
                .child(ui::field(t("native.admin.description"), ui::textarea(&channel.description, "", 2)))
                .child(ui::select_field("channel-parent", t("native.admin.parentChannel"), parent))
                .child(
                    div()
                        .flex()
                        .gap(px(12.))
                        .child(ui::field(t("metrics.capacity"), ui::input("", t("admin.unlimited"))))
                        .child(ui::field(t("native.admin.neededTalkPower"), ui::input("0", ""))),
                )
                .child(ui::hint_text(
                    t("channelForm.neededTalkPowerHint"),
                ))
                .child(ui::field(
                    if channel.password { t("native.admin.newPassword") } else { t("native.admin.channelPassword") },
                    ui::input("", if channel.password { t("channelForm.keepPassword") } else { t("common.optional") }),
                ))
                .when(channel.password, |this| this.child(self_checkbox_row(t("native.admin.removeChannelPassword"), false)))
                .child(ui::select_field("channel-bitrate", t("native.admin.voiceBitrate"), t("native.admin.serverDefault")))
                .child(ui::field(t("native.admin.backgroundImageUrl"), ui::input("", "https://example.com/background.jpg")))
                .child(ui::hint_text(t("channelForm.backgroundClear")))
                .child(
                    div()
                        .flex()
                        .justify_between()
                        .child(ui::button_with("channel-delete", Variant::Destructive, Some("trash-2"), t("native.admin.deleteChannel"))
                                .on_click(cx.listener(move |this, _, _, cx| this.open_modal(Modal::DeleteChannel(id), cx))))
                        .child(ui::button("channel-save", Variant::Default, Size::Default).child(t("native.admin.saveChannel"))),
                )
                .into_any_element(),
            ChannelTab::Roles => panel(
                t("native.admin.rolePermissions"),
                t("native.admin.overrideWhatEachRoleCan"),
            )
            .children(["Owner", "Admin", "Moderator", "Member", t("admin.templates.presenter"), t("admin.templates.listener")].iter().enumerate().map(|(i, role)| {
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .py(px(8.))
                    .border_b_1()
                    .border_color(border())
                    .child(div().font_weight(FontWeight::MEDIUM).child(*role))
                    .child(div().w(px(200.)).child(ui::select(("channel-role", i), if i < 2 { t("native.admin.fullAccess") } else { t("native.admin.inheritFromServer") })))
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
            t("admin.groups.access"),
            &[(t("native.admin.joinVoice"), true), (t("native.admin.speak"), true), (t("permissions.shareScreen"), true), (t("native.admin.camera"), true), (t("native.admin.whisper"), false), (t("native.admin.chat"), true), (t("metrics.attachments"), true)],
        ),
        (t("admin.groups.channels"), &[(t("permissions.createChannels"), false), (t("permissions.editChannels"), false), (t("permissions.removeChannels"), false), (t("native.admin.pinMessages"), false)]),
        (t("admin.groups.admin"), &[(t("native.admin.manageRoles"), false), (t("native.admin.manageSettings"), false), (t("permissions.ban"), false), (t("native.admin.viewAuditLog"), false)]),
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
        .child(div().flex_1().min_w(px(220.)).child(ui::input("", t("admin.searchUsersPlaceholder")).flex_row_reverse().child(ui::icon("search", 16., muted_foreground()))))
        .child(div().w(px(160.)).child(ui::select("user-role-filter", t("admin.allRoles"))))
        .child(div().w(px(160.)).child(ui::select("user-ban-filter", t("admin.anyStatus"))));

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
                                        this.child(ui::badge(t("admin.banned"), false).text_color(destructive()))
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
                    .child(ui::button(("add-role", index), Variant::Ghost, Size::Small).child(ui::icon("plus", 14., foreground())).child(t("native.admin.role")))
                    .child(ui::button(("badge", index), Variant::Ghost, Size::Small).child(t("native.admin.badge")))
                    .child(if account.banned {
                        ui::button(("unban", index), Variant::Outline, Size::Small).child(t("admin.unban"))
                    } else {
                        ui::button(("ban", index), Variant::Destructive, Size::Small).child(t("admin.ban"))
                    }),
            )
    });

    div()
        .flex()
        .flex_col()
        .gap(px(12.))
        .child(toolbar)
        .child(panel(t("admin.tabs.users"), t("admin.usersOnPage")).gap(px(0.)).children(rows))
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
            panel(t("metrics.connectedUsers"), t("metrics.connectedUsersHint")).child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(8.))
                    .child(stat(t("metrics.usersOnline"), "12", ""))
                    .child(stat(t("audit.categories.connection"), "15", ""))
                    .child(stat(t("metrics.voiceChannels"), "4", ""))
                    .child(stat(t("metrics.capacity"), "12%", "of 128")),
            ),
        )
        .child(
            panel(t("metrics.bandwidth"), t("metrics.bandwidthHint")).child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(8.))
                    .child(stat(t("metrics.inbound"), "1.8 Mbit/s", ""))
                    .child(stat(t("metrics.outbound"), "6.2 Mbit/s", ""))
                    .child(stat(t("metrics.transports"), "22", ""))
                    .child(stat(t("metrics.outboundCapacity"), "6%", "of 100 Mbit/s")),
            ),
        )
        .child(
            panel(t("metrics.storage"), t("metrics.storageHint"))
                .child(meter(t("audit.categories.message"), "18,204", 0.18))
                .child(meter(t("metrics.attachments"), "1.2 GiB of 10 GiB", 0.12))
                .child(meter(t("metrics.hostedAccounts"), "128 of 500 accounts", 0.26))
                .child(meter(t("metrics.customEmojis"), "42 of 200 items", 0.21))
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
                .child(div().flex_1().min_w(px(200.)).child(ui::input("", t("native.admin.searchAuditLog"))))
                .child(div().w(px(180.)).child(ui::select("audit-category", t("native.admin.allCategories")))),
        )
        .child(panel(t("audit.label"), t("native.admin.moderationAndConfigurationChangesOn")).gap(px(0.)).children(entries.iter().map(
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
    let invites = [("Book club friends", "3 of 10 uses", t("admin.status.active")), ("Weekend LAN", "10 of 10 uses", t("admin.status.exhausted")), ("Old link", "1 use", t("admin.status.expired"))];
    div()
        .flex()
        .flex_col()
        .gap(px(12.))
        .child(
            panel(t("admin.createInvitationTitle"), t("native.admin.invitationLinksLetPeopleJoin"))
                .child(ui::field(t("native.admin.label"), ui::input("", t("common.optional"))))
                .child(
                    div()
                        .flex()
                        .gap(px(12.))
                        .child(ui::field(t("native.admin.maximumUses"), ui::input("", t("admin.unlimited"))))
                        .child(ui::select_field("invite-expiry", t("native.admin.expires"), t("native.admin.in7Days"))),
                )
                .child(ui::select_field("invite-role", t("native.admin.role"), "Member"))
                .child(div().flex().justify_end().child(ui::button_with("invite-create", Variant::Default, Some("user-plus"), t("admin.createInvitation")))),
        )
        .child(
            panel(t("admin.existingInvitations"), "")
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
                                .child(ui::button_with(("invite-copy", index), Variant::Outline, Some("copy"), t("admin.copyLink")))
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
            panel(t("admin.emojis.upload"), t("native.admin.pngGifOrWebpEmojis"))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(px(8.))
                        .child(ui::field(t("admin.emojis.name"), ui::input("", t("native.admin.eGPartyKiwi"))).w(px(240.)))
                        .child(ui::select_field("emoji-kind", t("admin.emojis.kind"), t("admin.emojis.kindEmoji")).w(px(160.))),
                )
                .child(div().flex().gap(px(8.)).child(ui::button_with("emoji-upload", Variant::Outline, Some("upload"), t("native.admin.chooseImage")))),
        )
        .child(panel(t("admin.emojis.emojis"), "42 of 200 items").child(div().flex().flex_wrap().gap(px(8.)).children(emojis.iter().map(|name| {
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
