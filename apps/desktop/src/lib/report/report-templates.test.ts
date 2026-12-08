import { describe, expect, it } from "vitest";
import type { AppSettings, Project } from "$lib/ipc/bindings";
import { DEFAULT_SETTINGS } from "$lib/stores/settings.svelte";
import { ReportTemplateStore, type ReportTemplateDeps } from "./report-templates.svelte";
import { ACME, BROKEN, BUNDLED, fakeTemplateApi, templates } from "./template-fixtures";

function setup(chosen: string | null = null, profile: string[] | null = null) {
  const rust = fakeTemplateApi(templates([BUNDLED, ACME, BROKEN]));
  const updates: AppSettings[] = [];
  const deps: ReportTemplateDeps = {
    settings: {
      current: DEFAULT_SETTINGS,
      update: (change) => {
        updates.push({ ...DEFAULT_SETTINGS, ...change });
        return Promise.resolve(true);
      },
    },
    exports: { template: chosen, document: "inspection_report" },
    project: {
      project:
        profile === null
          ? null
          : ({ profile: { export: { templates: profile } } } as unknown as Project),
      session: 1,
    },
  };
  const store = new ReportTemplateStore(rust.api, deps);
  return { store, rust, deps, updates };
}

describe("report template store (A.22)", () => {
  it("loads the list and what the choice stands for", async () => {
    const { store, rust } = setup();
    await store.load();
    expect(rust.asked).toEqual(["list -"]);
    expect(store.templates?.entries.map((e) => e.folder)).toEqual([
      null,
      "acme-forms",
      "half-done",
    ]);
    expect(store.templates?.selected).toBeNull();
    expect(store.error).toBeNull();
  });

  it("remembers a choice in the settings and asks for the list again", async () => {
    const { store, rust, deps, updates } = setup();
    await store.choose("acme-forms");
    expect(deps.exports.template).toBe("acme-forms");
    expect(updates.map((u) => u.export.report_template)).toEqual(["acme-forms"]);
    expect(rust.asked).toEqual(["list acme-forms"]);
    expect(store.templates?.selected).toBe("acme-forms");
  });

  it("reports a chosen template that is not installed, and uses the bundled one", async () => {
    const { store } = setup("gone");
    await store.load();
    expect(store.templates?.missing).toBe("gone");
    expect(store.templates?.selected).toBeNull();
  });

  it("tells what an import installed and what it left out", async () => {
    const { store, rust } = setup();
    rust.answerImport({
      result: "imported",
      imported: ["acme-forms"],
      skipped: [{ name: "old", problem: { reason: "id_taken", message: "id old is installed" } }],
    });
    await store.importPack();
    expect(store.notice).toEqual({
      kind: "imported",
      imported: ["acme-forms"],
      skipped: [{ name: "old", problem: { reason: "id_taken", message: "id old is installed" } }],
    });
    expect(store.busy).toBe(false);
    expect(rust.asked).toEqual(["import", "list -"]);
  });

  it("says nothing for a cancelled dialog", async () => {
    const { store, rust } = setup();
    await store.importPack();
    await store.exportPack("acme-forms");
    expect(store.notice).toBeNull();
    expect(rust.asked).toEqual(["import", "list -", "export acme-forms", "list -"]);
  });

  it("names the written pack and removes a folder", async () => {
    const { store, rust } = setup();
    rust.answerExport({ result: "exported", file_name: "acme-forms.dimopack" });
    await store.exportPack("acme-forms");
    expect(store.notice).toEqual({ kind: "exported", file: "acme-forms.dimopack" });
    await store.remove("acme-forms", "acme-forms");
    expect(store.notice).toEqual({ kind: "removed", name: "acme-forms" });
    expect(store.templates?.entries.map((e) => e.folder)).toEqual([null, "half-done"]);
  });

  it("keeps the reason of a failed action", async () => {
    const { store, rust } = setup();
    rust.api.importReportTemplates = () =>
      Promise.resolve({
        status: "error",
        error: { kind: "export", reason: "template_pack_invalid", message: "not a zip" },
      });
    await store.importPack();
    expect(store.error).toEqual({
      kind: "export",
      reason: "template_pack_invalid",
      message: "not a zip",
    });
    expect(store.notice).toBeNull();
  });

  it("takes the template of a profile for the session and keeps the remembered choice", async () => {
    const { store, rust, deps, updates } = setup(null, ["acme-forms/first-article"]);
    rust.answerProfile({ template: "acme-forms", document: "first_article", missing: null });
    await store.followProfile().refresh();
    expect(deps.exports.template).toBe("acme-forms");
    expect(deps.exports.document).toBe("first_article");
    expect(updates).toEqual([]);
  });

  it("shows a template of a profile that is not installed", async () => {
    const { store, rust, deps } = setup(null, ["gone/inspection-report"]);
    rust.answerProfile({ template: null, document: "inspection_report", missing: "gone" });
    await store.followProfile().refresh();
    expect(store.profileMissing).toBe("gone");
    expect(deps.exports.template).toBeNull();
  });
});
