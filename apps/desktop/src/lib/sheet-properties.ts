/**
 * Sheet rotation, unit and scale (T1.8, FR-DOC-05, D-20). The values live in the project and
 * change only through the undoable `update_sheet` command; this module builds that command and
 * holds the choices of the properties panel. Rust validates every value.
 */

import type { Command, Patch, Rotation, Scale, Sheet, SheetField, Unit } from "$lib/ipc/bindings";
import { documentStore } from "$lib/stores/document.svelte";
import { projectStore } from "$lib/stores/project.svelte";

/** Length units a sheet can use. Never inferred from the sheet size (D-20). */
export const SHEET_UNITS: readonly Unit[] = ["mm", "in"];

/** Common scales of the select, as `drawing:actual`: 2:1 enlarges, 1:2 reduces. */
export const SCALE_PRESETS: readonly Scale[] = [
  { drawing: 50, actual: 1 },
  { drawing: 20, actual: 1 },
  { drawing: 10, actual: 1 },
  { drawing: 5, actual: 1 },
  { drawing: 2, actual: 1 },
  { drawing: 1, actual: 1 },
  { drawing: 1, actual: 2 },
  { drawing: 1, actual: 5 },
  { drawing: 1, actual: 10 },
  { drawing: 1, actual: 20 },
  { drawing: 1, actual: 50 },
  { drawing: 1, actual: 100 },
];

export function sameScale(a: Scale, b: Scale): boolean {
  return a.drawing === b.drawing && a.actual === b.actual;
}

/** Text of a scale such as `1:2`. */
export function scaleText(scale: Scale): string {
  return `${String(scale.drawing)}:${String(scale.actual)}`;
}

/** The preset equal to `scale`, or `undefined` for a custom scale. */
export function presetFor(scale: Scale): Scale | undefined {
  return SCALE_PRESETS.find((p) => sameScale(p, scale));
}

/** Largest scale part, far beyond any drawing and well inside `u32`. */
export const MAX_SCALE_PART = 1_000_000;

/** A scale part typed by the user: whole number from 1 to {@link MAX_SCALE_PART}, else `null`. */
export function parseScalePart(text: string): number | null {
  const trimmed = text.trim();
  if (!/^\d{1,7}$/.test(trimmed)) {
    return null;
  }
  const value = Number(trimmed);
  return value >= 1 && value <= MAX_SCALE_PART ? value : null;
}

/** What to change on a sheet; omitted values stay as they are. */
export interface SheetChange {
  rotation?: Rotation;
  unit?: Unit;
  scale?: Scale;
}

/** The `update_sheet` command for `change`: only the given values, the scale as its two parts. */
export function updateSheetCommand(sheet: Sheet, change: SheetChange): Command {
  const values: SheetField[] = [];
  if (change.rotation !== undefined) {
    values.push({ field: "rotation", value: change.rotation });
  }
  if (change.unit !== undefined) {
    values.push({ field: "unit", value: change.unit });
  }
  if (change.scale !== undefined) {
    values.push({ field: "scale_drawing", value: change.scale.drawing });
    values.push({ field: "scale_actual", value: change.scale.actual });
  }
  return { type: "update_sheet", sheet: sheet.id, values };
}

/** The sheet of the project that is on screen, or `undefined`. */
export function shownSheet(): Sheet | undefined {
  return projectStore.sheets[documentStore.sheet];
}

/** Changes the shown sheet. Resolves when the project shows the change. */
export function updateShownSheet(change: SheetChange): Promise<Patch | undefined> {
  const sheet = shownSheet();
  return sheet
    ? projectStore.execute(updateSheetCommand(sheet, change))
    : Promise.resolve(undefined);
}

/**
 * Sets one part of the scale of the shown sheet. The command carries only that part and Rust
 * applies it to the sheet as it is then, so typing both parts fast keeps both (T3.18, MF F4).
 */
export function setShownScalePart(part: keyof Scale, value: number): Promise<Patch | undefined> {
  const sheet = shownSheet();
  if (sheet === undefined) {
    return Promise.resolve(undefined);
  }
  const field = part === "drawing" ? "scale_drawing" : "scale_actual";
  return projectStore.execute({
    type: "update_sheet",
    sheet: sheet.id,
    values: [{ field, value }],
  });
}

/**
 * Turns the shown sheet by `steps` quarter turns, clockwise when positive. The command carries
 * the turn, not the result: Rust applies it to the sheet as it is then, so quick key presses
 * add up (MF D.6).
 */
export async function rotateShownSheet(steps: number): Promise<void> {
  const sheet = shownSheet();
  if (sheet) {
    await projectStore.execute({
      type: "update_sheet",
      sheet: sheet.id,
      values: [{ field: "rotate_by", value: steps }],
    });
  }
}
