/**
 * Column letters of the result import dialog (A.4): column 0 is `A`, 26 is `AA`, as a
 * spreadsheet program shows them. View helpers only; Rust reads the columns by number.
 */

/** The letters of a zero based column. */
export function columnLabel(index: number): string {
  let rest = Math.max(0, Math.floor(index)) + 1;
  let letters = "";
  while (rest > 0) {
    const digit = (rest - 1) % 26;
    letters = String.fromCharCode(65 + digit) + letters;
    rest = Math.floor((rest - 1) / 26);
  }
  return letters;
}

/** Most columns offered in a choice list; a larger file keeps its columns reachable by profile. */
const MAX_OFFERED = 200;

/**
 * The columns to offer for a file of `count` columns: all of them (up to a limit), and the
 * `current` ones too, so a saved mapping with a column beyond the file still shows as chosen.
 */
export function columnChoices(count: number, ...current: (number | null)[]): number[] {
  const choices = new Set(Array.from({ length: Math.min(count, MAX_OFFERED) }, (_, i) => i));
  for (const c of current) {
    if (c !== null) {
      choices.add(c);
    }
  }
  return [...choices].sort((a, b) => a - b);
}
