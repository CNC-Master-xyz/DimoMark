/** Screen geometry of the revision comparison (A.20, FR-RVC-02). */
import { describe, expect, it } from "vitest";
import type { Alignment } from "$lib/ipc/bindings";
import { sheetToScreen, type ViewTransform } from "$lib/viewport/view-math";
import { alignedView, alignmentMap, boxBounds, oldToNew } from "./compare";

const SHIFTED: Alignment = {
  scale: 0.5,
  dx: 20,
  dy: -10,
  method: "text_runs",
  matched: 12,
  residual: 0.1,
};

describe("revision comparison geometry (A.20)", () => {
  it("falls back to the identity for missing or broken values", () => {
    expect(alignmentMap(null)).toEqual({ scale: 1, dx: 0, dy: 0 });
    expect(alignmentMap({ ...SHIFTED, scale: null, dx: null })).toEqual({
      scale: 1,
      dx: 0,
      dy: -10,
    });
    expect(alignmentMap({ ...SHIFTED, scale: 0 }).scale).toBe(1);
  });

  it("maps an old sheet point onto the new sheet", () => {
    expect(oldToNew({ x: 100, y: 40 }, SHIFTED)).toEqual({ x: 70, y: 10 });
  });

  it.each([0, 90, 180, 270] as const)(
    "draws an old point where its new position is drawn, rotation %i",
    (rotation) => {
      const view: ViewTransform = { scale: 2, tx: 15, ty: -7, rotation };
      const old = alignedView(view, SHIFTED);
      const p = { x: 100, y: 40 };
      const a = sheetToScreen(old, p);
      const b = sheetToScreen(view, oldToNew(p, SHIFTED));
      expect(a.x).toBeCloseTo(b.x, 9);
      expect(a.y).toBeCloseTo(b.y, 9);
    },
  );

  it("bounds a rotated box", () => {
    const upright = boxBounds({
      center: { x: 10, y: 20 },
      size: { width: 8, height: 2 },
      angle: 0,
    });
    expect(upright).toEqual({ x: 6, y: 19, width: 8, height: 2 });
    const turned = boxBounds({
      center: { x: 10, y: 20 },
      size: { width: 8, height: 2 },
      angle: 90,
    });
    expect(turned.width).toBeCloseTo(2, 9);
    expect(turned.height).toBeCloseTo(8, 9);
  });
});
