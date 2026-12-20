import type { Account } from "../modules/auth";
import type { Request } from "../protocol";
import { fail } from "../security/errors";
import type { Realtime } from ".";
import { snapshot } from "./snapshot";
import type { Peer } from "./types";

type MediaRequest = Extract<Request, { type: `media.${string}` }>;
const isMediaRequest = (request: Request): request is MediaRequest => request.type.startsWith("media.");

/**
 * Routes an authenticated connection's WebSocket request to the service that handles it.
 * Requests without a reply payload answer with `{}`.
 */
export async function handleRequest(realtime: Realtime, peer: Peer, actor: Account, request: Request): Promise<unknown> {
  const { hub, channels, channelPermissions, moderation, talkPower, roles, administration, history, messages, emojis, direct, activities } = realtime;
  if (request.type === "media.key") return realtime.voiceMedia.relayKeys(peer, request.payload);
  if (isMediaRequest(request)) return realtime.voiceMedia.handle(peer, actor, request);
  const { auth } = hub;
  switch (request.type) {
    // Connection
    case "connection.renew": {
      const session = auth.consumeTicket(request.payload.ticket);
      if (session.id !== peer.session!.id) fail("AUTH_FAILED");
      peer.session = session;
      return { expiresAt: session.expiresAt };
    }
    case "heartbeat": return { time: Date.now(), sessionExpiresAt: peer.session!.expiresAt };
    case "state.get": return snapshot(hub, peer);
    case "presence.set": {
      const { muted, deafened, afk, afkMessage } = request.payload;
      peer.muted = muted ?? peer.muted;
      // Deafening also mutes, so unmuting while deafened undeafens. `peer.muted` keeps the person's own
      // mute choice, which comes back when they undeafen.
      peer.deafened = deafened ?? (muted === false ? false : peer.deafened);
      peer.afk = afk ?? peer.afk;
      if (afkMessage !== undefined) peer.afkMessage = afkMessage.trim();
      return hub.applyPresence(peer);
    }

    // Channels
    case "channel.create":
    case "channel.edit": return channels.save(peer, request.payload);
    case "channel.delete": channels.delete(actor, request.payload.channelId); break;
    case "channel.join": return channels.join(peer, actor, request.payload);
    case "channel.leave": return channels.leave(peer);
    case "channel.view": hub.view(peer, request.payload.channelId); break;
    case "channel.override": {
      const { channelId, ...change } = request.payload;
      channelPermissions.overrideOne(actor, channelId, change);
      break;
    }

    // Moderation
    case "channel.move": moderation.move(actor, request.payload); break;
    case "moderation.afk": moderation.markAfk(actor, request.payload.connectionId); break;
    case "moderation.mute": moderation.restrict(actor, request.payload.connectionId, "mute", request.payload.muted); break;
    case "moderation.deafen": moderation.restrict(actor, request.payload.connectionId, "deafen", request.payload.deafened); break;
    case "talk.request": talkPower.request(peer, request.payload.message); break;
    case "talk.cancelRequest": talkPower.cancelRequest(peer); break;
    case "talk.grant": talkPower.grant(actor, request.payload.connectionId, request.payload.expiresInSeconds); break;
    case "talk.revoke": talkPower.revoke(actor, request.payload.connectionId); break;
    case "talk.dismissRequest": talkPower.dismiss(actor, request.payload.connectionId); break;
    case "moderation.kick": moderation.kick(actor, request.payload.accountId); break;
    case "moderation.ban": moderation.ban(actor, request.payload.accountId, request.payload.expiresInSeconds); break;
    case "moderation.unban": moderation.unban(actor, request.payload.accountId); break;

    // Roles
    case "role.add": return roles.addRole(actor, request.payload.accountId, request.payload.role);
    case "role.remove": return roles.removeRole(actor, request.payload.accountId, request.payload.role);

    // Invitations
    case "invitation.create": {
      hub.permissions.require(actor, "manageInvitations");
      const { expiresInSeconds, uses, expiresAt } = request.payload;
      return auth.invitations.create(actor, expiresInSeconds, uses, expiresAt);
    }
    case "invitation.list": hub.permissions.require(actor, "manageInvitations"); return auth.invitations.list(actor);
    case "invitation.analytics": hub.permissions.require(actor, "manageInvitations"); return auth.invitations.analytics(actor);
    case "invitation.update": {
      hub.permissions.require(actor, "manageInvitations");
      const { invitationId, ...changes } = request.payload;
      return auth.invitations.update(actor, invitationId, changes);
    }
    case "invitation.revoke":
      hub.permissions.require(actor, "manageInvitations");
      auth.invitations.revoke(actor, request.payload.invitationId);
      break;

    // Administration
    case "admin.diagnostics": return administration.diagnostics(peer, actor);
    case "admin.audit": return administration.recentAudit(actor, request.payload.before);
    case "server.settings": administration.rename(actor, request.payload.name); break;

    // Channel chat
    case "message.send": return messages.send(peer, request.payload);
    case "message.edit": messages.edit(peer, actor, request.payload); break;
    case "message.delete": messages.delete(peer, actor, request.payload.messageId); break;
    case "message.react": return messages.react(peer, request.payload);
    case "message.pin": return messages.setPin(peer, request.payload);
    case "message.history": return history.page(peer, request.payload);
    case "message.context": return history.context(peer, request.payload);
    case "message.pins": return history.pins(peer, request.payload);
    case "message.search": return history.search(peer, request.payload);
    case "chat.typing": return messages.typing(peer, actor, request.payload);

    // Custom emoji
    case "emoji.list": return emojis.page(request.payload.after);
    case "emoji.rename": return emojis.rename(actor, request.payload.id, request.payload.name);
    case "emoji.delete": emojis.delete(actor, request.payload.id); break;

    // Direct messages
    case "direct.peer": return direct.identities(actor, request.payload.accountId);
    case "direct.block": return direct.block(actor, request.payload);
    case "direct.contactChallenge": return direct.contactChallenge(peer, actor, request.payload);
    case "direct.contactProof": return direct.contactProof(actor, request.payload);
    case "direct.inbox": return direct.inbox(actor);
    case "direct.history": return direct.history(actor, request.payload);
    case "direct.send": return direct.send(actor, request.payload);
    case "direct.edit": return direct.edit(actor, request.payload);
    case "direct.delete": return direct.delete(actor, request.payload);
    case "direct.pending": return direct.pending(actor);
    case "direct.ack": direct.acknowledge(actor, request.payload.ids); break;
    case "direct.poke": return direct.poke(actor, request.payload);

    // Game activities
    case "activity.list": return activities.list(peer);
    case "activity.create": return activities.create(peer, actor, request.payload);
    case "activity.join": return activities.join(peer, actor, request.payload.activityId);
    case "activity.spectate": return activities.spectate(peer, actor, request.payload.activityId);
    case "activity.leave": activities.leave(peer, actor, request.payload.activityId); break;
    case "activity.configure": activities.configure(peer, actor, request.payload); break;
    case "activity.ready": activities.ready(peer, actor, request.payload); break;
    case "activity.start": activities.start(peer, actor, request.payload.activityId); break;
    case "activity.action": return activities.action(peer, actor, request.payload);
    case "activity.data.get": return activities.data(peer, actor, request.payload);
    case "activity.signal": return activities.signal(peer, actor, request.payload);
    case "activity.state.get": return activities.state(peer, actor, request.payload.activityId);
    case "activity.rematch": activities.rematch(peer, actor, request.payload.activityId); break;
    case "activity.end": activities.end(peer, actor, request.payload.activityId); break;

    default: fail("INVALID_REQUEST");
  }
  return {};
}
