import { expect, test } from "bun:test";
import { displayedRole, heldRoles, isBaseRole, roleIds, roleName } from "../src/lib/roles";

test("role names come from the catalog, with a fallback for roles that no longer exist", () => {
  const catalog = [{ id: "a", name: "Crew", mentionable: false, badgeHidden: false, builtIn: false }];
  expect(roleName(catalog, "a", "Unknown role")).toBe("Crew");
  expect(roleName(catalog, "gone", "Unknown role")).toBe("Unknown role");
  expect(roleName(undefined, "a", "Unknown role")).toBe("Unknown role");
});

test("base roles are recognised by their fixed IDs, whatever they are called", () => {
  expect(roleIds.Member).toBe("00000000-0000-4000-8000-000000000101");
  expect(isBaseRole(roleIds.Member)).toBe(true);
  expect(isBaseRole(roleIds.Guest)).toBe(true);
  expect(isBaseRole(roleIds.Moderator)).toBe(false);
});

test("the displayed role is the highest held role that is neither a base role nor hidden", () => {
  const catalog = [
    { id: "lead", name: "Lead", mentionable: false, badgeHidden: true, builtIn: false },
    { id: "crew", name: "Crew", mentionable: false, badgeHidden: false, builtIn: false },
  ];
  expect(displayedRole(catalog, { role: "lead", roles: ["lead", "crew", roleIds.Member] })).toBe("crew");
  expect(displayedRole(catalog, { role: "crew", roles: ["crew", "lead"] })).toBe("crew");
  expect(displayedRole(catalog, { role: "lead", roles: ["lead", roleIds.Member] })).toBeUndefined();
  expect(displayedRole(catalog, { role: roleIds.Member, roles: [roleIds.Member] })).toBeUndefined();
  expect(displayedRole(catalog, { role: "lead" })).toBeUndefined();
  expect(displayedRole(catalog, { role: "crew" })).toBe("crew");
  expect(displayedRole(catalog, {})).toBeUndefined();
  // A role missing from the catalog is still shown, under the caller's fallback name.
  expect(displayedRole(catalog, { roles: ["gone"] })).toBe("gone");
});

test("held roles list every role in rank order, including those hidden from the badge", () => {
  expect(heldRoles({ role: "lead", roles: ["lead", "crew", roleIds.Member] })).toEqual(["lead", "crew", roleIds.Member]);
  expect(heldRoles({ role: "lead" })).toEqual(["lead"]);
  expect(heldRoles({})).toEqual([]);
});
