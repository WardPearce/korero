# Role IDs and role renaming

## Intent

Server admins can rename any role, including the five built-ins (Guest, Member, Moderator,
Administrator, Owner). Today the role name is the primary key and every reference uses it, so renaming
is impossible. Roles get a UUID identity and the name becomes an editable, unique label.

## Goals

- Every role has a stable UUID `id`; all references (database, wire protocol, SDK, frontend, stored
  message HTML) use the ID.
- Any role can be renamed by someone allowed to edit it.
- No two roles share a name, compared case-insensitively. Enforced in the app (friendly `CONFLICT`)
  and in the database (unique index on `lower(name)`).
- Built-in behaviour (Owner bypass, base roles, fixed ranks, default permissions, initial default role)
  keys off fixed built-in IDs, never names.

## Non-goals

- Cross-version compatibility. Clean break: client and server must both be on this release.
- Rewriting historical audit entries. Old entries keep the role names they recorded.
- Changing role ranking, permissions or the delete rules.

## Approaches considered

1. **Role catalog (chosen).** The snapshot carries one `roles: { id, name, mentionable, builtIn }[]`
   list; everything else carries IDs. A rename touches one row and clients relabel everywhere live.
2. **Inline `{ id, name }` objects.** No client lookup, but a rename must re-send every place a role
   appears, and stored mention pills would embed names that go stale. Rejected: reintroduces the
   name-coupling this change removes.

Compatibility options considered: clean break (chosen), new-client-with-old-server fallback, and
two-way. The latter two double the role code paths in the SDK and frontend for a v0.1.x project.

## Design

### Built-in IDs

Fixed UUIDs in `backend/src/database/index.ts`, alongside `LOBBY`, for example
`00000000-0000-4000-8000-0000000001{00..04}` for Guest…Owner. `roles`, `baseRoles`,
`editableBuiltInRoles`, `INITIAL_ROLE`, `defaultPermissions` and `roleRank` are re-expressed in terms of
these IDs. The default display names stay "Guest", "Member", etc. and are only used to seed new
databases.

### Schema

- `roles`: `id text primary key`, `name text not null`, `rank`, `mentionable`; unique index
  `roles_name_unique` on `lower(name)`.
- `role_permissions.role`, `account_roles.role` and `channel_overrides.role` reference `roles.id`.
- The `defaultRole` setting stores an ID.
- `message_mentions.target` stores the role ID for `kind = 'role'`.

### Migration `0029_role_ids.sql`

1. Build a name→id mapping: the five built-in names map to their fixed IDs; custom roles get a
   random v4 UUID generated in SQL (`randomblob`-based hex formatting).
2. Rebuild `roles`, `role_permissions`, `account_roles` and `channel_overrides` (with `foreign_keys=OFF`,
   following the pattern in 0022) and translate every name to its ID.
3. Translate `settings.defaultRole`, `message_mentions.target` (role rows) and role mention pills in
   `messages.html`: `data-mention="role:<name>"` → `data-mention="role:<id>"`. Names appear
   HTML-escaped in stored HTML (`&amp;`, `&quot;`, `&lt;`, `&gt;`, `&#39;`), so the replacement matches the
   escaped form.
4. Create the case-insensitive unique name index. Existing data can't have case duplicates, because
   creation already rejected them. If somehow it does, the migration fails loudly rather than guessing.

### Protocol (version 1 → 2)

- `protocol/index.ts` `version = 2`. The SDK checks `protocolVersions` from `server/info` or
  `server/capabilities` and refuses servers without 2, with a "server needs updating" error that the
  frontend surfaces.
- New `roleId` validator (UUID) replaces `roleName` for every reference: `role.add`/`role.remove`,
  `channel.override`, `channelPermissions.changes[].role`, `deleteRole`, `serverPreferences.defaultRole`,
  `messageMentions.roles`, and the `role:` form of `mentionAttribute` in `security/html.ts`.
- `roleDefinition`: create takes `name`; edit takes `id` plus optional `name` (rename) alongside
  `permissions` and `mentionable`. Responses include `id` and `name`.
- Snapshot: adds a `roles` catalog of `{ id, name, mentionable, builtIn }` for every role. `account.role`,
  `account.roles`, `lowerRoles`, `assignableRoles` and `mentionableRoles` are IDs. Admin account listings,
  role definitions, channel permission listings and server preferences (`defaultRole`, `defaultRoles`)
  use IDs, and each definition also carries `name`.
- Rename broadcasts the existing `state.invalidated`, the same as delete, and clients refetch the snapshot.

### Rename rules

- An Owner may rename every role, including Owner itself (explicit allowance, since nothing outranks
  Owner and a rename changes only the label). Everyone else needs Administrator rank or above and
  `canManageRole` on the target, the same as editing permissions. So Administrators can rename only the
  roles below them. Renaming Owner or Administrator does not make their permissions editable.
- Name validation is unchanged (1–80 chars, no `/` or control characters, trimmed). A clash with any
  other role, ignoring case, gives `CONFLICT` "A role with that name already exists." Renaming a role to a
  different casing of its own name is allowed.
- Audited as `role.renamed` with `{ previousName, name }`.

### Frontend and SDK

- The SDK types switch role fields to IDs and expose the catalog. The frontend resolves labels through a
  lookup from the snapshot catalog. Unknown IDs (for example a deleted role in an old mention) render as
  a neutral fallback label.
- The `ChannelMember` badge hides base roles by built-in ID, not by name.
- Role management UI adds a rename field to the role editor for all roles.

## Constraints

- SQLite and Drizzle migrations; the migration must be hand-written SQL in `migrations/` plus the
  matching `meta/` journal entry (the `db:generate` output adjusted by hand as 0022 was).
- The frontend SDK copy needs `bun install` in `frontend/` after editing `sdk/src`. Rebuild the frontend
  before `test:e2e:frontend`.

## Left to the builder

- Exact built-in UUID values.
- Internal data structures in `realtime.ts` (maps keyed by ID; a name lookup for listings).
- Test layout: migration test from a pre-0029 database (custom role, overrides, default role, mention
  pill in HTML), plus rename and uniqueness integration tests.
