/**
 * What is left to look at after a drawing revision import (A.20, FR-RVC-03), read from the
 * project as Rust stores it: the import marks changed and removed characteristics with their
 * revision state, sets carried characteristics that moved or were carried by position only to
 * `proposed`, and adds new dimensions as pending proposals of the revision engine. View state
 * only: every action on an item is a Rust command.
 */

import { m } from "$lib/i18n";
import type {
  CharId,
  Characteristic,
  OrientedBox,
  Project,
  ProposalId,
  RevisionState,
  SheetId,
} from "$lib/ipc/bindings";

/** Engine name of proposals the revision import added (`dimo_core::REVISION_ENGINE`). */
export const REVISION_ENGINE = "dimo-revision";

/** The kinds of items, in the order the list shows them. */
export const ITEM_KINDS = ["changed", "new", "check", "removed"] as const;
export type RevisionItemKind = (typeof ITEM_KINDS)[number];

export type RevisionItem =
  | {
      /** Other text at the place: accept the new reading or keep the old values. */
      kind: "changed";
      key: string;
      id: CharId;
      number: string;
      oldText: string;
      newText: string | null;
      sheet: SheetId | null;
      region: OrientedBox | null;
    }
  | {
      /** A dimension found only on the new revision: accept or reject the proposal. */
      kind: "new";
      key: string;
      id: ProposalId;
      text: string;
      sheet: SheetId;
      region: OrientedBox;
    }
  | {
      /** Carried over, but moved or without text to compare: mark it checked. */
      kind: "check";
      key: string;
      id: CharId;
      number: string;
      text: string;
      sheet: SheetId | null;
      region: OrientedBox | null;
    }
  | {
      /** Not found on the new revision: delete it or keep it (it stays out of the reports). */
      kind: "removed";
      key: string;
      id: CharId;
      number: string;
      text: string;
      sheet: SheetId | null;
      region: OrientedBox | null;
    };

/** The sheet IDs of the current revision. */
export function currentSheets(project: Project): Set<SheetId> {
  const revision = project.revisions.find((r) => r.id === project.current_revision);
  return new Set(revision?.sheets.map((s) => s.id) ?? []);
}

function sourceOn(c: Characteristic, sheets: Set<SheetId> | null) {
  return c.sources.find((s) => sheets === null || sheets.has(s.sheet)) ?? c.sources[0] ?? null;
}

/** The items left after a revision import, grouped by kind, in placement order. */
export function revisionItems(project: Project): RevisionItem[] {
  const sheets = currentSheets(project);
  const groups: Record<RevisionItemKind, RevisionItem[]> = {
    changed: [],
    new: [],
    check: [],
    removed: [],
  };
  for (const c of project.characteristics) {
    if (c.revision_state === "changed") {
      const source = sourceOn(c, sheets);
      groups.changed.push({
        kind: "changed",
        key: `c:${c.id}`,
        id: c.id,
        number: c.number,
        oldText: c.requirement_text,
        newText: source?.raw_text ?? null,
        sheet: source?.sheet ?? null,
        region: source?.region ?? null,
      });
    } else if (c.revision_state === "removed") {
      const source = sourceOn(c, null);
      groups.removed.push({
        kind: "removed",
        key: `c:${c.id}`,
        id: c.id,
        number: c.number,
        text: c.requirement_text,
        sheet: source?.sheet ?? null,
        region: source?.region ?? null,
      });
    } else if (c.origin === "carried_over" && c.status === "proposed") {
      const source = sourceOn(c, sheets);
      groups.check.push({
        kind: "check",
        key: `c:${c.id}`,
        id: c.id,
        number: c.number,
        text: c.requirement_text,
        sheet: source?.sheet ?? null,
        region: source?.region ?? null,
      });
    }
  }
  for (const p of project.proposals) {
    const q = p.proposal;
    if (
      !p.rejected &&
      sheets.has(q.source.sheet) &&
      (q.engines ?? []).some((e) => e.name === REVISION_ENGINE)
    ) {
      groups.new.push({
        kind: "new",
        key: `p:${p.id}`,
        id: p.id,
        text: q.requirement_text,
        sheet: q.source.sheet,
        region: q.source.region,
      });
    }
  }
  return ITEM_KINDS.flatMap((kind) => groups[kind]);
}

/** The revision states the table filter offers; `all` shows every row. */
export const STATE_FILTERS = ["all", "unchanged", "changed", "new", "removed"] as const;
export type StateFilter = (typeof STATE_FILTERS)[number];

/** True if characteristic `c` passes `filter`. */
export function passesFilter(c: Characteristic, filter: StateFilter): boolean {
  return filter === "all" || c.revision_state === filter;
}

/** The marker shape of a revision state: shape plus color, never color alone. */
export function stateMarker(state: RevisionState): string {
  switch (state) {
    case "changed":
      return "◆";
    case "new":
      return "+";
    case "removed":
      return "✕";
    case "unchanged":
      return "";
  }
}

/** The labels of the two actions of an item (Enter, Backspace); `null`: no second action. */
export function actionLabels(item: RevisionItem): [string, string | null] {
  switch (item.kind) {
    case "changed":
      return [m.revision_action_accept_new(), m.revision_action_keep_old()];
    case "new":
      return [m.revision_action_accept(), m.revision_action_reject()];
    case "check":
      return [m.revision_action_checked(), null];
    case "removed":
      return [m.revision_action_keep(), m.revision_action_delete()];
  }
}

/** The label of a revision state. */
export function revisionStateLabel(state: RevisionState): string {
  switch (state) {
    case "unchanged":
      return m.revision_state_unchanged();
    case "changed":
      return m.revision_state_changed();
    case "new":
      return m.revision_state_new();
    case "removed":
      return m.revision_state_removed();
  }
}

/** The label of a table filter choice. */
export function filterLabel(filter: StateFilter): string {
  return filter === "all" ? m.revision_state_all() : revisionStateLabel(filter);
}
