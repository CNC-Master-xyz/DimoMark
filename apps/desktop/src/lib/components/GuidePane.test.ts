// @vitest-environment happy-dom
import { flushSync, mount, tick, unmount } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import { m } from "$lib/i18n";
import type { AppSettings, GuideProgress, GuideStep, SettingsView } from "$lib/ipc/bindings";
import { emptyProject, loaded } from "$lib/stores/fixtures";
import { GuideStore } from "$lib/stores/guide.svelte";
import { ProjectStore } from "$lib/stores/project.svelte";
import { DEFAULT_SETTINGS, SettingsStore } from "$lib/stores/settings.svelte";
import { fakeProjectApi, ok } from "$lib/test/fakes";
import GuidePane from "./GuidePane.svelte";

const STEPS: GuideStep[] = [
  "open_demo",
  "place_balloon",
  "box_select",
  "tolerance",
  "measure",
  "report",
];

/** Rust's answer with these steps done. */
function progress(done: GuideStep[]): GuideProgress {
  return {
    on_demo: done.includes("open_demo"),
    steps: STEPS.map((step) => ({ step, done: done.includes(step) })),
    complete: done.length === STEPS.length,
  };
}

let component: ReturnType<typeof mount> | null = null;
let target: HTMLElement;
let stop: (() => void) | null = null;

afterEach(() => {
  stop?.();
  stop = null;
  if (component) {
    void unmount(component);
    component = null;
  }
  target.remove();
});

/** The pane over a fake Rust: `rust.done` is what the project holds, as Rust reads it. */
async function setup(stored: Partial<AppSettings> = { guide_open: true, first_run_done: true }) {
  const rust = { done: [] as GuideStep[], asked: 0, opened: [] as boolean[] };
  const view = (settings: AppSettings): SettingsView => ({
    settings,
    os_user_name: "anna",
    first_run_pending: !settings.first_run_done,
    ocr: { built: false, allowed: true, folder: "", missing: [] },
  });
  const sent: AppSettings[] = [];
  const settings = new SettingsStore({
    get: () => Promise.resolve(view({ ...DEFAULT_SETTINGS, ...stored })),
    set: (s) => {
      sent.push(s);
      return ok(view(s));
    },
  });
  await settings.load();
  const project = new ProjectStore(
    fakeProjectApi({
      overrides: {
        openDemoDrawing: (discard) => {
          rust.opened.push(discard);
          rust.done = ["open_demo"];
          project.load(loaded(2, emptyProject()));
          return ok(null);
        },
      },
    }).api,
  );
  const guide = new GuideStore(
    {
      guideProgress: () => {
        rust.asked += 1;
        return ok(progress(rust.done));
      },
    },
    project,
    settings,
  );
  guide.follow();
  stop = () => {
    guide.stopFollowing();
  };
  target = document.createElement("div");
  document.body.append(target);
  component = mount(GuidePane, { target, props: { guide } });
  flushSync();
  await tick();
  return { rust, guide, project, settings, sent };
}

function pane(): HTMLElement | null {
  return target.querySelector("[data-testid=guide-pane]");
}

function doneSteps(): string[] {
  return [...target.querySelectorAll<HTMLElement>("li[data-done=true]")].map(
    (li) => li.dataset.step ?? "",
  );
}

function button(text: string): HTMLButtonElement {
  const found = [...target.querySelectorAll("button")].find((b) => b.textContent.trim() === text);
  if (!found) {
    throw new Error(`no button ${text}`);
  }
  return found;
}

describe("guided example (R.8, NFR-UX-02)", () => {
  it("lists the six steps in order, none done without the demo drawing", async () => {
    await setup();
    await vi.waitFor(() => {
      expect(target.querySelectorAll("li").length).toBe(6);
    });
    expect(pane()?.querySelector("h2")?.textContent).toBe(m.guide_title());
    const titles = [...target.querySelectorAll("li h3")].map((h) =>
      h.textContent.replace(/\s+/g, " ").trim(),
    );
    expect(titles).toEqual([
      `${m.guide_open_demo_title()} (${m.guide_step_open()})`,
      `${m.guide_place_balloon_title()} (${m.guide_step_open()})`,
      `${m.guide_box_select_title()} (${m.guide_step_open()})`,
      `${m.guide_tolerance_title()} (${m.guide_step_open()})`,
      `${m.guide_measure_title()} (${m.guide_step_open()})`,
      `${m.guide_report_title()} (${m.guide_step_open()})`,
    ]);
    expect(doneSteps()).toEqual([]);
    // Open steps show their number, the first one offers the demo drawing.
    expect(target.querySelector("li[data-step=box_select] span")?.textContent).toBe("3");
    expect(button(m.cmd_open_demo())).not.toBeNull();
  });

  it("opens the demo drawing from the first step and ticks what Rust reports", async () => {
    const { rust, project } = await setup();
    await vi.waitFor(() => {
      expect(rust.asked).toBeGreaterThan(0);
    });
    button(m.cmd_open_demo()).click();
    await vi.waitFor(() => {
      expect(doneSteps()).toEqual(["open_demo"]);
    });
    expect(rust.opened).toEqual([false]);
    expect(target.querySelector("[data-action=guide_open_demo]")).toBeNull();
    // A done step shows a check mark and says so in words (shape and text, not color alone).
    const first = target.querySelector("li[data-step=open_demo]");
    expect(first?.querySelector("svg")).not.toBeNull();
    expect(first?.querySelector("h3")?.textContent).toContain(m.guide_step_done());

    // The project changes: the pane asks Rust again and never decides a step itself.
    const asked = rust.asked;
    rust.done = ["open_demo", "place_balloon", "tolerance"];
    project.load(loaded(3, emptyProject()));
    await vi.waitFor(() => {
      expect(doneSteps()).toEqual(["open_demo", "place_balloon", "tolerance"]);
    });
    expect(rust.asked).toBeGreaterThan(asked);
    expect(target.querySelector("[data-testid=guide-complete]")).toBeNull();
  });

  it("says when every step is done and offers Close", async () => {
    const { rust, project } = await setup();
    rust.done = [...STEPS];
    project.load(loaded(4, emptyProject()));
    await vi.waitFor(() => {
      expect(target.querySelector("[data-testid=guide-complete]")?.textContent).toContain(
        m.guide_complete(),
      );
    });
    expect(button(m.close())).not.toBeNull();
  });

  it("is skipped with one click, stays closed and opens again", async () => {
    const { guide, sent, rust } = await setup();
    await vi.waitFor(() => {
      expect(pane()).not.toBeNull();
    });
    button(m.setup_skip()).click();
    await vi.waitFor(() => {
      expect(pane()).toBeNull();
    });
    expect(sent.at(-1)?.guide_open).toBe(false);
    // Closed: nothing is asked any more.
    const asked = rust.asked;
    await tick();
    expect(rust.asked).toBe(asked);
    // Help or the File page open it again.
    await guide.open();
    await vi.waitFor(() => {
      expect(pane()).not.toBeNull();
    });
    expect(sent.at(-1)?.guide_open).toBe(true);
    expect(rust.asked).toBeGreaterThan(asked);
  });

  it("stays hidden under the first run dialog and while it is closed", async () => {
    await setup({ guide_open: true, first_run_done: false });
    expect(pane()).toBeNull();
    stop?.();
    if (component) {
      void unmount(component);
      component = null;
    }
    target.remove();
    await setup({ guide_open: false, first_run_done: true });
    expect(pane()).toBeNull();
  });
});
