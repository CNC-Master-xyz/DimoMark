/** Fixtures of the report template tests (A.22). */

import type {
  ProfileTemplate,
  ReportTemplateEntry,
  ReportTemplates,
  TemplatesExport,
  TemplatesImport,
} from "$lib/ipc/bindings";
import type { ReportTemplateApi } from "./report-templates.svelte";
import type { Result } from "$lib/ipc/result";

export const BUNDLED: ReportTemplateEntry = {
  id: "dimo-default",
  folder: null,
  bundled: true,
  version: 1,
  documents: ["check_sheet", "inspection_report", "first_article", "initial_sample"],
  spreadsheet: true,
  problem: null,
};

export const ACME: ReportTemplateEntry = {
  id: "acme-forms",
  folder: "acme-forms",
  bundled: false,
  version: 3,
  documents: ["inspection_report"],
  spreadsheet: false,
  problem: null,
};

export const BROKEN: ReportTemplateEntry = {
  id: null,
  folder: "half-done",
  bundled: false,
  version: null,
  documents: [],
  spreadsheet: false,
  problem: { reason: "manifest_missing", message: "half-done: template.toml is missing" },
};

export function templates(
  entries: ReportTemplateEntry[],
  selected: string | null = null,
  missing: string | null = null,
): ReportTemplates {
  return { entries, folder: "C:/Users/example/config/report-templates", selected, missing };
}

/** A fake of the commands that records what it was asked. */
export function fakeTemplateApi(initial: ReportTemplates) {
  const asked: string[] = [];
  let list = initial;
  let profile: ProfileTemplate | null = null;
  let importAnswer: TemplatesImport = { result: "cancelled" };
  let exportAnswer: TemplatesExport = { result: "cancelled" };
  const api: ReportTemplateApi = {
    reportTemplates: (requested) => {
      asked.push(`list ${requested ?? "-"}`);
      const wanted = requested !== null && list.entries.some((e) => e.id === requested);
      return Promise.resolve<Result<ReportTemplates>>({
        status: "ok",
        data: {
          ...list,
          selected: wanted ? requested : null,
          missing: requested !== null && !wanted ? requested : null,
        },
      });
    },
    importReportTemplates: () => {
      asked.push("import");
      return Promise.resolve({ status: "ok", data: importAnswer });
    },
    exportReportTemplate: (id) => {
      asked.push(`export ${id}`);
      return Promise.resolve({ status: "ok", data: exportAnswer });
    },
    removeReportTemplate: (folder) => {
      asked.push(`remove ${folder}`);
      list = { ...list, entries: list.entries.filter((e) => e.folder !== folder) };
      return Promise.resolve({ status: "ok", data: null });
    },
    profileReportTemplate: () => Promise.resolve({ status: "ok", data: profile }),
  };
  return {
    api,
    asked,
    answerImport: (answer: TemplatesImport) => {
      importAnswer = answer;
    },
    answerExport: (answer: TemplatesExport) => {
      exportAnswer = answer;
    },
    answerProfile: (answer: ProfileTemplate | null) => {
      profile = answer;
    },
  };
}
