/**
 * The detection store (A.12, FR-REC-03, FR-DOC-08): the job with progress and cancel, its end,
 * and the take over of the title block, against a fake of the Rust commands.
 */
import { describe, expect, it } from "vitest";
import type { JobProgress } from "$lib/ipc/bindings";
import { fakeDetectionApi, sheetResult, summary, titleBlockOffer } from "$lib/test/detect-fakes";
import { fakeProjectApi, ok } from "$lib/test/fakes";
import { DetectionStore, type DetectionApi } from "./detection.svelte";
import { loaded } from "./fixtures";
import { ProjectStore } from "./project.svelte";

function setup(overrides: Partial<DetectionApi> = {}, open = true) {
  const rust = fakeDetectionApi(overrides, { count: 3, removing: false });
  const projectApi = fakeProjectApi();
  const project = new ProjectStore(projectApi.api);
  if (open) {
    project.load(loaded(2));
  }
  const store = new DetectionStore(rust.api, project, rust.tolerance);
  return { ...rust, store, project };
}

describe("detection store (A.12)", () => {
  it("opens with the choice of sheets, all sheets by default", () => {
    const { store } = setup();
    expect(store.current.state).toBe("closed");
    store.open();
    expect(store.current.state).toBe("choose");
    expect(store.scope).toBe("all");
  });

  it("runs the job on all sheets, shows its progress and then the summary", async () => {
    const { store, calls, progress, finish } = setup();
    await store.connect();
    store.open();
    await store.start("sheet-1");
    expect(calls).toEqual(["start all"]);
    expect(store.current).toEqual({ state: "running", job: 7, fraction: 0, cancelling: false });
    expect(store.running).toBe(true);
    progress({ id: 7, fraction: 0.5, message: "" } satisfies JobProgress);
    progress({ id: 8, fraction: 0.9, message: "" } satisfies JobProgress);
    progress({ id: 7, fraction: null, message: "" } satisfies JobProgress);
    expect(store.current).toMatchObject({ state: "running", fraction: 0.5 });
    finish({ id: 7, outcome: { state: "done", summary: summary() } });
    expect(store.current).toEqual({ state: "done", summary: summary() });
    expect(store.running).toBe(false);
  });

  it("runs on the sheet on screen when the user chose it", async () => {
    const { store, calls } = setup();
    store.open();
    store.scope = "sheet";
    await store.start("sheet-2");
    expect(calls).toEqual(["start sheet sheet-2"]);
  });

  it("does not start without a project", async () => {
    const { store, calls } = setup({}, false);
    store.open();
    await store.start(undefined);
    expect(calls).toEqual([]);
    expect(store.current.state).toBe("choose");
  });

  it("takes an end that came before the job ID", async () => {
    const rust = fakeDetectionApi();
    const store = new DetectionStore(
      {
        ...rust.api,
        startDetection: () => {
          rust.finish({ id: 7, outcome: { state: "done", summary: summary() } });
          return ok(7);
        },
      },
      (() => {
        const project = new ProjectStore(fakeProjectApi().api);
        project.load(loaded(1));
        return project;
      })(),
      rust.tolerance,
    );
    await store.connect();
    store.open();
    await store.start(undefined);
    expect(store.current.state).toBe("done");
  });

  it("cancels the job when the dialog is closed while it runs", async () => {
    const { store, calls, finish } = setup();
    await store.connect();
    store.open();
    await store.start(undefined);
    await store.close();
    expect(calls).toContain("cancel 7");
    expect(store.current).toMatchObject({ state: "running", cancelling: true });
    await store.cancel();
    expect(calls.filter((c) => c.startsWith("cancel"))).toHaveLength(1);
    finish({ id: 7, outcome: { state: "cancelled" } });
    expect(store.current.state).toBe("cancelled");
    await store.close();
    expect(store.current.state).toBe("closed");
  });

  it("cancels a job closed while it was starting", async () => {
    let answer: (id: number) => void = () => undefined;
    const { store, calls } = setup({
      startDetection: () =>
        new Promise((resolve) => {
          answer = (id) => {
            resolve({ status: "ok", data: id });
          };
        }),
    });
    await store.connect();
    store.open();
    const started = store.start(undefined);
    expect(store.current.state).toBe("starting");
    await store.close();
    answer(7);
    await started;
    expect(calls).toContain("cancel 7");
    expect(store.current).toMatchObject({ state: "running", cancelling: true });
  });

  it("shows a changed project and a failed run", async () => {
    const { store, finish } = setup();
    await store.connect();
    store.open();
    await store.start(undefined);
    finish({ id: 7, outcome: { state: "project_changed" } });
    expect(store.current.state).toBe("project_changed");
    store.open();
    await store.start(undefined);
    finish({
      id: 7,
      outcome: { state: "failed", error: { kind: "task_failed", message: "boom" } },
    });
    expect(store.current).toMatchObject({ state: "failed" });
  });

  it("shows a command that could not start the job", async () => {
    const { store } = setup({
      startDetection: () =>
        Promise.resolve({ status: "error", error: { kind: "no_project" } } as const),
    });
    store.open();
    await store.start(undefined);
    expect(store.current).toEqual({ state: "failed", error: { kind: "no_project" } });
  });

  it("ticks the settings the offer can take over and sends the choice", async () => {
    const { store, finish, calls, offers } = setup();
    await store.connect();
    store.open();
    await store.start(undefined);
    finish({
      id: 7,
      outcome: { state: "done", summary: summary([sheetResult(1, 2)], titleBlockOffer()) },
    });
    expect(store.chosen).toEqual(["part_number", "general_tolerance"]);
    store.toggle("part_number", false);
    expect(store.chosen).toEqual(["general_tolerance"]);
    expect(await store.takeOverTitleBlock()).toBe(true);
    expect(calls).toContain("take over 1 [general_tolerance]");
    expect(store.takeOver.state).toBe("taken");
    expect(offers).toEqual([{ count: 3, removing: false }]);
  });

  it("offers no take over without a title block", async () => {
    const { store, finish, calls } = setup();
    await store.connect();
    store.open();
    await store.start(undefined);
    finish({ id: 7, outcome: { state: "done", summary: summary() } });
    expect(store.chosen).toEqual([]);
    expect(await store.takeOverTitleBlock()).toBe(false);
    expect(calls.some((c) => c.startsWith("take over"))).toBe(false);
  });

  it("shows a failed take over", async () => {
    const { store, finish } = setup({
      takeOverTitleBlock: () =>
        Promise.resolve({ status: "error", error: { kind: "no_project" } } as const),
    });
    await store.connect();
    store.open();
    await store.start(undefined);
    finish({
      id: 7,
      outcome: { state: "done", summary: summary([sheetResult(1, 2)], titleBlockOffer()) },
    });
    expect(await store.takeOverTitleBlock()).toBe(false);
    expect(store.takeOver).toEqual({ state: "failed", error: { kind: "no_project" } });
  });
});
