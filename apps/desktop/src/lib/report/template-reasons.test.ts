import { afterEach, describe, expect, it } from "vitest";
import bindings from "$lib/ipc/bindings.ts?raw";
import { overwriteGetLocale, type Locale } from "$lib/paraglide/runtime.js";
import { TEMPLATE_REASONS, documentTitle, templateReason } from "./template-reasons";

/** The reasons Rust defines, read from the generated bindings. */
function rustReasons(): string[] {
  const start = bindings.indexOf("export type TemplateReason = ");
  const end = bindings.indexOf(";\n\n", start);
  const body = bindings.slice(start, end).replace(/\/\*\*[\s\S]*?\*\//g, "");
  return [...body.matchAll(/"([a-z_]+)"/g)].map((match) => match[1] ?? "");
}

function inLocale<T>(locale: Locale, work: () => T): T {
  overwriteGetLocale(() => locale);
  return work();
}

afterEach(() => {
  overwriteGetLocale(() => "en");
});

describe("template reasons (A.22, FR-EXP-07)", () => {
  it("has a text for exactly the reasons Rust defines, in both languages", () => {
    expect([...TEMPLATE_REASONS].sort()).toEqual(rustReasons().sort());
    for (const reason of TEMPLATE_REASONS) {
      const en = inLocale("en", () => templateReason(reason));
      const de = inLocale("de", () => templateReason(reason));
      expect(en, `${reason} en`).toMatch(/\S/);
      expect(de, `${reason} de`).toMatch(/\S/);
      expect(de, `${reason} is not translated`).not.toBe(en);
    }
  });

  it("names the report documents", () => {
    expect(documentTitle("first_article")).toBe("First article inspection");
    expect(inLocale("de", () => documentTitle("check_sheet"))).toBe("Prüfblatt");
  });
});
