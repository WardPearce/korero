import { expect, test } from "bun:test";
import { isBaseRole, roleIds, roleName } from "../src/lib/roles";

test("role names come from the catalog, with a fallback for roles that no longer exist", () => {
  const catalog = [{ id: "a", name: "Crew", mentionable: false, builtIn: false }];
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
