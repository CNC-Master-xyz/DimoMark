/**
 * Screen geometry of the revision comparison (A.20, FR-RVC-02). Rust aligns the sheets: an old
 * sheet point `p` lies at `scale * p + (dx, dy)` on the new sheet. The comparison draws the old
 * sheet under the view of the new one with that map added, so both lie on top of each other.
 * Floats are fine here: screen geometry only (rule 5).
 */

import type { Alignment, OrientedBox } from "$lib/ipc/bindings";
import { sheetToScreen, type Point, type ViewTransform } from "$lib/viewport/view-math";

/** Scale and shift of an alignment, with the identity for values Rust could not send. */
export function alignmentMap(a: Alignment | null | undefined): {
  scale: number;
  dx: number;
  dy: number;
} {
  const scale = a?.scale ?? 1;
  return {
    scale: Number.isFinite(scale) && scale > 0 ? scale : 1,
    dx: a?.dx ?? 0,
    dy: a?.dy ?? 0,
  };
}

/** The view of the old sheet that puts it under `view` of the new sheet. */
export function alignedView(view: ViewTransform, a: Alignment | null | undefined): ViewTransform {
  const map = alignmentMap(a);
  const origin = sheetToScreen(view, { x: map.dx, y: map.dy });
  return { scale: view.scale * map.scale, tx: origin.x, ty: origin.y, rotation: view.rotation };
}

/** Old sheet point `p` on the new sheet. */
export function oldToNew(p: Point, a: Alignment | null | undefined): Point {
  const map = alignmentMap(a);
  return { x: map.scale * p.x + map.dx, y: map.scale * p.y + map.dy };
}

/** The axis aligned box around an oriented box, in sheet units. */
export function boxBounds(box: OrientedBox): {
  x: number;
  y: number;
  width: number;
  height: number;
} {
  const angle = ((box.angle ?? 0) * Math.PI) / 180;
  const w = box.size.width ?? 0;
  const h = box.size.height ?? 0;
  const cos = Math.abs(Math.cos(angle));
  const sin = Math.abs(Math.sin(angle));
  const width = w * cos + h * sin;
  const height = w * sin + h * cos;
  const cx = box.center.x ?? 0;
  const cy = box.center.y ?? 0;
  return { x: cx - width / 2, y: cy - height / 2, width, height };
}
