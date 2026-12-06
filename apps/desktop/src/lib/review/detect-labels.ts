/**
 * Labels of what a detection run read from the title block (A.12, FR-DOC-08).
 */

import { m } from "$lib/i18n";
import type { TakeOver, TitleBlockKey } from "$lib/ipc/bindings";

/** The name of a title block field. */
export function titleKeyLabel(key: TitleBlockKey): string {
  switch (key) {
    case "part_number":
      return m.title_key_part_number();
    case "part_name":
      return m.title_key_part_name();
    case "revision":
      return m.title_key_revision();
    case "material":
      return m.title_key_material();
    case "general_tolerance":
      return m.title_key_general_tolerance();
    case "units":
      return m.title_key_units();
    case "projection":
      return m.title_key_projection();
    case "scale":
      return m.title_key_scale();
    case "surface_texture":
      return m.title_key_surface_texture();
  }
}

/** The name of a setting the title block offers. */
export function takeOverLabel(setting: TakeOver): string {
  switch (setting) {
    case "part_number":
      return m.title_key_part_number();
    case "part_name":
      return m.title_key_part_name();
    case "general_tolerance":
      return m.title_key_general_tolerance();
  }
}
