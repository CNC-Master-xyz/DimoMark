// @vitest-environment happy-dom
/**
 * The Detect dialog (A.12, FR-REC-03, FR-DOC-08): the choice of sheets, progress with Cancel,
 * the result per sheet, sheets without PDF text, and the title block offer.
 */
import { flushSync, mount, unmount } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import { m } from "$lib/i18n";
import { DetectionStore } from "$lib/stores/detection.svelte";
import { loaded } from "$lib/stores/fixtures";
import { ProjectStore } from "$lib/stores/project.svelte";
import { view } from "$lib/stores/view.svelte";
import { fakeProjectApi } from "$lib/test/fakes";
import DetectDialog from "./DetectDialog.svelte";
import { fakeDetectionApi, sheetResult, summary, titleBlockOffer } from "$lib/test/detect-fakes";

let component: ReturnType<typeof mount> | null = null;

afterEach(() => {
  if (component) {
    void unmount(component);
    component = null;
  }
  document.body.innerHTML = "";
});

/** The element `selector` finds; fails the test without one. */
function must<T extends Element = HTMLElement>(selector: string): T {
  const found = document.querySelector<T>(selector);
  if (!found) {
    throw new Error(`no ${selector}`);
  }
  return found;
}

async function render() {
  const rust = fakeDetectionApi();
  const project = new ProjectStore(fakeProjectApi().api);
  project.load(loaded(2));
  const detection = new DetectionStore(rust.api, project, rust.tolerance);
  await detection.connect();
  component = mount(DetectDialog, {
    target: document.body,
    props: { detection, shown: { id: "sheet-2", number: 2 }, sheetCount: 2 },
  });
  flushSync();
  return { ...rust, detection };
}

/** Opens the dialog, starts a run on all sheets and returns while it runs. */
async function running() {
  const setup = await render();
  setup.detection.open();
  flushSync();
  must<HTMLButtonElement>("button[data-action=detect]").click();
  await vi.waitFor(() => {
    expect(setup.detection.current.state).toBe("running");
  });
  flushSync();
  expect(document.querySelector("[data-testid=detect-progress]")).not.toBeNull();
  return setup;
}

describe("detect dialog (A.12)", () => {
  it("is closed until Detect is chosen", async () => {
    await render();
    expect(document.querySelector("[data-testid=detect]")).toBeNull();
  });

  it("offers the sheet on screen and all sheets", async () => {
    const { detection, calls } = await render();
    detection.open();
    flushSync();
    const text = must("[data-testid=detect]").textContent;
    expect(text).toContain(m.detect_scope_sheet({ number: "2" }));
    expect(text).toContain(m.detect_scope_all({ count: "2" }));
    const sheet = must<HTMLInputElement>("input[value=sheet]");
    sheet.click();
    flushSync();
    expect(detection.scope).toBe("sheet");
    must<HTMLButtonElement>("button[data-action=detect]").click();
    await vi.waitFor(() => {
      expect(calls).toEqual(["start sheet sheet-2"]);
    });
  });

  it("shows progress and cancels the run", async () => {
    const { calls, finish, detection } = await running();
    const close = [...document.querySelectorAll("button")].find(
      (b) => b.textContent.trim() === m.detect_cancel(),
    );
    expect(close).toBeDefined();
    close?.click();
    await vi.waitFor(() => {
      expect(calls).toContain("cancel 7");
    });
    flushSync();
    expect(document.body.textContent).toContain(m.detect_cancelling());
    finish({ id: 7, outcome: { state: "cancelled" } });
    flushSync();
    expect(must("[data-testid=detect-cancelled]").textContent).toContain(m.detect_cancelled());
    expect(detection.current.state).toBe("cancelled");
  });

  it("shows the result per sheet and a sheet without PDF text", async () => {
    const { finish } = await running();
    const scan = { ...sheetResult(2, 0), has_text: false, truncated: true };
    finish({ id: 7, outcome: { state: "done", summary: summary([sheetResult(1, 4), scan]) } });
    flushSync();
    const result = must("[data-testid=detect-result]").textContent;
    expect(result).toContain(m.detect_added_other({ count: "4" }));
    expect(result).toContain(
      m.detect_sheet_line({ number: "1", added: "4", skipped: "2", uncovered: "3" }),
    );
    expect(result).toContain(m.detect_sheet_no_text({ number: "2" }));
    expect(result).toContain(m.detect_sheet_truncated({ number: "2" }));
    expect(result).toContain(m.detect_links({ count: "1" }));
    expect(result).toContain(m.detect_check_all());
    expect(document.querySelector("[data-testid=detect-title-block]")).toBeNull();
  });

  it("marks a sheet read by OCR as experimental (A.30)", async () => {
    const { finish } = await running();
    const scan = { ...sheetResult(2, 3), ocr: true };
    finish({ id: 7, outcome: { state: "done", summary: summary([sheetResult(1, 4), scan]) } });
    flushSync();
    const result = must("[data-testid=detect-result]").textContent;
    expect(result).toContain(m.detect_sheet_ocr({ number: "2" }));
    expect(result).not.toContain(m.detect_sheet_ocr({ number: "1" }));
    expect(result).not.toContain(m.detect_sheet_no_text({ number: "2" }));
  });

  it("says when nothing new was found and offers no review queue", async () => {
    const { finish } = await running();
    finish({ id: 7, outcome: { state: "done", summary: summary([sheetResult(1, 0)]) } });
    flushSync();
    expect(must("[data-testid=detect-result]").textContent).toContain(m.detect_added_none());
    expect(document.querySelector("button[data-action=show-queue]")).toBeNull();
  });

  it("opens the review queue and closes", async () => {
    const { finish, detection } = await running();
    finish({ id: 7, outcome: { state: "done", summary: summary() } });
    flushSync();
    must<HTMLButtonElement>("button[data-action=show-queue]").click();
    flushSync();
    expect(view.current).toBe("review");
    expect(detection.current.state).toBe("closed");
  });

  it("offers the title block and takes the ticked settings over", async () => {
    const { finish, calls } = await running();
    finish({
      id: 7,
      outcome: { state: "done", summary: summary([sheetResult(1, 2)], titleBlockOffer()) },
    });
    flushSync();
    const block = must("[data-testid=detect-title-block]");
    expect(block.textContent).toContain("A-100");
    expect(block.textContent).toContain(m.detect_setting_unavailable());
    expect(block.textContent).toContain(m.detect_setting_current({ value: "Bolt" }));
    const unavailable = must<HTMLInputElement>("[data-setting=part_name] input");
    expect(unavailable.disabled).toBe(true);
    must<HTMLInputElement>("[data-setting=part_number] input").click();
    flushSync();
    must<HTMLButtonElement>("button[data-action=take-over]").click();
    await vi.waitFor(() => {
      expect(calls).toContain("take over 1 [general_tolerance]");
    });
    await vi.waitFor(() => {
      flushSync();
      expect(block.textContent).toContain(m.detect_taken());
    });
    expect(document.querySelector("button[data-action=take-over]")).toBeNull();
  });

  it("shows a changed project with a way to run again", async () => {
    const { finish, detection } = await running();
    finish({ id: 7, outcome: { state: "project_changed" } });
    flushSync();
    expect(document.body.textContent).toContain(m.detect_project_changed());
    must<HTMLButtonElement>("button[data-action=again]").click();
    flushSync();
    expect(detection.current.state).toBe("choose");
  });
});
