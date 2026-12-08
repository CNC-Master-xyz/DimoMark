// @vitest-environment happy-dom
/**
 * The template card of the Report tab (A.22, FR-EXP-07, FR-EXP-08): the choice, the folders that
 * cannot be used with their reason, the notice for a template that is missing, the empty state and
 * pack import, export and removal.
 */
import { flushSync, mount, unmount } from "svelte";
import { afterEach, describe, expect, it } from "vitest";
import type { AppSettings } from "$lib/ipc/bindings";
import { DEFAULT_SETTINGS } from "$lib/stores/settings.svelte";
import ReportTemplateCard from "./ReportTemplateCard.svelte";
import { ReportTemplateStore } from "./report-templates.svelte";
import { ACME, BROKEN, BUNDLED, fakeTemplateApi, templates } from "./template-fixtures";

let target: HTMLElement | null = null;
let component: ReturnType<typeof mount> | null = null;

afterEach(() => {
  if (component) {
    void unmount(component);
    component = null;
  }
  target?.remove();
});

async function render(entries = [BUNDLED, ACME, BROKEN], chosen: string | null = null) {
  const rust = fakeTemplateApi(templates(entries));
  const saved: AppSettings[] = [];
  const exports = { template: chosen, document: "inspection_report" as const };
  const store = new ReportTemplateStore(rust.api, {
    settings: {
      current: DEFAULT_SETTINGS,
      update: (change) => {
        saved.push({ ...DEFAULT_SETTINGS, ...change });
        return Promise.resolve(true);
      },
    },
    exports,
    project: { project: null, session: 0 },
  });
  target = document.createElement("div");
  document.body.append(target);
  component = mount(ReportTemplateCard, { target, props: { store } });
  await store.load();
  flushSync();
  const root = target;
  return {
    root,
    rust,
    store,
    saved,
    exports,
    text: () => root.textContent.replace(/\s+/g, " ").trim(),
    click: async (selector: string) => {
      root.querySelector<HTMLElement>(selector)?.click();
      await new Promise((resolve) => setTimeout(resolve, 0));
      flushSync();
    },
  };
}

describe("report template card (A.22)", () => {
  it("lists the bundled set and the sets of the user with their reports", async () => {
    const card = await render();
    const options = [...card.root.querySelectorAll("option")].map((o) => o.textContent.trim());
    expect(options).toEqual(["Bundled template", "acme-forms (version 3)"]);
    const acme = card.root.querySelector('[data-template="acme-forms"]');
    expect(acme?.textContent).toContain("Reports in this template: Inspection report");
    expect(acme?.textContent).toContain("PDF only, no spreadsheet.");
    expect(card.text()).toContain("Template folder: C:/Users/example/config/report-templates");
  });

  it("says why a folder cannot be used and offers to remove it", async () => {
    const card = await render();
    const broken = card.root.querySelector('[data-template-broken="half-done"]');
    expect(broken?.textContent).toContain("half-done");
    expect(broken?.textContent).toContain("Cannot be used");
    expect(broken?.textContent).toContain("the folder has no template.toml");
    expect(broken?.textContent).toContain("half-done: template.toml is missing");
    expect(broken?.querySelector('[data-action="template-remove"]')).not.toBeNull();
  });

  it("shows an empty state when the user has no template yet", async () => {
    const card = await render([BUNDLED]);
    expect(card.root.querySelector('[data-testid="template-empty"]')?.textContent).toContain(
      "No templates of your own yet",
    );
  });

  it("chooses a template, remembers it and says nothing is wrong", async () => {
    const card = await render();
    const select = card.root.querySelector("select");
    if (select === null) {
      throw new Error("no select");
    }
    select.value = "acme-forms";
    select.dispatchEvent(new Event("change", { bubbles: true }));
    await new Promise((resolve) => setTimeout(resolve, 0));
    flushSync();
    expect(card.exports.template).toBe("acme-forms");
    expect(card.saved.map((s) => s.export.report_template)).toEqual(["acme-forms"]);
    expect(card.root.querySelector('[data-testid="template-missing"]')).toBeNull();
  });

  it("tells that the chosen template is not installed and the bundled one is used", async () => {
    const card = await render([BUNDLED, ACME], "gone");
    expect(card.root.querySelector('[data-testid="template-missing"]')?.textContent).toContain(
      "The template gone is not installed. The bundled template is used.",
    );
  });

  it("asks before it removes a template", async () => {
    const card = await render();
    await card.click('[data-template="acme-forms"] [data-action="template-remove"]');
    expect(card.root.querySelector('[data-testid="template-remove-ask"]')?.textContent).toContain(
      "Remove the template acme-forms from this computer?",
    );
    expect(card.rust.asked.filter((a) => a.startsWith("remove"))).toEqual([]);
    await card.click('[data-action="template-remove-yes"]');
    expect(card.rust.asked).toContain("remove acme-forms");
    expect(card.text()).toContain("Removed acme-forms.");
    expect(card.root.querySelector('[data-template="acme-forms"]')).toBeNull();
  });

  it("imports a pack and shows the sets that were left out with the reason", async () => {
    const card = await render();
    card.rust.answerImport({
      result: "imported",
      imported: ["acme-forms"],
      skipped: [{ name: "old", problem: { reason: "id_taken", message: "id old is installed" } }],
    });
    await card.click('[data-action="template-import"]');
    expect(card.text()).toContain("Installed: acme-forms.");
    expect(card.root.querySelector('[data-testid="template-skipped"]')?.textContent).toContain(
      "Left out: old, another template has the same id",
    );
  });

  it("shows a pack that cannot be read as an error with details", async () => {
    const card = await render();
    card.rust.api.importReportTemplates = () =>
      Promise.resolve({
        status: "error",
        error: { kind: "export", reason: "template_pack_invalid", message: "not a zip archive" },
      });
    await card.click('[data-action="template-import"]');
    const error = card.root.querySelector('[data-testid="template-error"]');
    expect(error?.textContent).toContain("This file is not a usable template pack.");
    expect(error?.textContent).toContain("not a zip archive");
  });

  it("exports the bundled set as a start for a template of the user", async () => {
    const card = await render();
    card.rust.answerExport({ result: "exported", file_name: "dimo-default.dimopack" });
    await card.click('[data-template="dimo-default"] [data-action="template-export"]');
    expect(card.rust.asked).toContain("export dimo-default");
    expect(card.text()).toContain("Saved dimo-default.dimopack.");
  });
});
