/**
 * Screen geometry of source regions for the review view (A.10): outlines and crops. Floats are
 * fine here, it is screen geometry only (rule 5); the regions themselves come from Rust.
 */

import type { OrientedBox } from "$lib/ipc/bindings";
import type { Point, Rect, Size } from "$lib/viewport/view-math";

/** Space around the source region in the crop, as a share of its longer side. */
const MARGIN_SHARE = 0.35;
/** At least this much space around the region in the crop, in sheet units. */
const MIN_MARGIN = 4;

/** A coordinate from Rust; a float that is not finite arrives as `null`. */
function n(value: number | null): number {
  return value ?? 0;
}

/** A point from Rust as a plain screen geometry point. */
export function plainPoint(p: { x: number | null; y: number | null }): Point {
  return { x: n(p.x), y: n(p.y) };
}

/** Corners of a turned region in sheet space, in the order of `OrientedBox::corners`. */
export function regionCorners(region: OrientedBox): Point[] {
  // The angle is counterclockwise as seen on the sheet, whose y axis points down.
  const turn = (-n(region.angle) * Math.PI) / 180;
  const cos = Math.cos(turn);
  const sin = Math.sin(turn);
  const w = n(region.size.width) / 2;
  const h = n(region.size.height) / 2;
  const cx = n(region.center.x);
  const cy = n(region.center.y);
  const offsets: [number, number][] = [
    [-w, -h],
    [w, -h],
    [w, h],
    [-w, h],
  ];
  return offsets.map(([dx, dy]) => ({
    x: cx + dx * cos - dy * sin,
    y: cy + dx * sin + dy * cos,
  }));
}

/** The axis aligned bounds of a turned region. */
export function regionBounds(region: OrientedBox): Rect {
  const corners = regionCorners(region);
  const xs = corners.map((p) => p.x);
  const ys = corners.map((p) => p.y);
  const x = Math.min(...xs);
  const y = Math.min(...ys);
  return { x, y, width: Math.max(...xs) - x, height: Math.max(...ys) - y };
}

/** A source region takes about this share of the shorter side of the viewport when revealed. */
const REVEAL_SHARE = 0.25;
/** Revealing never zooms in further than this, in CSS px per sheet unit. */
const REVEAL_MAX_SCALE = 4;

/**
 * The zoom at which a revealed source region reads well: about a quarter of the viewport, at
 * most {@link REVEAL_MAX_SCALE}. A zoom within half and twice of it is kept, so moving through
 * the queue does not jump between zoom levels.
 */
export function revealScale(bounds: Rect, current: number, viewport: Size): number {
  const longest = Math.max(bounds.width, bounds.height, 1);
  const wanted = Math.min(
    REVEAL_MAX_SCALE,
    (REVEAL_SHARE * Math.min(viewport.width, viewport.height)) / longest,
  );
  return current >= wanted / 2 && current <= wanted * 2 ? current : wanted;
}

/** True when `inner` lies inside `outer` with `margin` to spare on every side. */
export function insideWithMargin(inner: Rect, outer: Rect, margin: number): boolean {
  return (
    inner.x >= outer.x + margin &&
    inner.y >= outer.y + margin &&
    inner.x + inner.width <= outer.x + outer.width - margin &&
    inner.y + inner.height <= outer.y + outer.height - margin
  );
}

/**
 * The part of the sheet the crop of the review card shows: the bounds of the region with a
 * margin, clipped to the sheet. `null` when the region lies off the sheet.
 */
export function cropArea(region: OrientedBox, sheet: Size): Rect | null {
  const bounds = regionBounds(region);
  const margin = Math.max(MIN_MARGIN, MARGIN_SHARE * Math.max(bounds.width, bounds.height));
  const left = Math.max(0, bounds.x - margin);
  const top = Math.max(0, bounds.y - margin);
  const right = Math.min(sheet.width, bounds.x + bounds.width + margin);
  const bottom = Math.min(sheet.height, bounds.y + bounds.height + margin);
  return right > left && bottom > top
    ? { x: left, y: top, width: right - left, height: bottom - top }
    : null;
}
