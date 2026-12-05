/** Fakes of the result import for the store and dialog tests (A.4): Rust is a few functions. */

import type {
  ConflictPolicy,
  ImportMapping,
  ImportPreview,
  ImportProfile,
  ResultFileInfo,
  ResultFileOpened,
  ResultImportApplied,
} from "$lib/ipc/bindings";
import type { Result } from "$lib/ipc/result";
import type { ResultImportApi } from "$lib/stores/result-import.svelte";

export const SUGGESTED: ImportMapping = {
  layout: "characteristic_rows",
  header_row: 1,
  characteristic_column: 0,
  first_value_column: 1,
  last_value_column: null,
  serial_column: 1,
  value_column: 2,
  decimal: "auto",
};

export function preview(overrides: Partial<ImportPreview> = {}): ImportPreview {
  return {
    problem: null,
    rows: 3,
    matched_rows: 3,
    unmatched_rows: 0,
    invalid_values: 0,
    duplicates: 0,
    conflicts: 0,
    unchanged: 0,
    results: 6,
    new_parts: ["3", "4"],
    issues: [],
    issues_total: 0,
    conflict_cells: [],
    ...overrides,
  };
}

export function fileInfo(overrides: Partial<ResultFileInfo> = {}): ResultFileInfo {
  return {
    name: "run.csv",
    kind: "text",
    delimiter: ";",
    rows: 4,
    columns: 3,
    excerpt: [
      ["No", "3", "4"],
      ["1", "7,9", "7,8"],
    ],
    suggested: SUGGESTED,
    profiles: [],
    ...overrides,
  };
}

function ok<T>(data: T): Promise<Result<T>> {
  return Promise.resolve({ status: "ok", data });
}

/** A fake Rust: one file, previews that echo the policy, and a list of saved mappings. */
export function fakeApi(overrides: Partial<ResultImportApi> = {}) {
  const calls = {
    previews: [] as { mapping: ImportMapping; policy: ConflictPolicy }[],
    applied: [] as { mapping: ImportMapping; policy: ConflictPolicy }[],
    closed: 0,
  };
  let profiles: ImportProfile[] = [];
  const api: ResultImportApi = {
    openResultFile: () => ok<ResultFileOpened>({ result: "opened", file: fileInfo() }),
    previewResultImport: (mapping, policy) => {
      calls.previews.push({ mapping, policy });
      return ok(preview());
    },
    applyResultImport: (mapping, policy) => {
      calls.applied.push({ mapping, policy });
      return ok<ResultImportApplied>({ patched: null, results: 6, new_parts: 2 });
    },
    closeResultImport: () => {
      calls.closed++;
      return ok(null);
    },
    resultImportProfiles: () => ok(profiles),
    saveResultImportProfile: (name, mapping) => {
      profiles = [
        ...profiles.filter((p) => p.name !== name.trim()),
        { name: name.trim(), mapping },
      ];
      return ok(profiles);
    },
    deleteResultImportProfile: (name) => {
      profiles = profiles.filter((p) => p.name !== name);
      return ok(profiles);
    },
    ...overrides,
  };
  return { api, calls };
}
