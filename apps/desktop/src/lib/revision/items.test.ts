/**
 * The walk-through items and the table filter of a revision import (A.20, FR-RVC-03): read
 * from the project as Rust stores it, never decided in the frontend.
 */
import { describe, expect, it } from "vitest";
import type { Characteristic, PendingProposal, Project, SheetId } from "$lib/ipc/bindings";
import { characteristic, emptyProject, REVISION_ID, SHEET_ID } from "$lib/stores/fixtures";
import {
  actionLabels,
  passesFilter,
  REVISION_ENGINE,
  revisionItems,
  stateMarker,
  type RevisionItem,
} from "./items";

/** `value`; fails the test without one. */
function must<T>(value: T | undefined): T {
  if (value === undefined) {
    throw new Error("missing");
  }
  return value;
}

const OLD_SHEET: SheetId = "00000000-0000-4000-8000-0000000000a1";
const OLD_REVISION = "00000000-0000-4000-8000-0000000000a2";

/** A project with an old revision (one sheet) and the current one (fixture sheet). */
function twoRevisions(): Project {
  const p = emptyProject();
  const current = p.revisions[0];
  if (!current) {
    throw new Error("fixture has a revision");
  }
  const oldSheet = { ...must(current.sheets[0]), id: OLD_SHEET };
  p.revisions = [
    { ...current, id: OLD_REVISION, label: "A", sheets: [oldSheet] },
    { ...current, label: "B" },
  ];
  p.current_revision = REVISION_ID;
  return p;
}

function sourced(c: Characteristic, sheet: SheetId, raw: string): Characteristic {
  return {
    ...c,
    sources: [
      {
        sheet,
        region: { center: { x: 50, y: 60 }, size: { width: 20, height: 8 }, angle: 0 },
        text_source: { type: "pdf_text" },
        raw_text: raw,
      },
    ],
  };
}

function pending(id: string, sheet: SheetId, engine: string, rejected = false): PendingProposal {
  return {
    id,
    rejected,
    proposal: {
      kind: "linear",
      requirement_text: "40",
      nominal: "40",
      unit: "mm",
      upper_dev: null,
      lower_dev: null,
      upper_limit: null,
      lower_limit: null,
      fit: null,
      derivation: null,
      quantity: 1,
      inspect: true,
      source: {
        sheet,
        region: { center: { x: 10, y: 10 }, size: { width: 10, height: 5 }, angle: 0 },
        text_source: { type: "pdf_text" },
        raw_text: "40",
      },
      origin: "auto_detect",
      placement: { position: { x: 30, y: 0 }, anchor: { x: 15, y: 10 } },
      parse_error: null,
      parse_hints: [],
      engines: [{ name: engine, version: "1" }],
      role: "normal",
      classification: "none",
      geometric: null,
      parent: null,
      flag_note: null,
      confidence: null,
    },
  };
}

describe("revision items (A.20)", () => {
  it("lists changed, new, to check and removed, in that order", () => {
    const p = twoRevisions();
    p.characteristics = [
      { ...characteristic("unchanged", 1), origin: "carried_over" },
      { ...characteristic("removed", 2), revision_state: "removed", requirement_text: "12" },
      {
        ...sourced(characteristic("changed", 3), SHEET_ID, "25 ±0.2"),
        revision_state: "changed",
        requirement_text: "25 ±0.1",
      },
      { ...characteristic("moved", 4), origin: "carried_over", status: "proposed" },
      // A proposed characteristic the user drew by hand is not a revision item.
      { ...characteristic("manual", 5), status: "proposed" },
    ];
    p.proposals = [
      pending("p-new", SHEET_ID, REVISION_ENGINE),
      pending("p-auto", SHEET_ID, "dimo-detect"),
      pending("p-rejected", SHEET_ID, REVISION_ENGINE, true),
      pending("p-old-sheet", OLD_SHEET, REVISION_ENGINE),
    ];
    const items = revisionItems(p);
    expect(items.map((i) => [i.kind, i.key])).toEqual([
      ["changed", "c:changed"],
      ["new", "p:p-new"],
      ["check", "c:moved"],
      ["removed", "c:removed"],
    ]);
    const changed = items[0] as Extract<RevisionItem, { kind: "changed" }>;
    expect(changed.oldText).toBe("25 ±0.1");
    expect(changed.newText).toBe("25 ±0.2");
    expect(changed.sheet).toBe(SHEET_ID);
  });

  it("finds a changed characteristic's source on the current sheets first", () => {
    const p = twoRevisions();
    const c = sourced(characteristic("c", 1), OLD_SHEET, "old");
    c.sources.push({ ...must(c.sources[0]), sheet: SHEET_ID, raw_text: "new" });
    p.characteristics = [{ ...c, revision_state: "changed" }];
    const [item] = revisionItems(p);
    expect(item).toMatchObject({ kind: "changed", sheet: SHEET_ID, newText: "new" });
  });

  it("is empty without a revision import", () => {
    const p = emptyProject();
    p.characteristics = [characteristic("a", 1)];
    expect(revisionItems(p)).toEqual([]);
  });

  it("offers a second action for every kind except a position check", () => {
    const p = twoRevisions();
    p.characteristics = [
      { ...characteristic("moved", 1), origin: "carried_over", status: "proposed" },
      { ...characteristic("removed", 2), revision_state: "removed" },
    ];
    const [check, removed] = revisionItems(p);
    expect(actionLabels(must(check))[1]).toBeNull();
    expect(actionLabels(must(removed))[1]).not.toBeNull();
  });

  it("filters the table by revision state", () => {
    const changed = { ...characteristic("a", 1), revision_state: "changed" as const };
    expect(passesFilter(changed, "all")).toBe(true);
    expect(passesFilter(changed, "changed")).toBe(true);
    expect(passesFilter(changed, "removed")).toBe(false);
  });

  it("marks each state by shape, unchanged rows by none", () => {
    expect(stateMarker("unchanged")).toBe("");
    const shapes = (["changed", "new", "removed"] as const).map(stateMarker);
    expect(new Set(shapes).size).toBe(3);
    expect(shapes.every((s) => s.length > 0)).toBe(true);
  });
});
