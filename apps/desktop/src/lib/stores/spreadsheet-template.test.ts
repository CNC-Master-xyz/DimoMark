import { describe, expect, it } from "vitest";
import { BLOCKING, fakeTemplateApi, templateInfo } from "$lib/test/template-fakes";
import { SpreadsheetTemplateStore } from "./spreadsheet-template.svelte";

const SETTINGS = { language: "de", open_after_export: true } as const;

function store() {
  const fake = fakeTemplateApi();
  return { fake, store: new SpreadsheetTemplateStore(fake.api, () => SETTINGS) };
}

describe("spreadsheet template store (FR-EXP-05, A.24)", () => {
  it("shows what Rust found in the chosen template", async () => {
    const { store: t } = store();
    expect(t.canExport).toBe(false);
    await t.choose();
    expect(t.info?.name).toBe("check.xlsx");
    expect(t.info?.placeholders.map((p) => p.name)).toEqual([
      "part_number",
      "c.number",
      "nonsense",
    ]);
    expect(t.canExport).toBe(true);
    expect(t.busy).toBe(false);
  });

  it("changes nothing when the dialog is cancelled", async () => {
    const { fake, store: t } = store();
    await t.choose();
    fake.next.open = { result: "cancelled" };
    await t.choose();
    expect(t.info?.name).toBe("check.xlsx");
    expect(t.refusal).toBeNull();
  });

  it("reports a refused file and keeps the template chosen before", async () => {
    const { fake, store: t } = store();
    await t.choose();
    fake.next.open = { result: "refused", reason: "unsupported", message: "old.xls: not xlsx" };
    await t.choose();
    expect(t.refusal).toEqual({ reason: "unsupported", message: "old.xls: not xlsx" });
    expect(t.info?.name).toBe("check.xlsx");
    // A good file clears the refusal.
    fake.next.open = { result: "opened", info: templateInfo({ name: "other.xlsx" }) };
    await t.choose();
    expect(t.refusal).toBeNull();
    expect(t.info?.name).toBe("other.xlsx");
  });

  it("does not export a template with a blocking problem", async () => {
    const { fake, store: t } = store();
    fake.next.open = {
      result: "opened",
      info: templateInfo({ problems: [BLOCKING], blocked: true }),
    };
    await t.choose();
    expect(t.canExport).toBe(false);
    await t.export();
    expect(fake.calls.exported).toEqual([]);
  });

  it("exports with the language and the open setting of the export options", async () => {
    const { fake, store: t } = store();
    await t.choose();
    await t.export();
    expect(fake.calls.exported).toEqual([{ language: "de", open_after: true }]);
    expect(t.done).toEqual({ fileName: "p_check.xlsx", openError: null });
    expect(t.exportRefusal).toBeNull();
  });

  it("reports a refused export and a cancelled one", async () => {
    const { fake, store: t } = store();
    await t.choose();
    fake.next.export = { result: "refused", reason: "overwrites_template", message: "same file" };
    await t.export();
    expect(t.exportRefusal?.reason).toBe("overwrites_template");
    expect(t.done).toBeNull();
    fake.next.export = { result: "cancelled" };
    await t.export();
    expect(t.exportRefusal).toBeNull();
    expect(t.done).toBeNull();
  });

  it("keeps the failure of a command", async () => {
    const { fake, store: t } = store();
    fake.api.openSpreadsheetTemplate = () =>
      Promise.resolve({
        status: "error",
        error: { kind: "no_project" },
      });
    await t.choose();
    expect(t.error).toEqual({ kind: "no_project" });
    expect(t.info).toBeNull();
    expect(t.busy).toBe(false);
  });

  it("forgets the template here and in Rust", async () => {
    const { fake, store: t } = store();
    await t.choose();
    await t.export();
    await t.clear();
    expect(t.info).toBeNull();
    expect(t.done).toBeNull();
    expect(fake.calls.closed).toBe(1);
  });
});
