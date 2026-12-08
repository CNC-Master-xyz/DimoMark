import type {
  Feature,
  Location,
  Problem,
  RowBlock,
  SpreadsheetTemplateReason,
} from "./ipc/bindings";
import { m } from "./paraglide/messages.js";

/**
 * Texts of the spreadsheet template card (FR-EXP-05, A.24). Rust decides what is wrong with a
 * template and sends a machine readable reason or problem; this module turns it into the text the
 * user reads. Each table is a `Record` over the generated type, so TypeScript refuses to compile
 * when Rust adds a case without a text here; `template-texts.test.ts` checks both languages.
 */
type Texts<T extends string> = Record<T, () => string>;

/** Why a template file or an export was refused. */
export const TEMPLATE_REASONS: Texts<SpreadsheetTemplateReason> = {
  too_large: m.template_reason_too_large,
  unsupported: m.template_reason_unsupported,
  not_spreadsheet: m.template_reason_not_spreadsheet,
  damaged: m.template_reason_damaged,
  unreadable: m.template_reason_unreadable,
  blocked: m.template_reason_blocked,
  too_many_rows: m.template_reason_too_many_rows,
  no_template: m.template_reason_no_template,
  overwrites_template: m.template_reason_overwrites_template,
  failed: m.template_reason_failed,
};

/** What a sheet holds that cannot move with repeated rows. */
export const TEMPLATE_FEATURES: Texts<Feature> = {
  table: m.template_feature_table,
  comments: m.template_feature_comments,
  objects: m.template_feature_objects,
  extended_rules: m.template_feature_extended_rules,
  merged_rows: m.template_feature_merged_rows,
  hyperlinks: m.template_feature_hyperlinks,
  array_formula: m.template_feature_array_formula,
  chart: m.template_feature_chart,
};

/** The reason of a refusal as text. */
export function templateReasonText(reason: SpreadsheetTemplateReason): string {
  return TEMPLATE_REASONS[reason]();
}

/** A place in the workbook: a cell, or the header and footer of a sheet. */
export function templateWhere(at: Location): string {
  return at.cell === "header/footer"
    ? m.template_where_header({ sheet: at.sheet })
    : m.template_where_cell({ sheet: at.sheet, cell: at.cell });
}

/** One problem of a template as a sentence. */
export function templateProblemText(problem: Problem): string {
  switch (problem.problem) {
    case "unknown_placeholder":
      return m.template_problem_unknown({
        name: problem.name,
        where: templateWhere(problem.at),
      });
    case "bad_placeholder":
      return m.template_problem_bad({ text: problem.text, where: templateWhere(problem.at) });
    case "split_placeholder":
      return m.template_problem_split({ where: templateWhere(problem.at) });
    case "unsupported":
      return m.template_problem_unsupported({
        sheet: problem.sheet,
        feature: TEMPLATE_FEATURES[problem.feature](),
      });
  }
}

/** A group of repeated rows as text. */
export function templateBlockText(block: RowBlock): string {
  return block.rows <= 1
    ? m.template_block_one({ sheet: block.sheet, row: String(block.first_row) })
    : m.template_block_many({
        sheet: block.sheet,
        first: String(block.first_row),
        last: String(block.first_row + block.rows - 1),
      });
}
