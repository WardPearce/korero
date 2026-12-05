import { t } from "elysia";
import { auditQuery, httpBodies, id, payloads } from "../../protocol";
import { router, type HttpContext } from "../context";

/** Server administration: accounts and roles, preferences, the audit log, invitations and the server password. */
export function adminRoutes({ auth, realtime, bearer }: HttpContext) {
  const { roles, administration } = realtime;
  const actorId = (request: Request) => bearer(request).accountId;
  const actor = (request: Request) => auth.account(actorId(request));
  const manageInvitations = (request: Request) => realtime.authorize(actorId(request), "manageInvitations");
  const manageSettings = (request: Request) => realtime.authorize(actorId(request), "manageSettings");

  return router()
    // Accounts and roles
    .get("/api/v1/admin/accounts", ({ request, query }) => roles.listAccounts(actorId(request), query),
      { query: t.Object({
        after: t.Optional(id),
        search: t.Optional(t.String({ maxLength: 100 })),
        role: t.Optional(id),
        status: t.Optional(t.Union([t.Literal("banned"), t.Literal("active")])),
      }) })
    .patch("/api/v1/admin/badges", ({ request, body }) =>
      roles.setBadge(actorId(request), body.accountId, body.badge), { body: httpBodies.accountBadge })
    .post("/api/v1/admin/accounts/roles", ({ request, body }) =>
      roles.addRole(actor(request), body.accountId, body.role), { body: payloads["role.add"] })
    .delete("/api/v1/admin/accounts/roles", ({ request, body }) =>
      roles.removeRole(actor(request), body.accountId, body.role), { body: payloads["role.remove"] })
    .post("/api/v1/admin/roles", ({ request, body }) =>
      roles.createRole(actorId(request), body.name.trim(), body.permissions, body.mentionable, body.badgeHidden, body.talkPower),
      { body: httpBodies.roleCreate })
    .patch("/api/v1/admin/roles/definition", ({ request, body }) =>
      roles.editRole(actorId(request), body.id, body), { body: httpBodies.roleEdit })
    .delete("/api/v1/admin/roles/definition", ({ request, body }) =>
      roles.deleteRole(actorId(request), body.id), { body: httpBodies.deleteRole })

    // Server
    .get("/api/v1/admin/audit", ({ request, query }) => administration.audit(actorId(request), query), { query: auditQuery })
    .get("/api/v1/admin/metrics", ({ request }) => administration.metrics(actorId(request)))
    .get("/api/v1/admin/preferences", ({ request }) => administration.preferences(actorId(request)))
    .patch("/api/v1/admin/preferences", ({ request, body }) =>
      administration.savePreferences(actorId(request), body), { body: httpBodies.serverPreferences })
    .patch("/api/v1/admin/banner", ({ request, body }) =>
      administration.setBanner(actorId(request), body.bannerImageUrl), { body: httpBodies.serverBanner })

    // Invitations
    .get("/api/v1/admin/invitations", ({ request }) => ({ invitations: auth.invitations.list(manageInvitations(request), false) }))
    .get("/api/v1/admin/invitations/analytics", ({ request }) => auth.invitations.analytics(manageInvitations(request)))
    .post("/api/v1/admin/invitations", ({ request, body: { expiresInSeconds, uses, expiresAt } }) =>
      auth.invitations.create(manageInvitations(request), expiresInSeconds, uses, expiresAt),
      { body: payloads["invitation.create"] })
    .patch("/api/v1/admin/invitations/:id", ({ request, params, body }) =>
      auth.invitations.update(manageInvitations(request), params.id, body),
      { params: t.Object({ id }), body: httpBodies.invitationUpdate })
    .delete("/api/v1/admin/invitations/:id", ({ request, params }) => {
      auth.invitations.revoke(manageInvitations(request), params.id);
      return {};
    }, { params: t.Object({ id }) })

    // Server password
    .get("/api/v1/admin/password", ({ request }) => {
      manageSettings(request);
      return { passwordRequired: auth.passwordRequired(), passwordLocked: auth.passwordLocked };
    })
    .patch("/api/v1/admin/password", ({ request, body }) => {
      // Hashing yields, so access is checked again before saving.
      const authorize = () => manageSettings(request);
      authorize();
      return auth.setServerPassword(authorize, body.password);
    }, { body: httpBodies.serverPassword });
}
