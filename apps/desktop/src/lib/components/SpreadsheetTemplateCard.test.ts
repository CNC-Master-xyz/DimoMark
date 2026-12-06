// @vitest-environment happy-dom
import { mount, tick, unmount } from "svelte";
import { afterEach, describe, expect, it } from "vitest";
import { SpreadsheetTemplateStore } from "$lib/stores/spreadsheet-template.svelte";
import { BLOCKING, fakeTemplateApi, templateInfo } from "$lib/test/template-fakes";
import SpreadsheetTemplateCard from "./SpreadsheetTemplateCard.svelte";

let component: ReturnType<typeof mount> | null = null;

afterEach(() => {
  if (component) {
    void unmount(component);
    component = null;
  }
  document.body.innerHTML = "";
});

function render() {
  const fake = fakeTemplateApi();
  const store = new SpreadsheetTemplateStore(fake.api, () => ({
    language: "en",
    open_after_export: false,
  }));
  component = mount(SpreadsheetTemplateCard, { target: document.body, props: { store } });
  return { fake, store };
}

function button(testId: string): HTMLButtonElement {
  const found = document.querySelector<HTMLButtonElement>(`[data-testid="${testId}"]`);
  if (!found) {
    throw new Error(`no ${testId}`);
  }
  return found;
}

function text(testId: string): string {
  return (
    document.querySelector(`[data-testid="${testId}"]`)?.textContent.replace(/\s+/g, " ") ?? ""
  );
}

describe("spreadsheet template card (FR-EXP-05, A.24)", () => {
  it("asks for a file first and shows nothing else", () => {
    render();
    expect(button("template-choose").textContent.trim()).toBe("Choose template file");
    expect(document.querySelector('[data-testid="template-info"]')).toBeNull();
  });

  it("lists the placeholders, marks unknown ones, shows the rows and the problems", async () => {
    render();
    button("template-choose").click();
    await tick();
    await tick();
    const items = [...document.querySelectorAll('[data-testid="template-placeholders"] li')];
    expect(items.map((li) => li.getAttribute("data-known"))).toEqual(["true", "true", "false"]);
    expect(items[0]?.textContent).toContain("{{part_number}}");
    expect(items[2]?.textContent).toContain("Unknown");
    expect(text("template-blocks")).toBe("Sheet Check, rows 5 to 6");
    expect(text("template-problems")).toContain(
      "Unknown placeholder nonsense in sheet Check, cell C2",
    );
    expect(button("template-export").disabled).toBe(false);
    expect(button("template-choose").textContent.trim()).toBe("Choose another file");
  });

  it("does not offer the export for a template that cannot be filled", async () => {
    const { fake } = render();
    fake.next.open = {
      result: "opened",
      info: templateInfo({ problems: [BLOCKING], blocked: true }),
    };
    button("template-choose").click();
    await tick();
    await tick();
    expect(button("template-export").disabled).toBe(true);
    expect(text("template-problems")).toContain("an Excel table");
  });

  it("explains a refused file in words and keeps the diagnostic under Details", async () => {
    const { fake } = render();
    fake.next.open = { result: "refused", reason: "unsupported", message: "old.xls: not xlsx" };
    button("template-choose").click();
    await tick();
    await tick();
    expect(text("template-refusal")).toContain("Save the sheet as an Excel workbook");
    expect(text("error-details")).toContain("old.xls: not xlsx");
  });

  it("reports the file the export wrote", async () => {
    const { fake } = render();
    button("template-choose").click();
    await tick();
    await tick();
    button("template-export").click();
    await tick();
    await tick();
    expect(fake.calls.exported).toEqual([{ language: "en", open_after: false }]);
    expect(text("template-done")).toContain("Written p_check.xlsx.");
  });
});
