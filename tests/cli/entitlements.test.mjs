import { describe, it } from "node:test";
import assert from "node:assert/strict";
import {
  entitlementsPlist,
  xmlEscapePlist,
} from "../../dist-cli/lib/entitlements.mjs";

describe("entitlements XML helpers", () => {
  // Given markup characters, When escaped for a plist, Then each becomes its XML entity.
  it("xmlEscapePlist escapes markup delimiters", () => {
    assert.equal(xmlEscapePlist(`a&b<"'>`), "a&amp;b&lt;&quot;&apos;&gt;");
  });

  // Given an appGroup with a control character, When the entitlements plist is built, Then it throws XML-unsafe.
  it("rejects control characters in appGroup", () => {
    assert.throws(() => entitlementsPlist({ appGroup: "group.bad\u0001id" }), /XML-unsafe/);
  });

});
