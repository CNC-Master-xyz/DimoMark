/**
 * The texts for why a template folder or pack cannot be used (A.22, FR-EXP-07). Rust decides
 * which reason applies (`TemplateReason`); this table is the only place that turns it into
 * words. A `Record` over the generated type: TypeScript refuses to compile when Rust adds a
 * reason without a text, and `template-reasons.test.ts` checks both languages.
 */

import type { ReportDocument, TemplateReason } from "$lib/ipc/bindings";
import { m } from "$lib/paraglide/messages.js";

const REASONS: Record<TemplateReason, () => string> = {
  manifest_missing: m.tpl_problem_manifest_missing,
  manifest_invalid: m.tpl_problem_manifest_invalid,
  id_invalid: m.tpl_problem_id_invalid,
  id_reserved: m.tpl_problem_id_reserved,
  id_taken: m.tpl_problem_id_taken,
  no_documents: m.tpl_problem_no_documents,
  document_unknown: m.tpl_problem_document_unknown,
  document_duplicate: m.tpl_problem_document_duplicate,
  file_missing: m.tpl_problem_file_missing,
  path_invalid: m.tpl_problem_path_invalid,
  labels_invalid: m.tpl_problem_labels_invalid,
  too_large: m.tpl_problem_too_large,
  unreadable: m.tpl_problem_unreadable,
  pack_invalid: m.tpl_problem_pack_invalid,
  pack_empty: m.tpl_problem_pack_empty,
};

/** Every reason Rust can send, for the test. */
export const TEMPLATE_REASONS = Object.keys(REASONS) as TemplateReason[];

/** The translated reason why a template cannot be used. */
export function templateReason(reason: TemplateReason): string {
  return REASONS[reason]();
}

/** The translated name of a report document. */
export function documentTitle(document: ReportDocument): string {
  switch (document) {
    case "check_sheet":
      return m.export_check_sheet_title();
    case "inspection_report":
      return m.export_inspection_report_title();
    case "first_article":
      return m.export_first_article_title();
    case "initial_sample":
      return m.export_initial_sample_title();
  }
}
