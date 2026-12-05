import { describe, expect, it } from "vitest";
import { columnChoices, columnLabel } from "./import-columns";

describe("result import columns (A.4)", () => {
  it("letters columns like a spreadsheet", () => {
    const cases: [number, string][] = [
      [0, "A"],
      [1, "B"],
      [25, "Z"],
      [26, "AA"],
      [27, "AB"],
      [51, "AZ"],
      [52, "BA"],
      [701, "ZZ"],
      [702, "AAA"],
      [-3, "A"],
    ];
    for (const [index, letters] of cases) {
      expect(columnLabel(index), String(index)).toBe(letters);
    }
  });

  it("offers the columns of the file and the chosen ones beyond it", () => {
    expect(columnChoices(3, 0, null)).toEqual([0, 1, 2]);
    expect(columnChoices(3, 7, 1, null)).toEqual([0, 1, 2, 7]);
    expect(columnChoices(0)).toEqual([]);
    expect(columnChoices(5000).length).toBe(200);
  });
});
