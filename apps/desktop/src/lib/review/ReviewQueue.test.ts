// @vitest-environment happy-dom
import { flushSync, mount, tick, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { Command, Patch } from "$lib/ipc/bindings";
import { emptyProject, loaded } from "$lib/stores/fixtures";
import { projectStore } from "$lib/stores/project.svelte";
import { reviewStore } from "$lib/stores/review.svelte";
import { view } from "$lib/stores/view.svelte";
import { entry, pending, queueOf } from "./fixtures";
import ReviewCard from "./ReviewCard.svelte";
import ReviewQueue from "./ReviewQueue.svelte";

const LIST_HEIGHT = 200;
let session = 7000;
let target: HTMLElement;
const mounted: ReturnType<typeof mount>[] = [];
let commands: Command[] = [];

/** happy-dom does no layout: the list gets a height so the virtualizer has a window. */
function stubListLayout(rowHeight: number) {
  const height = function (this: HTMLElement) {
    return this.getAttribute("role") === "listbox" ? LIST_HEIGHT : 0;
  };
  vi.spyOn(HTMLElement.prototype, "offsetHeight", "get").mockImplementation(height);
  vi.spyOn(HTMLElement.prototype, "clientHeight", "get").mockImplementation(height);
  vi.spyOn(HTMLElement.prototype, "offsetWidth", "get").mockReturnValue(900);
  vi.spyOn(HTMLElement.prototype, "clientWidth", "get").mockReturnValue(900);
  vi.spyOn(HTMLElement.prototype, "scrollHeight", "get").mockImplementation(function (
    this: HTMLElement,
  ) {
    return this.getAttribute("role") === "listbox" ? reviewStore.entries.length * rowHeight : 0;
  });
}

function threeEntries() {
  return queueOf([
    entry(1, "proposal", "proposed", 300, ["nominal"]),
    entry(2, "characteristic", "accepted", 600),
    entry(3, "proposal", "proposed", 950),
  ]);
}

async function render(queue = threeEntries()) {
  const project = { ...emptyProject(), proposals: [pending("p1", 300), pending("p3", 950)] };
  project.characteristics = [
    {
      ...(await import("$lib/stores/fixtures")).characteristic("c2", 2),
      status: "accepted",
    },
  ];
  projectStore.load(loaded(++session, project));
  view.setTab("review");
  reviewStore.queue = queue;
  reviewStore.activeKey = null;
  reviewStore.select(0);
  reviewStore.explanation = "From the drawing: 2.5 ±0.1";
  mounted.push(mount(ReviewQueue, { target }), mount(ReviewCard, { target }));
  flushSync();
  await tick();
  flushSync();
  const list = target.querySelector<HTMLElement>("[data-testid='review-list']");
  if (list === null) {
    throw new Error("no list");
  }
  return list;
}

function press(element: HTMLElement, key: string) {
  element.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true }));
  flushSync();
}

beforeEach(() => {
  // The parts of Tauri the crop uses: the tile URL base, and commands that fail.
  Object.assign(window, {
    __TAURI_INTERNALS__: {
      convertFileSrc: (path: string, scheme: string) => `${scheme}://localhost/${path}`,
      invoke: () => Promise.reject(new Error("outside Tauri")),
    },
  });
  reviewStore.stopFollowing();
  stubListLayout(36);
  commands = [];
  vi.spyOn(projectStore, "execute").mockImplementation((command: Command) => {
    commands.push(command);
    return Promise.resolve<Patch>({ changes: [] });
  });
  target = document.createElement("div");
  document.body.append(target);
});

afterEach(() => {
  for (const c of mounted.splice(0)) {
    void unmount(c);
  }
  target.remove();
  vi.restoreAllMocks();
  reviewStore.queue = null;
  reviewStore.activeKey = null;
  projectStore.load(loaded(++session, null));
  view.setTab("home");
});

describe("review queue and card (A.10, FR-REV-02 to FR-REV-04)", () => {
  it("lists the entries in Rust's order with confidence, state and unsure fields", async () => {
    await render();
    const rows = [...target.querySelectorAll<HTMLElement>("[role=option]")];
    expect(rows.map((r) => r.dataset.item)).toEqual([
      "proposal:p1",
      "characteristic:c2",
      "proposal:p3",
    ]);
    expect(rows[0]?.querySelector("[data-field=confidence]")?.textContent).toContain("30%");
    expect(rows[0]?.querySelector("[data-field=unsure]")?.textContent).toBe("Unsure: Nominal");
    expect(rows[1]?.querySelector("[data-field=state]")?.textContent).toContain("Accepted");
    expect(rows[0]?.getAttribute("aria-selected")).toBe("true");
    expect(target.querySelector("[data-testid=review-counts]")?.textContent).toContain(
      "2 proposed · 1 accepted · 0 verified · 0 rejected",
    );
  });

  it("shows the active entry in the card with the unsure fields marked", async () => {
    await render();
    const card = target.querySelector<HTMLElement>("[data-testid=review-card]");
    expect(card?.querySelector("h2")?.textContent.trim()).toBe("Proposal");
    const nominal = card?.querySelector<HTMLInputElement>("input[data-field=nominal]");
    expect(nominal?.value).toBe("p1.5");
    expect(nominal?.dataset.unsure).toBe("true");
    expect(
      card?.querySelector("input[data-field=requirement_text]")?.hasAttribute("data-unsure"),
    ).toBe(false);
    expect(card?.querySelector("[data-field=explanation]")?.textContent).toContain("2.5 ±0.1");
    // FR-REV-03: the source cut out of the drawing, from tiles of the tile service.
    const crop = card?.querySelector("[data-testid=source-crop]");
    expect(crop?.getAttribute("aria-label")).toBe("Source on the drawing: 1.5");
    expect(crop?.querySelector("img")?.getAttribute("src")).toMatch(/^dimo:\/\/localhost\/tile\//);
  });

  it("is driven by the keyboard: accept, verify, reject, move, edit", async () => {
    const list = await render();
    list.focus();
    // Enter accepts the proposal and moves to the next entry.
    press(list, "Enter");
    await tick();
    expect(commands.at(-1)).toEqual({ type: "accept_pending", ids: ["p1"], insert_after: null });
    expect(reviewStore.activeKey).toBe("characteristic:c2");
    // V marks the characteristic as verified and moves on.
    press(list, "v");
    await tick();
    expect(commands.at(-1)).toEqual({ type: "set_status", ids: ["c2"], status: "verified" });
    expect(reviewStore.activeKey).toBe("proposal:p3");
    // V on a proposal does nothing: it is accepted first.
    press(list, "v");
    expect(commands).toHaveLength(2);
    // K goes back, J forward.
    press(list, "k");
    expect(reviewStore.activeKey).toBe("characteristic:c2");
    press(list, "j");
    expect(reviewStore.activeKey).toBe("proposal:p3");
    // R rejects; the last entry hands over to the one before.
    press(list, "r");
    await tick();
    expect(commands.at(-1)).toEqual({
      type: "set_proposals_rejected",
      ids: ["p3"],
      rejected: true,
    });
    expect(reviewStore.activeKey).toBe("characteristic:c2");
    // E moves into the card's first field, which keeps its keys; Esc goes back to the list.
    press(list, "e");
    flushSync();
    const field = document.activeElement;
    if (!(field instanceof HTMLInputElement)) {
      throw new Error("E did not focus a field");
    }
    expect(field.dataset.field).toBe("requirement_text");
    press(field, "r");
    expect(commands).toHaveLength(3);
    field.value = "2.6";
    field.dispatchEvent(new Event("change", { bubbles: true }));
    await tick();
    expect(commands.at(-1)).toEqual({
      type: "update_fields",
      ids: ["c2"],
      values: [{ field: "requirement_text", value: "2.6" }],
    });
    press(field, "Escape");
    expect(document.activeElement).toBe(list);
  });

  it("renders only the rows in view of a long queue", async () => {
    const many = queueOf(
      Array.from({ length: 500 }, (_, i) => entry(i + 1, "proposal", "proposed", i)),
    );
    const list = await render(many);
    const rows = list.querySelectorAll("[role=option]").length;
    expect(rows).toBeGreaterThan(0);
    expect(rows).toBeLessThan(40);
    list.focus();
    press(list, "End");
    for (let i = 0; i < 30; i++) {
      press(list, "ArrowDown");
    }
    expect(reviewStore.activeIndex).toBe(30);
  });

  it("says what to do when there is nothing to review", async () => {
    await render(queueOf([]));
    const empty = target.querySelector("[data-testid=review-empty]");
    expect(empty?.textContent).toContain("Nothing to review");
    expect(target.querySelector("[data-testid=review-card-empty]")).not.toBeNull();
  });
});
