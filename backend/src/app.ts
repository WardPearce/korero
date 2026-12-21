import { Elysia } from "elysia";
import type { Config } from "./config";
import { createHttpContext, type ServerInfo } from "./http/context";
import { createGuards } from "./http/guards";
import { accountRoutes } from "./http/routes/account";
import { adminRoutes } from "./http/routes/admin";
import { attachmentRoutes } from "./http/routes/attachments";
import { authRoutes } from "./http/routes/auth";
import { channelRoutes } from "./http/routes/channels";
import { chatRoutes } from "./http/routes/chat";
import { emojiRoutes } from "./http/routes/emojis";
import { hostedAccountRoutes } from "./http/routes/hosted-accounts";
import { serverRoutes } from "./http/routes/server";
import { websocketRoutes } from "./http/routes/websocket";
import type { Auth } from "./modules/auth";
import type { HostedAccounts } from "./modules/hosted-accounts";
import type { Media } from "./modules/media";
import type { Realtime } from "./realtime";
import { attachmentBodyLimit, bytesPerMiB, directAttachmentOverhead, maxSupportedAttachmentMiB } from "./protocol";

export { clientKey } from "./http/client-address";

/** The HTTP and WebSocket API. Each group of routes lives in `http/routes`. */
export function createApp(config: Config, auth: Auth, hostedAccounts: HostedAccounts, media: Media, realtime: Realtime, info: ServerInfo) {
  // Leave room for live increases to the attachment setting without restarting the listener.
  const maxSupportedFileBytes = maxSupportedAttachmentMiB(config.limits.stored_attachment_bytes) * bytesPerMiB;
  const app = new Elysia({
    name: "voice-api",
    normalize: false,
    serve: { maxRequestBodySize: attachmentBodyLimit(maxSupportedFileBytes + directAttachmentOverhead), idleTimeout: 30 },
    websocket: { maxPayloadLength: config.limits.websocket_bytes,
      idleTimeout: 60, backpressureLimit: 262144, closeOnBackpressureLimit: true, perMessageDeflate: false },
  });
  const context = createHttpContext({ config, auth, hostedAccounts, media, realtime, info },
    (request) => app.server?.requestIP(request)?.address);
  const guards = createGuards(context);

  return app
    .onRequest(guards.onRequest)
    .onParse(guards.onParse)
    .onError(guards.onError)
    .use(serverRoutes(context))
    .use(hostedAccountRoutes(context))
    .use(authRoutes(context))
    .use(accountRoutes(context))
    .use(chatRoutes(context))
    .use(attachmentRoutes(context))
    .use(emojiRoutes(context))
    .use(adminRoutes(context))
    .use(channelRoutes(context))
    .use(websocketRoutes(context));
}

export type App = ReturnType<typeof createApp>;
