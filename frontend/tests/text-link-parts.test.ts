import { describe, expect, test } from "bun:test";
import { textLinkParts } from "../src/lib/chat/rich-chat";

describe("textLinkParts", () => {
  test("splits web addresses out of plain text", () => {
    expect(textLinkParts("see https://example.com/a, and www.test.org)")).toEqual([
      { text: "see " },
      { text: "https://example.com/a", url: "https://example.com/a" },
      { text: ", and " },
      { text: "www.test.org", url: "https://www.test.org/" },
      { text: ")" },
    ]);
  });

  test("leaves text without links as one part", () => {
    expect(textLinkParts("hello there")).toEqual([{ text: "hello there" }]);
  });

  test("ignores non-web schemes", () => {
    expect(textLinkParts("javascript:alert(1)")).toEqual([{ text: "javascript:alert(1)" }]);
  });
});
