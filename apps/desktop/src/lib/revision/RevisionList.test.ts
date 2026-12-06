// @vitest-environment happy-dom
/** The keyboard walk-through of a revision comparison (A.20, FR-RVC-03). */
import { flushSync, mount, unmount } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import { SHEET_ID } from "$lib/stores/fixtures";
import type { RevisionItem } from "./items";
import RevisionList from "./RevisionList.svelte";

const REGION = { center: { x: 1, y: 1 }, size: { width: 2, height: 2 }, angle: 0 };

const ITEMS: RevisionItem[] = [
  {
    kind: "changed",
    key: "c:a",
    id: "a",
    number: "1",
    oldText: "25 ±0.1",
    newText: "25 ±0.2",
    sheet: SHEET_ID,
    region: REGION,
  },
  { kind: "check", key: "c:b", id: "b", number: "2", text: "12", sheet: SHEET_ID, region: REGION },
  { kind: "removed", key: "c:c", id: "c", number: "3", text: "8", sheet: SHEET_ID, region: null },
];

let component: ReturnType<typeof mount> | null = null;

afterEach(() => {
  clear();
});

const LIST = "[data-testid=revision-list]";

/** The element `selector` finds; fails the test without one. */
function must<T extends Element = HTMLElement>(selector: string): T {
  const found = document.querySelector<T>(selector);
  if (!found) {
    throw new Error(`no ${selector}`);
  }
  return found;
}

/** Unmounts the component and empties the page. */
function clear() {
  if (component) {
    void unmount(component);
    component = null;
  }
  document.body.innerHTML = "";
}

function render(selected: string | null, items: RevisionItem[] = ITEMS) {
  const onSelect = vi.fn<(item: RevisionItem) => void>();
  const onAction = vi.fn<(item: RevisionItem, action: 0 | 1) => void>();
  component = mount(RevisionList, {
    target: document.body,
    props: { items, selected, onSelect, onAction },
  });
  flushSync();
  return { onSelect, onAction };
}

function press(target: HTMLElement, key: string) {
  target.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true }));
}

describe("revision list (A.20)", () => {
  it("moves with the arrow keys and starts at the first item", () => {
    const { onSelect } = render(null);
    press(must(LIST), "ArrowDown");
    expect(onSelect).toHaveBeenLastCalledWith(ITEMS[0]);
    clear();
    const second = render("c:a");
    press(must(LIST), "ArrowDown");
    expect(second.onSelect).toHaveBeenLastCalledWith(ITEMS[1]);
    press(must(LIST), "ArrowUp");
    expect(second.onSelect).toHaveBeenLastCalledWith(ITEMS[0]);
  });

  it("stops at the ends", () => {
    const { onSelect } = render("c:c");
    press(must(LIST), "ArrowDown");
    expect(onSelect).toHaveBeenLastCalledWith(ITEMS[2]);
  });

  it("takes the first action with Enter and the second with Backspace", () => {
    const { onAction } = render("c:a");
    press(must(LIST), "Enter");
    expect(onAction).toHaveBeenLastCalledWith(ITEMS[0], 0);
    press(must(LIST), "Backspace");
    expect(onAction).toHaveBeenLastCalledWith(ITEMS[0], 1);
  });

  it("has no second action for a position check", () => {
    const { onAction } = render("c:b");
    press(must(LIST), "Delete");
    expect(onAction).not.toHaveBeenCalled();
    expect(document.querySelector("[data-action=second]")).toBeNull();
    must<HTMLButtonElement>("[data-action=first]").click();
    expect(onAction).toHaveBeenCalledWith(ITEMS[1], 0);
  });

  it("shows old and new text of a changed item and a done note when empty", () => {
    render("c:a");
    const changed = must("[data-kind=changed]");
    expect(changed.textContent).toContain("25 ±0.1");
    expect(changed.textContent).toContain("25 ±0.2");
    clear();
    render(null, []);
    expect(document.querySelector("[data-testid=revision-list-done]")).not.toBeNull();
  });
});
