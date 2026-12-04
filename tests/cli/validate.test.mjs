import { describe, it } from "node:test";
import assert from "node:assert/strict";
import {
  loadCapabilities,
  validateWidgetConfig,
  validateWidgetShape,
} from "../../dist-cli/lib/validate.mjs";

describe("validateWidgetShape", () => {
  // Given an image with object `data`, When its shape is validated, Then an image error is reported.
  it("rejects object-valued image data", () => {
    const findings = validateWidgetShape({
      small: { type: "image", data: { nested: true } },
    });
    assert.ok(
      findings.some((f) => f.level === "error" && /image/.test(f.note || "")),
      JSON.stringify(findings),
    );
  });

  // Given children without a string `type`, When the shape is validated, Then a type error is reported.
  it("rejects nested children without string type", () => {
    const findings = validateWidgetShape({
      small: {
        type: "vstack",
        children: [{ content: "no type" }, "bare-string"],
      },
    });
    assert.ok(
      findings.some((f) => f.level === "error" && /type/.test(f.note || "")),
      JSON.stringify(findings),
    );
  });

  // Given list `items` rows (not elements), When the shape is validated, Then no error is reported.
  it("accepts list items without element type", () => {
    const findings = validateWidgetShape({
      small: {
        type: "list",
        items: [{ text: "One", checked: false, action: "toggle", payload: "0" }],
      },
    });
    assert.equal(
      findings.filter((f) => f.level === "error").length,
      0,
      JSON.stringify(findings),
    );
  });
});

describe("validateWidgetConfig list rows", () => {
  // Given list `items` rows, When the config is validated for android, Then no child-type finding is reported.
  it("does not treat list items as element children", () => {
    const { data: caps } = loadCapabilities();
    const findings = validateWidgetConfig(
      {
        small: {
          type: "list",
          items: [{ text: "One", checked: false, action: "toggle", payload: "0" }],
        },
      },
      ["android"],
      caps,
    );
    assert.equal(
      findings.filter((f) => /child must have string type/.test(f.note || "")).length,
      0,
      JSON.stringify(findings),
    );
  });
});
