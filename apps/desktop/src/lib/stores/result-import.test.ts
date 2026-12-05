import { describe, expect, it, vi } from "vitest";
import type { ImportPreview, ResultFileOpened } from "$lib/ipc/bindings";
import { SUGGESTED, fakeApi, preview } from "$lib/test/result-import-fakes";
import { ResultImportStore, type ResultImportProject } from "./result-import.svelte";

function ok<T>(data: T) {
  return Promise.resolve({ status: "ok" as const, data });
}

const project: ResultImportProject = {
  isOpen: true,
  attemptWith: (send) => send(),
};

describe("result import store (FR-MEA-04, A.4)", () => {
  it("opens with the suggested mapping and asks for a preview", async () => {
    const { api, calls } = fakeApi();
    const store = new ResultImportStore(api, project);
    expect(store.open).toBe(false);
    await store.start();
    expect(store.open).toBe(true);
    expect(store.mapping).toEqual(SUGGESTED);
    expect(store.preview?.results).toBe(6);
    expect(calls.previews).toEqual([{ mapping: SUGGESTED, policy: "skip" }]);
    expect(store.canImport).toBe(true);
  });

  it("does nothing when the dialog is cancelled or no project is open", async () => {
    const cancelled = fakeApi({
      openResultFile: () => ok<ResultFileOpened>({ result: "cancelled" }),
    });
    const store = new ResultImportStore(cancelled.api, project);
    await store.start();
    expect(store.open).toBe(false);
    expect(cancelled.calls.previews).toEqual([]);

    const { api } = fakeApi();
    const none = new ResultImportStore(api, { ...project, isOpen: false });
    await none.start();
    expect(none.open).toBe(false);
  });

  it("shows a refused file without a mapping", async () => {
    const { api, calls } = fakeApi({
      openResultFile: () =>
        ok<ResultFileOpened>({ result: "refused", reason: "not_text", message: "x.bin: not text" }),
    });
    const store = new ResultImportStore(api, project);
    await store.start();
    expect(store.open).toBe(true);
    expect(store.refusal).toEqual({ reason: "not_text", message: "x.bin: not text" });
    expect(store.file).toBeNull();
    expect(store.canImport).toBe(false);
    expect(calls.previews).toEqual([]);
    await store.close();
    expect(store.open).toBe(false);
    expect(calls.closed).toBe(1);
  });

  it("asks again for every change of the mapping and of the policy", async () => {
    const { api, calls } = fakeApi();
    const store = new ResultImportStore(api, project);
    await store.start();
    await store.setMapping({ layout: "measurement_rows", serial_column: 2, value_column: 1 });
    await store.setPolicy("replace");
    expect(calls.previews.map((c) => [c.mapping.layout, c.policy])).toEqual([
      ["characteristic_rows", "skip"],
      ["measurement_rows", "skip"],
      ["measurement_rows", "replace"],
    ]);
    expect(calls.previews[2]?.mapping.serial_column).toBe(2);
  });

  it("drops the answer of an older preview that arrives late", async () => {
    const waiting: ((p: ImportPreview) => void)[] = [];
    const { api } = fakeApi({
      previewResultImport: () =>
        new Promise((resolve) => {
          waiting.push((p) => resolve({ status: "ok", data: p }));
        }),
    });
    const store = new ResultImportStore(api, project);
    const started = store.start();
    await vi.waitFor(() => {
      expect(waiting.length).toBe(1);
    });
    const second = store.setMapping({ decimal: "comma" });
    await vi.waitFor(() => {
      expect(waiting.length).toBe(2);
    });
    waiting[1]?.(preview({ results: 2 }));
    await second;
    waiting[0]?.(preview({ results: 99 }));
    await started;
    expect(store.preview?.results).toBe(2);
  });

  it("cannot import with a problem or without values", async () => {
    const { api } = fakeApi({
      previewResultImport: () => ok(preview({ problem: "same_column", results: 0 })),
    });
    const store = new ResultImportStore(api, project);
    await store.start();
    expect(store.canImport).toBe(false);
    expect(await store.apply()).toBe(false);

    const empty = fakeApi({ previewResultImport: () => ok(preview({ results: 0 })) });
    const none = new ResultImportStore(empty.api, project);
    await none.start();
    expect(none.canImport).toBe(false);
  });

  it("imports with the mapping and the policy, then closes and remembers what it did", async () => {
    const { api, calls } = fakeApi();
    const store = new ResultImportStore(api, project);
    await store.start();
    await store.setPolicy("replace");
    expect(await store.apply()).toBe(true);
    expect(calls.applied).toEqual([{ mapping: SUGGESTED, policy: "replace" }]);
    expect(store.done).toEqual({ results: 6, newParts: 2, fileName: "run.csv" });
    expect(store.open).toBe(false);
    expect(calls.closed).toBe(1);
  });

  it("keeps the dialog open and shows Rust's refusal", async () => {
    const error = { kind: "no_project" } as const;
    const { api } = fakeApi({
      applyResultImport: () => Promise.resolve({ status: "error", error }),
    });
    const store = new ResultImportStore(api, project);
    await store.start();
    expect(await store.apply()).toBe(false);
    expect(store.error).toEqual(error);
    expect(store.open).toBe(true);
    expect(store.done).toBeNull();
  });

  it("saves, chooses and deletes mappings of the user", async () => {
    const { api } = fakeApi();
    const store = new ResultImportStore(api, project);
    await store.start();
    await store.setMapping({ decimal: "comma", first_value_column: 3 });
    expect(await store.saveProfile("  CMM run ")).toBe(true);
    expect(store.profiles.map((p) => p.name)).toEqual(["CMM run"]);
    expect(store.profile).toBe("CMM run");

    await store.setMapping({ decimal: "point" });
    expect(store.profile, "an edited mapping is not the saved one").toBe("");
    await store.chooseProfile("CMM run");
    expect(store.mapping?.decimal).toBe("comma");
    expect(store.mapping?.first_value_column).toBe(3);
    expect(store.profile).toBe("CMM run");

    await store.chooseProfile("");
    expect(store.mapping).toEqual(SUGGESTED);

    await store.chooseProfile("CMM run");
    await store.deleteProfile("CMM run");
    expect(store.profiles).toEqual([]);
    expect(store.profile).toBe("");
  });

  it("shows Rust's refusal of a name", async () => {
    const error = { kind: "invalid_argument", reason: "profile_name", message: "empty" } as const;
    const { api } = fakeApi({
      saveResultImportProfile: () => Promise.resolve({ status: "error", error }),
    });
    const store = new ResultImportStore(api, project);
    await store.start();
    expect(await store.saveProfile(" ")).toBe(false);
    expect(store.error).toEqual(error);
  });
});
