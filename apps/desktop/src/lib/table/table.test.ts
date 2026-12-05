import { describe, expect, it } from "vitest";
import { asCommandError } from "$lib/errors";
import { characteristic } from "$lib/stores/fixtures";
import { COLUMNS, NO_UNIT, choiceOptions, displayText, fieldValue, rawText } from "./columns";
import { isNumberingLocked, lockExplanation, refusalDetail } from "./refusal";
import { moveStep, moveToGap } from "./reorder";

describe("table columns (T1.7, FR-CHR-02)", () => {
  it("has one column per field, editable except the number and the rule", () => {
    expect(COLUMNS.map((c) => c.id)).toEqual([
      "number",
      "kind",
      "requirement_text",
      "nominal",
      "upper_dev",
      "lower_dev",
      "upper_limit",
      "lower_limit",
      "unit",
      "fit",
      "rule",
      "quantity",
      "classification",
      "inspection_method",
      "gauge",
      "sampling",
      "frequency",
      "comment",
      "inspect",
    ]);
    expect(COLUMNS.filter((c) => c.editor === "none").map((c) => c.id)).toEqual(["number", "rule"]);
  });

  // T2.8, FR-TOL-08: the rule column shows the translated rule and is never sent.
  it("shows the rule of the derivation", () => {
    const c = characteristic("a", 1);
    expect(displayText(c, "rule")).toBe("");
    const derived = {
      ...c,
      derivation: {
        rule: { rule: "explicit" as const },
        draft: false,
        hints: [],
        conversion: null,
        geometric: null,
      },
    };
    expect(rawText(derived, "rule")).toBe("explicit");
    expect(displayText(derived, "rule")).toBe("Explicit (on the drawing)");
    expect(fieldValue("rule", "manual")).toBeNull();
  });

  it("shows stored decimals unchanged", () => {
    const c = {
      ...characteristic("a", 3),
      nominal: "90.0",
      upper_dev: "0.020",
      lower_dev: "-0.1",
      upper_limit: "90.020",
      lower_limit: "89.9",
    };
    expect(displayText(c, "nominal")).toBe("90.0");
    expect(displayText(c, "upper_dev")).toBe("0.020");
    expect(displayText(c, "lower_limit")).toBe("89.9");
    expect(displayText(c, "number")).toBe("3");
    expect(rawText({ ...c, nominal: null }, "nominal")).toBe("");
  });

  it("sends decimals as typed text, without parsing them (rule 5)", () => {
    expect(fieldValue("nominal", " 12.50 ")).toEqual({ field: "nominal", value: "12.50" });
    expect(fieldValue("upper_dev", "1,5")).toEqual({ field: "upper_dev", value: "1,5" });
    expect(fieldValue("lower_limit", "")).toEqual({ field: "lower_limit", value: null });
    expect(fieldValue("fit", " H7 ")).toEqual({ field: "fit", value: "H7" });
    expect(fieldValue("fit", "")).toEqual({ field: "fit", value: null });
  });

  it("maps text, quantity and choices to field values", () => {
    expect(fieldValue("requirement_text", "Ø8 f7")).toEqual({
      field: "requirement_text",
      value: "Ø8 f7",
    });
    expect(fieldValue("inspection_method", "CMM")).toEqual({
      field: "inspection_method",
      value: "CMM",
    });
    expect(fieldValue("quantity", "4")).toEqual({ field: "quantity", value: 4 });
    expect(fieldValue("quantity", " 12 ")).toEqual({ field: "quantity", value: 12 });
    expect(fieldValue("quantity", "")).toBeNull();
    expect(fieldValue("kind", "diameter")).toEqual({ field: "kind", value: "diameter" });
    expect(fieldValue("kind", "bogus")).toBeNull();
    expect(fieldValue("classification", "key")).toEqual({ field: "classification", value: "key" });
    expect(fieldValue("unit", NO_UNIT)).toEqual({ field: "unit", value: null });
    expect(fieldValue("unit", "in")).toEqual({ field: "unit", value: "in" });
    expect(fieldValue("number", "5")).toBeNull();
  });

  it("reads only plain digits as a quantity and leaves the refusal to Rust", () => {
    // `1e3`, `0x10`, `1.0`, `-1`, `+2` and words are never turned into a number that Rust would
    // accept. NaN is sent as `null`, which Rust refuses.
    for (const text of ["1e3", "0x10", "1.0", "-1", "+2", "1_000", "abc", "1,5"]) {
      const value = fieldValue("quantity", text);
      expect(value?.field, text).toBe("quantity");
      expect(Number.isNaN((value as { value: number }).value), text).toBe(true);
    }
    expect(JSON.stringify(fieldValue("quantity", "0x10"))).toBe(
      '{"field":"quantity","value":null}',
    );
    // Zero is plain digits: Rust refuses it (`ZeroQuantity`).
    expect(fieldValue("quantity", "0")).toEqual({ field: "quantity", value: 0 });
  });

  it("offers every kind, classification and unit", () => {
    expect(choiceOptions("kind")).toHaveLength(16);
    expect(choiceOptions("classification").map((o) => o.value)).toEqual([
      "none",
      "critical",
      "major",
      "minor",
      "key",
    ]);
    expect(choiceOptions("unit").map((o) => o.value)).toEqual([NO_UNIT, "mm", "in", "deg"]);
  });
});

describe("reorder (T1.7, FR-BAL-06)", () => {
  const order = ["a", "b", "c", "d", "e"];

  it("moves rows into a gap before the next row that stays", () => {
    expect(moveToGap(order, new Set(["d"]), 1)).toEqual({
      type: "move_characteristics",
      ids: ["d"],
      before: "b",
    });
    expect(moveToGap(order, new Set(["a"]), 5)).toEqual({
      type: "move_characteristics",
      ids: ["a"],
      before: null,
    });
  });

  it("keeps the placement order of several moved rows", () => {
    expect(moveToGap(order, new Set(["e", "b"]), 0)).toEqual({
      type: "move_characteristics",
      ids: ["b", "e"],
      before: "a",
    });
    // A gap inside the moved rows goes before the next row that is not moved.
    expect(moveToGap(order, new Set(["b", "c"]), 2)).toBeNull();
    expect(moveToGap(order, new Set(["a", "c"]), 2)).toEqual({
      type: "move_characteristics",
      ids: ["a", "c"],
      before: "d",
    });
  });

  it("sends nothing when the order would not change", () => {
    expect(moveToGap(order, new Set(["c"]), 2)).toBeNull();
    expect(moveToGap(order, new Set(["c"]), 3)).toBeNull();
    expect(moveToGap(order, new Set(), 0)).toBeNull();
  });

  it("moves one step up and down", () => {
    expect(moveStep(order, new Set(["c"]), -1)).toEqual({
      type: "move_characteristics",
      ids: ["c"],
      before: "b",
    });
    expect(moveStep(order, new Set(["c"]), 1)).toEqual({
      type: "move_characteristics",
      ids: ["c"],
      before: "e",
    });
    expect(moveStep(order, new Set(["d"]), 1)).toEqual({
      type: "move_characteristics",
      ids: ["d"],
      before: null,
    });
    expect(moveStep(order, new Set(["a"]), -1)).toBeNull();
    expect(moveStep(order, new Set(["e"]), 1)).toBeNull();
  });
});

describe("refusals", () => {
  // Tauri reports arguments Rust could not read as plain text; the store turns it into this.
  const argument = (text: string) =>
    asCommandError(`invalid args \`command\` for command \`execute\`: ${text}`);

  it("translates the reasons Rust gives for a refused command", () => {
    expect(
      refusalDetail({
        kind: "rejected",
        reason: "zero_quantity",
        message: "quantity must be at least 1",
      }),
    ).toBe("The quantity must be at least 1.");
    expect(
      refusalDetail({
        kind: "rejected",
        reason: "numbering_locked",
        message: "numbering is locked",
      }),
    ).toBe("Numbering is locked. Characteristics cannot be moved.");
  });

  it("translates the internal reason too, never showing Rust's text", () => {
    expect(
      refusalDetail({
        kind: "rejected",
        reason: "internal",
        message: "internal: x",
      }),
    ).toBe("An error occurred inside DimoMark.");
  });

  it("explains a locked move with the lock when it is known", () => {
    const lock = {
      reason: "manual",
      locked_at: "2026-10-09T10:00:00Z",
      locked_by: "peter",
      given: [] as string[],
      highest_number: 3,
    } as const;
    const error = {
      kind: "rejected",
      reason: "numbering_locked",
      message: "numbering is locked",
    } as const;
    expect(isNumberingLocked(error)).toBe(true);
    expect(refusalDetail(error, { lock })).toContain("locked by peter");
    expect(isNumberingLocked({ kind: "no_project" })).toBe(false);
  });

  it("translates arguments Rust could not read by the kind of value typed", () => {
    const error = argument('invalid decimal string "1,5", expected digits');
    expect(refusalDetail(error, { input: "decimal" })).toContain("Not a valid number");
    expect(refusalDetail(argument("invalid type: null, expected u32"), { input: "quantity" })).toBe(
      "The quantity must be a whole number of at least 1.",
    );
  });

  it("translates other argument errors without Rust's text", () => {
    expect(refusalDetail(argument('invalid decimal string "1,5", expected digits'))).toBe(
      "The value could not be read.",
    );
    // Not a Tauri argument error: never relabelled as a decimal.
    expect(
      refusalDetail(
        { kind: "invalid_argument", reason: "document_id", message: "bad document id" },
        { input: "decimal" },
      ),
    ).toBe("The drawing is not open.");
  });

  it("explains a numbering lock with who and when", () => {
    const text = lockExplanation({
      reason: "issued_report",
      locked_at: "2026-10-09T10:00:00Z",
      locked_by: "peter",
      given: [],
      highest_number: 12,
    });
    expect(text).toContain("peter");
    expect(text).toContain("2026");
  });
});
