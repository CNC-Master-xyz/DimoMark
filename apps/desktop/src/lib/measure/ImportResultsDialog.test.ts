// @vitest-environment happy-dom
import { flushSync, mount, tick, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { m } from "$lib/i18n";
import type { ImportPreview, ResultFileOpened } from "$lib/ipc/bindings";
import { emptyProject, loaded } from "$lib/stores/fixtures";
import { projectStore } from "$lib/stores/project.svelte";
import { ResultImportStore } from "$lib/stores/result-import.svelte";
import { fakeApi, fileInfo, preview } from "$lib/test/result-import-fakes";
import ImportResultsDialog from "./ImportResultsDialog.svelte";

let component: ReturnType<typeof mount> | null = null;
let session = 400;

beforeEach(() => {
  projectStore.load(loaded(++session, emptyProject()));
});

afterEach(() => {
  if (component) {
    void unmount(component);
    component = null;
  }
  document.body.innerHTML = "";
});

/** A store over a fake Rust whose previews are made by `previewOf`. */
function storeWith(
  previewOf: (n: number) => ImportPreview = () => preview(),
  opened: ResultFileOpened = { result: "opened", file: fileInfo() },
) {
  let n = 0;
  const { api, calls } = fakeApi({
    openResultFile: () => Promise.resolve({ status: "ok", data: opened }),
    previewResultImport: (mapping, policy) => {
      calls.previews.push({ mapping, policy });
      return Promise.resolve({ status: "ok", data: previewOf(n++) });
    },
  });
  const store = new ResultImportStore(api, {
    get isOpen() {
      return projectStore.isOpen;
    },
    attemptWith: (send) => send(),
  });
  return { store, calls };
}

async function render(store: ResultImportStore) {
  component = mount(ImportResultsDialog, { target: document.body, props: { store } });
  await store.start();
  flushSync();
  await tick();
}

const text = (id: string): string =>
  document.querySelector(`[data-testid=${id}]`)?.textContent.replace(/\s+/g, " ").trim() ?? "";

function field(label: string): HTMLInputElement | HTMLSelectElement {
  const found = [...document.querySelectorAll("label")].find((l) =>
    l.textContent.trim().startsWith(label),
  );
  const input = found?.querySelector<HTMLInputElement | HTMLSelectElement>("input, select");
  if (!input) {
    throw new Error(`no field ${label}`);
  }
  return input;
}

function button(label: string): HTMLButtonElement {
  const found = [...document.querySelectorAll("button")].find(
    (b) => b.textContent.trim() === label,
  );
  if (!found) {
    throw new Error(`no button ${label}`);
  }
  return found;
}

async function change(input: HTMLInputElement | HTMLSelectElement, value: string) {
  input.value = value;
  input.dispatchEvent(new Event("change", { bubbles: true }));
  await tick();
  flushSync();
}

describe("import results dialog (FR-MEA-04, A.4)", () => {
  it("shows the file, the mapping and the counts Rust gives", async () => {
    const { store } = storeWith(() =>
      preview({
        matched_rows: 3,
        unmatched_rows: 1,
        invalid_values: 2,
        conflicts: 1,
        unchanged: 4,
        results: 7,
        new_parts: ["3", "4"],
        issues: [{ reason: "not_a_number", row: 5, column: 2, text: "abc" }],
        issues_total: 1,
        conflict_cells: [
          {
            serial: "1",
            number: "2",
            row: 3,
            current: { type: "variable", value: "7.980" },
            incoming: { type: "attribute", value: "not_ok" },
          },
        ],
      }),
    );
    await render(store);
    expect(text("import-results-dialog")).toContain(m.import_title());
    expect(text("import-file")).toBe(
      m.import_file_text({
        name: "run.csv",
        rows: "4",
        columns: "3",
        delimiter: m.import_delimiter_semicolon(),
      }),
    );
    expect(text("import-excerpt")).toContain("7,9");
    expect(text("import-counts")).toBe(
      m.import_counts({ matched: "3", unmatched: "1", invalid: "2" }),
    );
    expect(text("import-conflicts")).toBe(m.import_conflicts({ conflicts: "1", unchanged: "4" }));
    expect(text("import-will")).toBe(m.import_will({ results: "7", parts: "2" }));
    expect(text("import-issue-list")).toBe(
      m.import_issue_line({
        row: "5",
        column: "C",
        text: "abc",
        reason: m.import_issue_not_a_number(),
      }),
    );
    expect(text("import-conflict-list")).toBe(
      m.import_conflict_line({
        serial: "1",
        number: "2",
        row: "3",
        incoming: m.result_not_ok(),
        current: "7.980",
      }),
    );
    expect(button(m.import_button()).disabled).toBe(false);
  });

  it("asks Rust again when the layout, a column, the decimal sign or the policy changes", async () => {
    const { store, calls } = storeWith();
    await render(store);
    await change(field(m.import_column_first()), "2");
    await change(field(m.import_decimal()), "comma");
    const keep = field(m.import_policy_skip());
    const replace = field(m.import_policy_replace());
    expect((keep as HTMLInputElement).checked).toBe(true);
    (replace as HTMLInputElement).checked = true;
    replace.dispatchEvent(new Event("change", { bubbles: true }));
    await tick();
    const layout = field(m.import_layout_measurements());
    (layout as HTMLInputElement).checked = true;
    layout.dispatchEvent(new Event("change", { bubbles: true }));
    await tick();
    flushSync();
    expect(
      calls.previews.map((c) => [c.mapping.layout, c.mapping.first_value_column, c.policy]),
    ).toEqual([
      ["characteristic_rows", 1, "skip"],
      ["characteristic_rows", 2, "skip"],
      ["characteristic_rows", 2, "skip"],
      ["characteristic_rows", 2, "replace"],
      ["measurement_rows", 2, "replace"],
    ]);
    expect(calls.previews[2]?.mapping.decimal).toBe("comma");
    // The other layout asks for the serial and value columns instead of the part columns.
    expect(() => field(m.import_column_serial())).not.toThrow();
    expect(() => field(m.import_column_first())).toThrow();
  });

  it("names the problem of a mapping and does not allow the import", async () => {
    const { store } = storeWith(() => preview({ problem: "same_column", results: 0 }));
    await render(store);
    expect(text("import-problem")).toContain(m.import_problem_same_column());
    expect(button(m.import_button()).disabled).toBe(true);
  });

  it("says when there is nothing to import", async () => {
    const { store } = storeWith(() => preview({ results: 0, new_parts: [] }));
    await render(store);
    expect(text("import-will")).toBe(m.import_nothing());
    expect(button(m.import_button()).disabled).toBe(true);
  });

  it("imports with the button and closes", async () => {
    const { store, calls } = storeWith();
    await render(store);
    button(m.import_button()).click();
    await tick();
    await tick();
    flushSync();
    expect(calls.applied.length).toBe(1);
    expect(store.open).toBe(false);
    // The dialog may stay in the DOM while it leaves; it must be marked closed.
    const left = document.querySelector("[data-testid=import-results-dialog]");
    expect(left === null || left.getAttribute("data-state") === "closed").toBe(true);
  });

  it("shows why a file was refused", async () => {
    const { store } = storeWith(() => preview(), {
      result: "refused",
      reason: "unsupported",
      message: "old.xls: not supported",
    });
    await render(store);
    expect(text("import-results-dialog")).toContain(
      m.import_refused({ message: m.import_file_unsupported() }),
    );
    expect(button(m.import_close())).toBeTruthy();
    expect(() => button(m.import_button())).toThrow();
  });

  it("shows no mapping for a QIF document (FR-MEA-05)", async () => {
    const mapping = {
      ...fileInfo().suggested,
      layout: "measurement_rows" as const,
      decimal: "point" as const,
    };
    const { store, calls } = storeWith(() => preview(), {
      result: "opened",
      file: fileInfo({
        name: "run.qif",
        kind: "qif",
        delimiter: null,
        rows: 5,
        columns: 3,
        suggested: mapping,
        excerpt: [
          ["Characteristic", "Serial", "Value"],
          ["1", "S-1", "7.9"],
        ],
      }),
    });
    await render(store);
    expect(text("import-file")).toBe(m.import_file_qif({ name: "run.qif", count: "4" }));
    expect(text("import-qif-hint")).toBe(m.import_qif_hint());
    // The policy stays; the layout, the columns and the saved mappings are gone.
    expect(() => field(m.import_policy_skip())).not.toThrow();
    expect(() => field(m.import_layout_rows())).toThrow();
    expect(() => field(m.import_column_number())).toThrow();
    expect(text("import-counts")).not.toBe("");
    expect(calls.previews.map((c) => c.mapping.layout)).toEqual(["measurement_rows"]);
    expect(button(m.import_button()).disabled).toBe(false);
  });

  it("closes when the project closes", async () => {
    const { store } = storeWith();
    await render(store);
    expect(store.open).toBe(true);
    projectStore.load(loaded(++session, null));
    flushSync();
    await tick();
    expect(store.open).toBe(false);
  });
});
