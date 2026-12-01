import type { RoleSummary } from "korero-chat/source";

/** Fixed IDs of the built-in roles, matching the server. Their names can change; these never do. */
export const roleIds = {
  Guest: "00000000-0000-4000-8000-000000000100",
  Member: "00000000-0000-4000-8000-000000000101",
  Moderator: "00000000-0000-4000-8000-000000000102",
  Administrator: "00000000-0000-4000-8000-000000000103",
  Owner: "00000000-0000-4000-8000-000000000104",
} as const;

/** Every account holds at least one of these, so they are not worth showing as a badge. */
export function isBaseRole(id: string) {
  return id === roleIds.Guest || id === roleIds.Member;
}

/** The role's current name, or `fallback` when the catalog does not list it (for example, a deleted role in an old mention). */
export function roleName(catalog: readonly RoleSummary[] | undefined, id: string, fallback: string) {
  return catalog?.find((role) => role.id === id)?.name ?? fallback;
}

/**
 * The ID of the role shown next to a member's name: their highest held role that is neither a base role
 * nor marked "Do not display". Undefined when no held role qualifies.
 */
export function displayedRole(catalog: readonly RoleSummary[] | undefined, member: { role?: string; roles?: readonly string[] }) {
  return heldRoles(member).find((id) => !isBaseRole(id) && !isHidden(catalog, id));
}

/** The IDs of every role the member holds, highest rank first, leaving out roles marked "Do not display". */
export function visibleRoles(catalog: readonly RoleSummary[] | undefined, member: { role?: string; roles?: readonly string[] }) {
  return heldRoles(member).filter((id) => !isHidden(catalog, id));
}

function heldRoles(member: { role?: string; roles?: readonly string[] }) {
  return member.roles ?? (member.role ? [member.role] : []);
}

function isHidden(catalog: readonly RoleSummary[] | undefined, id: string) {
  return Boolean(catalog?.find((role) => role.id === id)?.badgeHidden);
}
