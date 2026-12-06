/**
 * Texts for customer profiles (FR-SET-01): what a profile sets, why a part of it is left out,
 * the report templates it lists and the problem of a profile file. Rust sends machine readable
 * values; this module only translates them.
 */

import { m } from "$lib/i18n";
import type { ProfileEntry, ProfileSetting, ProfileSkip, SkipReason } from "$lib/ipc/bindings";

/** Name of what a profile sets, as the summary of an application lists it. */
export function settingLabel(setting: ProfileSetting): string {
  switch (setting) {
    case "numbering_strategy":
      return m.profile_setting_numbering_strategy();
    case "multi_instance":
      return m.profile_setting_multi_instance();
    case "insert_when_locked":
      return m.profile_setting_insert_when_locked();
    case "lock_on_issue":
      return m.profile_setting_lock_on_issue();
    case "balloon_shape":
      return m.profile_setting_balloon_shape();
    case "balloon_size":
      return m.profile_setting_balloon_size();
    case "balloon_color":
      return m.profile_setting_balloon_color();
    case "balloon_leader":
      return m.profile_setting_balloon_leader();
    case "general_tolerance":
      return m.profile_setting_general_tolerance();
    case "general_geometric":
      return m.profile_setting_general_geometric();
    case "decimal_rules":
      return m.profile_setting_decimal_rules();
    case "critical_markers":
      return m.profile_setting_critical_markers();
    case "report_templates":
      return m.profile_setting_report_templates();
  }
}

/** Why a part of a profile is not applied. */
export function skipReasonText(reason: SkipReason): string {
  switch (reason) {
    case "numbering_locked":
      return m.profile_skip_numbering_locked();
    case "table_unavailable":
      return m.profile_skip_table_unavailable();
    case "not_understood":
      return m.profile_skip_not_understood();
    case "not_expressible":
      return m.profile_skip_not_expressible();
  }
}

/** One line of the summary of what is left out: "General tolerance: this version has no ...". */
export function skipText(skip: ProfileSkip): string {
  return `${settingLabel(skip.setting)}: ${skipReasonText(skip.reason)}`;
}

/** Name of a report template as a profile lists it (`check-sheet`, `inspection-report`). */
export function templateLabel(name: string): string {
  switch (name) {
    case "check-sheet":
      return m.export_check_sheet_title();
    case "inspection-report":
      return m.export_inspection_report_title();
    case "first-article":
      return m.export_first_article_title();
    case "initial-sample":
      return m.export_initial_sample_title();
    default:
      return name;
  }
}

/** The name of a library entry: the profile's name, else the file name. */
export function entryName(entry: ProfileEntry): string {
  return entry.profile?.profile.name ?? entry.id;
}
