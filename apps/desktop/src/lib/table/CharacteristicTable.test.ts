// @vitest-environment happy-dom
import { flushSync, mount, tick, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { CommandError, NumberingPreview } from "$lib/ipc/bindings";
import { characteristic, emptyProject, loaded } from "$lib/stores/fixtures";
import { numberingStore } from "$lib/stores/numbering.svelte";
import { ProjectStore } from "$lib/stores/project.svelte";
import { SelectionStore } from "$lib/stores/selection.svelte";
import CharacteristicTable from "./CharacteristicTable.svelte";
import { fakeProjectApi, stubGridLayout } from "$lib/test/fakes";

/** Height of the scroll area the tests pretend to have, in CSS px. */
const VIEW_HEIGHT = 560;
const ROW_HEIGHT = 28;

/** A project with `count` characteristics `c1`..`cN`, numbered in placement order. */
function projectWith(count: number, locked = false) {
  const project = emptyProject();
  project.characteristics = Array.from({ length: count }, (_, i) => ({
    ...characteristic(`c${String(i + 1)}`, i + 1),
    requirement_text: `R${String(i + 1)}`,
    nominal: "10.0",
  }));
  if (locked) {
    project.numbering = {
      lock: {
        reason: "manual",
        locked_at: "2026-10-09T10:00:00Z",
        locked_by: "peter",
        given: [],
        highest_number: count,
      },
    };
  }
  return project;
}

let target: HTMLElement;
let component: ReturnType<typeof mount> | null = null;

beforeEach(() => {
  // happy-dom does no layout: give the scroll area a size so the virtualizer has a window.
  stubGridLayout({ height: VIEW_HEIGHT, width: 1200, rowHeight: ROW_HEIGHT });
  target = document.createElement("div");
  document.body.appendChild(target);
});

afterEach(() => {
  if (component) {
    void unmount(component);
    component = null;
  }
  target.remove();
  vi.restoreAllMocks();
});

async function render(count: number, locked = false) {
  const rust = fakeProjectApi();
  const project = new ProjectStore(rust.api);
  project.load(loaded(1, projectWith(count, locked)));
  const selected = new SelectionStore();
  component = mount(CharacteristicTable, { target, props: { project, selected } });
  flushSync();
  await tick();
  const grid = target.querySelector<HTMLElement>('[role="grid"]');
  if (!grid) {
    throw new Error("no grid");
  }
  return { rust, project, selected, grid };
}

function rows(): HTMLElement[] {
  return [...target.querySelectorAll<HTMLElement>('[role="row"][data-row]')];
}

function rowNumbers(): number[] {
  return rows().map((r) => Number(r.getAttribute("aria-rowindex")) - 1);
}

function key(element: HTMLElement, init: KeyboardEventInit) {
  element.dispatchEvent(new KeyboardEvent("keydown", { bubbles: true, ...init }));
  flushSync();
}

describe("characteristic table (T1.7)", () => {
  it("renders only the visible rows of 1000 characteristics", async () => {
    const { grid } = await render(1000);
    expect(grid.getAttribute("aria-rowcount")).toBe("1001");
    const shown = rows().length;
    expect(shown).toBeGreaterThan(VIEW_HEIGHT / ROW_HEIGHT - 2);
    expect(shown).toBeLessThan(VIEW_HEIGHT / ROW_HEIGHT + 2 * 8 + 2);
    expect(rowNumbers()[0]).toBe(1);

    // Scrolled to the middle: rows around 500 are rendered, still only a window of them.
    grid.scrollTop = 500 * ROW_HEIGHT;
    grid.dispatchEvent(new Event("scroll"));
    flushSync();
    const numbers = rowNumbers();
    expect(numbers.length).toBeLessThan(VIEW_HEIGHT / ROW_HEIGHT + 2 * 8 + 2);
    expect(Math.min(...numbers)).toBeGreaterThan(480);
    expect(Math.max(...numbers)).toBeLessThan(540);
  });

  it("sends a typed decimal as text in update_fields", async () => {
    const { rust, grid, selected } = await render(5);
    key(grid, { key: "ArrowDown" }); // first row
    key(grid, { key: "ArrowDown" }); // second row
    expect([...selected.ids]).toEqual(["c2"]);
    for (let i = 0; i < 3; i++) {
      key(grid, { key: "ArrowRight" });
    }
    key(grid, { key: "Enter" });
    const input = target.querySelector<HTMLInputElement>("input.editor");
    if (!input) {
      throw new Error("no editor");
    }
    expect(input.value).toBe("10.0");
    input.value = "12.50";
    input.dispatchEvent(new Event("input", { bubbles: true }));
    input.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
    await vi.waitFor(() => {
      expect(rust.commands).toEqual([
        { type: "update_fields", ids: ["c2"], values: [{ field: "nominal", value: "12.50" }] },
      ]);
    });
    await vi.waitFor(() => {
      expect(target.querySelector("input.editor")).toBeNull();
    });
  });

  it("keeps the editor open and explains a refused decimal when a value is refused", async () => {
    const { rust, grid, project } = await render(3);
    rust.answer(() => ({
      status: "error",
      error:
        'invalid args `command` for command `execute`: invalid decimal string "1,5", expected digits' as unknown as CommandError,
    }));
    key(grid, { key: "ArrowDown" });
    for (let i = 0; i < 4; i++) {
      key(grid, { key: "ArrowRight" });
    }
    key(grid, { key: "1" }); // typing starts the edit with that character
    const input = target.querySelector<HTMLInputElement>("input.editor");
    if (!input) {
      throw new Error("no editor");
    }
    expect(input.value).toBe("1");
    input.value = "1,5";
    input.dispatchEvent(new Event("input", { bubbles: true }));
    input.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
    await vi.waitFor(() => {
      expect(target.querySelector('[role="alert"]')?.textContent).toContain(
        "Not a valid number. Use digits with a point",
      );
    });
    expect(rust.commands[0]).toEqual({
      type: "update_fields",
      ids: ["c1"],
      values: [{ field: "upper_dev", value: "1,5" }],
    });
    expect(target.querySelector("input.editor")?.getAttribute("aria-invalid")).toBe("true");
    // The table shows the reason; the window wide error line does not repeat it.
    expect(project.error).toBeNull();
  });

  it("moves the selected rows with Alt+Arrow as one move_characteristics", async () => {
    const { rust, grid, selected } = await render(5);
    key(grid, { key: "ArrowDown" });
    key(grid, { key: "ArrowDown" });
    key(grid, { key: "ArrowDown", shiftKey: true });
    expect([...selected.ids]).toEqual(["c2", "c3"]);
    key(grid, { key: "ArrowDown", altKey: true });
    await vi.waitFor(() => {
      expect(rust.commands).toEqual([
        { type: "move_characteristics", ids: ["c2", "c3"], before: "c5" },
      ]);
    });
  });

  it("drops dragged rows into the gap under the pointer", async () => {
    const { rust, grid } = await render(5);
    const handle = target.querySelector<HTMLElement>('[data-row="3"] [data-handle]');
    const body = target.querySelectorAll<HTMLElement>('[role="rowgroup"]')[1];
    if (!handle || !body) {
      throw new Error("no handle");
    }
    vi.spyOn(body, "getBoundingClientRect").mockReturnValue(new DOMRect(0, 100, 1200, 140));
    grid.setPointerCapture = () => undefined;
    handle.dispatchEvent(
      new PointerEvent("pointerdown", { bubbles: true, button: 0, pointerId: 1, clientY: 205 }),
    );
    flushSync();
    // Release at the gap between row 1 and row 2 (y = 100 + 1 * 28).
    grid.dispatchEvent(
      new PointerEvent("pointerup", { bubbles: true, button: 0, pointerId: 1, clientY: 129 }),
    );
    await vi.waitFor(() => {
      expect(rust.commands).toEqual([{ type: "move_characteristics", ids: ["c4"], before: "c2" }]);
    });
  });

  it("sends the move while numbering is locked and explains Rust's refusal", async () => {
    const { rust, grid } = await render(3, true);
    rust.answer(() => ({
      status: "error",
      error: { kind: "rejected", reason: "numbering_locked", message: "numbering is locked" },
    }));
    key(grid, { key: "ArrowDown" });
    key(grid, { key: "ArrowDown", altKey: true });
    await vi.waitFor(() => {
      expect(target.querySelector('[role="alert"]')?.textContent).toContain("locked by peter");
    });
    expect(rust.commands).toEqual([{ type: "move_characteristics", ids: ["c1"], before: "c3" }]);
  });

  it("lets a dragged row drop while numbering is locked and shows the refusal", async () => {
    const { rust, grid } = await render(5, true);
    rust.answer(() => ({
      status: "error",
      error: { kind: "rejected", reason: "numbering_locked", message: "numbering is locked" },
    }));
    const handle = target.querySelector<HTMLElement>('[data-row="3"] [data-handle]');
    const body = target.querySelectorAll<HTMLElement>('[role="rowgroup"]')[1];
    if (!handle || !body) {
      throw new Error("no handle");
    }
    vi.spyOn(body, "getBoundingClientRect").mockReturnValue(new DOMRect(0, 100, 1200, 140));
    grid.setPointerCapture = () => undefined;
    handle.dispatchEvent(
      new PointerEvent("pointerdown", { bubbles: true, button: 0, pointerId: 1, clientY: 205 }),
    );
    flushSync();
    grid.dispatchEvent(
      new PointerEvent("pointerup", { bubbles: true, button: 0, pointerId: 1, clientY: 129 }),
    );
    await vi.waitFor(() => {
      expect(rust.commands).toEqual([{ type: "move_characteristics", ids: ["c4"], before: "c2" }]);
    });
    await vi.waitFor(() => {
      expect(target.querySelector('[role="alert"]')?.textContent).toContain("locked by peter");
    });
  });

  it("shows an unlocked-state refusal of a move in the UI language", async () => {
    const { rust, grid } = await render(3);
    rust.answer(() => ({
      status: "error",
      error: {
        kind: "rejected",
        reason: "invalid_move_target",
        message: "cannot move characteristics before one of themselves",
      },
    }));
    key(grid, { key: "ArrowDown" });
    key(grid, { key: "ArrowDown", altKey: true });
    await vi.waitFor(() => {
      expect(target.querySelector('[role="alert"]')?.textContent).toContain(
        "Not moved: Characteristics cannot be moved before one of themselves.",
      );
    });
  });

  it("keeps the active cell when the table deselects its own active row", async () => {
    const { grid, selected } = await render(20);
    key(grid, { key: "ArrowDown" });
    key(grid, { key: "ArrowDown" });
    key(grid, { key: "ArrowDown", shiftKey: true });
    expect([...selected.ids]).toEqual(["c2", "c3"]);
    // Space on the active row (c3) deselects it. The selection effect must not treat this as a
    // selection made elsewhere and jump to the first selected row (c2).
    key(grid, { key: " " });
    await tick();
    flushSync();
    expect([...selected.ids]).toEqual(["c2"]);
    const activeRow = target.querySelector(".cell.active")?.closest("[data-row]");
    expect(activeRow?.getAttribute("aria-rowindex")).toBe("4");
  });

  it("keeps the active cell when Ctrl+click deselects the active row", async () => {
    const { grid, selected } = await render(20);
    key(grid, { key: "ArrowDown" });
    key(grid, { key: "ArrowDown" });
    key(grid, { key: "ArrowDown", shiftKey: true });
    const cell = target.querySelector<HTMLElement>('[data-row="2"] [data-col="2"]');
    if (!cell) {
      throw new Error("no cell");
    }
    cell.dispatchEvent(
      new PointerEvent("pointerdown", {
        bubbles: true,
        button: 0,
        ctrlKey: true,
        metaKey: true,
      }),
    );
    await tick();
    flushSync();
    expect([...selected.ids]).toEqual(["c2"]);
    const activeRow = target.querySelector(".cell.active")?.closest("[data-row]");
    expect(activeRow?.getAttribute("aria-rowindex")).toBe("4");
  });

  it("still follows a selection made elsewhere after the table changed it", async () => {
    const { grid, selected } = await render(1000);
    key(grid, { key: "ArrowDown" });
    await tick();
    selected.select(["c700"]);
    flushSync();
    expect(grid.scrollTop).toBeGreaterThan(600 * ROW_HEIGHT);
  });

  it("keeps printable keys on non-text cells from reaching the window shortcuts", async () => {
    const { grid } = await render(3);
    key(grid, { key: "ArrowDown" });
    // Column 0 is the number: not editable.
    const plus = new KeyboardEvent("keydown", { key: "+", bubbles: true, cancelable: true });
    grid.dispatchEvent(plus);
    expect(plus.defaultPrevented).toBe(true);
    expect(target.querySelector("input.editor")).toBeNull();
    // A choice cell (kind) is not opened by typing either, but the key is consumed.
    key(grid, { key: "ArrowRight" });
    const minus = new KeyboardEvent("keydown", { key: "-", bubbles: true, cancelable: true });
    grid.dispatchEvent(minus);
    expect(minus.defaultPrevented).toBe(true);
    // Ctrl/Cmd combinations are not consumed.
    const combo = new KeyboardEvent("keydown", {
      key: "0",
      ctrlKey: true,
      bubbles: true,
      cancelable: true,
    });
    grid.dispatchEvent(combo);
    expect(combo.defaultPrevented).toBe(false);
  });

  it("follows the shared selection and opens the requirement for a focus request", async () => {
    const { grid, selected } = await render(1000);
    selected.select(["c700"]);
    flushSync();
    expect(grid.scrollTop).toBeGreaterThan(600 * ROW_HEIGHT);
    grid.dispatchEvent(new Event("scroll"));
    flushSync();
    const row = target.querySelector('[role="row"][aria-rowindex="701"]');
    expect(row?.getAttribute("aria-selected")).toBe("true");

    selected.focus("c3", "table");
    flushSync();
    grid.scrollTop = 0;
    grid.dispatchEvent(new Event("scroll"));
    flushSync();
    expect([...selected.ids]).toEqual(["c3"]);
    const input = target.querySelector<HTMLInputElement>("input.editor");
    expect(input?.value).toBe("R3");
    expect(input?.getAttribute("aria-label")).toBe("Requirement");
  });

  it("only shows the row for a focus request of the drawing, whose editor has the keys", async () => {
    const { grid, selected } = await render(1000);
    selected.focus("c800", "viewport");
    flushSync();
    expect(grid.scrollTop).toBeGreaterThan(700 * ROW_HEIGHT);
    grid.dispatchEvent(new Event("scroll"));
    flushSync();
    expect([...selected.ids]).toEqual(["c800"]);
    expect(target.querySelector("input.editor")).toBeNull();
    expect(grid.getAttribute("aria-activedescendant")).toBe("ct-c800-requirement_text");
  });

  it("selects a row it starts to edit, so the drawing rings its balloon", async () => {
    const { grid, selected } = await render(3);
    key(grid, { key: "ArrowDown" });
    key(grid, { key: "ArrowDown" });
    key(grid, { key: " " });
    expect(selected.isEmpty).toBe(true);
    key(grid, { key: "ArrowRight" });
    key(grid, { key: "ArrowRight" });
    key(grid, { key: "x" });
    expect([...selected.ids]).toEqual(["c2"]);
    expect(selected.focusRequest?.from).toBe("table");
    expect(target.querySelector<HTMLInputElement>("input.editor")?.value).toBe("x");
  });
});

describe("rule column (T2.8)", () => {
  it("shows the rule with the draft and no tolerance markers", async () => {
    const rust = fakeProjectApi();
    const project = new ProjectStore(rust.api);
    const data = projectWith(2);
    const [first, second] = data.characteristics;
    if (first && second) {
      first.derivation = {
        rule: { rule: "fit", table: { id: "iso-286", version: 2 }, fit: "f7", range: null },
        draft: true,
        hints: [],
        conversion: null,
        geometric: null,
      };
      second.derivation = {
        rule: { rule: "no_tolerance_defined" },
        draft: false,
        hints: [],
        conversion: null,
        geometric: null,
      };
    }
    project.load(loaded(1, data));
    component = mount(CharacteristicTable, {
      target,
      props: { project, selected: new SelectionStore() },
    });
    flushSync();
    await tick();
    const cell = (n: number) => target.querySelector(`[data-row="${String(n)}"] [id$="-rule"]`);
    expect(cell(0)?.textContent).toContain("Fit table");
    expect(cell(0)?.querySelector('[data-badge="draft"]')).not.toBeNull();
    expect(cell(1)?.querySelector('[data-badge="no_tolerance"] svg')).not.toBeNull();
    expect(cell(1)?.querySelector('[data-badge="draft"]')).toBeNull();
  });
});

describe("ghost numbers (T2.7, FR-BAL-05)", () => {
  // The preview is set by hand here; the store of the app window would otherwise replace it
  // with what Rust says for its project (none in this test).
  beforeEach(() => {
    numberingStore.stopFollowing();
  });
  afterEach(() => {
    numberingStore.setPreviewing(false);
  });

  it("shows the previewed number next to the number, bold only when it changes", async () => {
    await render(3);
    expect(target.querySelector(".ghost")).toBeNull();

    numberingStore.previewing = true;
    numberingStore.preview = {
      strategy: "view_clockwise",
      entries: [
        { id: "c1", number: "2" },
        { id: "c2", number: "2" },
      ],
      changed: 1,
    } as NumberingPreview;
    flushSync();
    await tick();

    const ghost = (n: number) =>
      target.querySelector<HTMLElement>(`[data-row="${String(n)}"] .ghost`);
    expect(ghost(0)?.textContent).toBe("→2");
    expect(ghost(0)?.classList.contains("changed")).toBe(true);
    expect(ghost(0)?.getAttribute("title")).toBe("New number 2");
    expect(ghost(1)?.textContent).toBe("→2");
    expect(ghost(1)?.classList.contains("changed")).toBe(false);
    // A characteristic without an entry shows no ghost.
    expect(ghost(2)).toBeNull();

    numberingStore.setPreviewing(false);
    flushSync();
    await tick();
    expect(target.querySelector(".ghost")).toBeNull();
  });
});
