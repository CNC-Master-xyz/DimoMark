// @vitest-environment happy-dom
/**
 * The import dialog of a new drawing revision (A.20, FR-RVC-01, FR-RVC-03): the plan summary,
 * the sheet pairing and the import with a label, every choice sent to Rust.
 */
import { flushSync, mount, unmount } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import { m } from "$lib/i18n";
import { loaded } from "$lib/stores/fixtures";
import { ProjectStore } from "$lib/stores/project.svelte";
import { RevisionStore } from "$lib/stores/revisions.svelte";
import { fakeProjectApi } from "$lib/test/fakes";
import { fakeRevisionApi, importView } from "./fixtures";
import RevisionImportDialog from "./RevisionImportDialog.svelte";

let component: ReturnType<typeof mount> | null = null;

afterEach(() => {
  clear();
});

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

async function render() {
  const rust = fakeRevisionApi();
  const project = new ProjectStore(fakeProjectApi().api);
  project.load(loaded(1));
  const revisions = new RevisionStore(rust.api, project);
  await revisions.connect();
  component = mount(RevisionImportDialog, { target: document.body, props: { revisions } });
  flushSync();
  return { ...rust, revisions };
}

async function ready(view = importView()) {
  const setup = await render();
  await setup.revisions.start();
  flushSync();
  await vi.waitFor(() => {
    expect(document.querySelector("[data-testid=revision-progress]")).not.toBeNull();
  });
  setup.finish({ id: 7, outcome: { state: "ready", import: view } });
  flushSync();
  await vi.waitFor(() => {
    expect(document.querySelector("[data-testid=revision-summary]")).not.toBeNull();
  });
  return setup;
}

describe("revision import dialog (A.20)", () => {
  it("is closed until an import starts", async () => {
    await render();
    expect(document.querySelector("[data-testid=revision-import]")).toBeNull();
  });

  it("shows the counts of the plan, leaving out the empty ones", async () => {
    await ready();
    const summary = must("[data-testid=revision-summary]");
    const shown = [...summary.querySelectorAll("dt")].map((dt) => dt.getAttribute("data-count"));
    expect(shown).toEqual(["unchanged", "changed", "moved", "removed", "new"]);
    expect(summary.textContent).toContain(m.revision_count_unchanged());
    expect(summary.textContent).toContain("18");
    expect(document.body.textContent).toContain(m.revision_import_lead({ file: "part-b.pdf" }));
  });

  it("sends a corrected sheet pair to Rust", async () => {
    const { calls } = await ready();
    const select = must<HTMLSelectElement>("[data-testid=revision-pairs] select");
    expect(select.value).toBe("0");
    select.value = "none";
    select.dispatchEvent(new Event("change", { bubbles: true }));
    await vi.waitFor(() => {
      expect(calls).toContain("pair 7 [null]");
    });
    await vi.waitFor(() => {
      flushSync();
      expect(document.body.textContent).toContain(m.revision_pair_unpaired());
    });
  });

  it("does not offer an old sheet that another new sheet is compared with", async () => {
    const view = importView();
    const first = view.plan.pairs[0];
    if (!first) {
      throw new Error("no pair");
    }
    view.plan.pairs.push({
      ...first,
      new_sheet: "00000000-0000-4000-8000-0000000000c2",
      new_index: 1,
      old_index: 1,
    });
    await ready(view);
    const [one, two] = document.querySelectorAll<HTMLSelectElement>(
      "[data-testid=revision-pairs] select",
    );
    const disabled = (select: HTMLSelectElement | undefined) =>
      [...(select?.options ?? [])].filter((o) => o.disabled).map((o) => o.value);
    expect(disabled(one)).toEqual(["1"]);
    expect(disabled(two)).toEqual(["0"]);
  });

  it("imports with the typed label", async () => {
    const { calls, revisions } = await ready();
    const input = must<HTMLInputElement>("[data-testid=revision-import] input");
    input.value = "C";
    input.dispatchEvent(new Event("input", { bubbles: true }));
    flushSync();
    must<HTMLButtonElement>("button[data-action=import]").click();
    await vi.waitFor(() => {
      expect(calls).toContain("apply 7 C");
    });
    await vi.waitFor(() => {
      expect(revisions.import.state).toBe("closed");
    });
  });
});
