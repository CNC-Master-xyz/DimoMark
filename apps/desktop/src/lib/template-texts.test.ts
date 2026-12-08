import { afterEach, describe, expect, it } from "vitest";
import bindings from "./ipc/bindings.ts?raw";
import type { Problem } from "./ipc/bindings";
import { overwriteGetLocale, type Locale } from "./paraglide/runtime.js";
import {
  TEMPLATE_FEATURES,
  TEMPLATE_REASONS,
  templateBlockText,
  templateProblemText,
  templateWhere,
} from "./template-texts";

/** The string literals of `export type <name> = "a" | "b";` in the generated bindings. */
function literals(name: string): string[] {
  const start = bindings.indexOf(`export type ${name} = `);
  expect(start, `type ${name} in bindings.ts`).toBeGreaterThanOrEqual(0);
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

const AT = { sheet: "Check", cell: "B7" };

describe("spreadsheet template texts (FR-EXP-05, A.24)", () => {
  it("translates exactly the reasons and features Rust defines", () => {
    expect(Object.keys(TEMPLATE_REASONS).sort()).toEqual(
      literals("SpreadsheetTemplateReason").sort(),
    );
    expect(Object.keys(TEMPLATE_FEATURES).sort()).toEqual(literals("Feature").sort());
  });

  it("has a text in both languages for each of them", () => {
    for (const table of [TEMPLATE_REASONS, TEMPLATE_FEATURES]) {
      for (const [key, text] of Object.entries(table)) {
        const en = inLocale("en", text);
        const de = inLocale("de", text);
        expect(en, key).not.toBe("");
        expect(de, key).not.toBe("");
        expect(de, key).not.toBe(en);
      }
    }
  });

  it("writes a sentence for every kind of problem, naming the cell", () => {
    const problems: Problem[] = [
      { problem: "unknown_placeholder", name: "nonsense", at: AT },
      { problem: "bad_placeholder", text: "{{ broken", at: AT },
      { problem: "split_placeholder", at: AT },
      { problem: "unsupported", sheet: "Check", feature: "chart" },
    ];
    for (const problem of problems) {
      for (const locale of ["en", "de"] as const) {
        const text = inLocale(locale, () => templateProblemText(problem));
        expect(text, `${problem.problem} ${locale}`).not.toMatch(/\{[a-z_]+\}/);
        expect(text).toContain(problem.problem === "unsupported" ? "Check" : "B7");
      }
    }
  });

  it("names the placeholder of an unknown one", () => {
    const text = inLocale("en", () =>
      templateProblemText({ problem: "unknown_placeholder", name: "nonsense", at: AT }),
    );
    expect(text).toBe("Unknown placeholder nonsense in sheet Check, cell B7. It stays as it is.");
  });

  it("names the header and footer instead of a cell", () => {
    expect(inLocale("en", () => templateWhere({ sheet: "Check", cell: "header/footer" }))).toBe(
      "sheet Check, header or footer",
    );
    expect(inLocale("de", () => templateWhere(AT))).toBe("Blatt Check, Zelle B7");
  });

  it("describes one row and a group of rows", () => {
    expect(inLocale("en", () => templateBlockText({ sheet: "S", first_row: 5, rows: 1 }))).toBe(
      "Sheet S, row 5",
    );
    expect(inLocale("de", () => templateBlockText({ sheet: "S", first_row: 5, rows: 3 }))).toBe(
      "Blatt S, Zeilen 5 bis 7",
    );
  });
});
