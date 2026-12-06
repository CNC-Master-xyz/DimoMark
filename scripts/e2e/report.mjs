#!/usr/bin/env node
// Reads a structured report of a UI script from the terminal output of the app (MF D.9).
//
// A `report` step of a UI script writes two lines: the text line that scripts/e2e-smoke.sh picks
// apart with regular expressions, and `ui: report-json <label> {...}` with the same reading as
// one JSON object (sections: measure, card, view, exports, project, guide, balloons, selection,
// focus, editor, numbering, tools, limits, review, ribbon; see apps/desktop/src/lib/dev/report.ts).
//
// Usage: node scripts/e2e/report.mjs <log file> <label> [path]
//   path   dot separated, for example `project.locked`, `balloons.length`, `card.proposals.0.rule`
// Prints the last report with that label, or the value at `path`: a text as it is, anything else
// as JSON. Exit status 1 if there is no such report or the path leads nowhere.

import { readFileSync } from "node:fs";

/** The last `report-json <label>` object in `text`, or `undefined`. */
export function lastReport(text, label) {
  const marker = `ui: report-json ${label} {`;
  let found;
  for (const line of text.split(/\r?\n/)) {
    const at = line.indexOf(marker);
    if (at >= 0) {
      found = line.slice(at + marker.length - 1);
    }
  }
  return found === undefined ? undefined : JSON.parse(found);
}

/** The value at a dot separated path; `length` of an array is its length. */
export function valueAt(value, path) {
  let current = value;
  for (const key of path === "" ? [] : path.split(".")) {
    if (current === null || typeof current !== "object") {
      return undefined;
    }
    current = current[key];
  }
  return current;
}

if (process.argv[1]?.endsWith("report.mjs")) {
  const [file, label, path = ""] = process.argv.slice(2);
  if (file === undefined || label === undefined) {
    console.error("usage: node scripts/e2e/report.mjs <log file> <label> [path]");
    process.exit(2);
  }
  const report = lastReport(readFileSync(file, "utf8"), label);
  const value = report === undefined ? undefined : valueAt(report, path);
  if (value === undefined) {
    console.error(`no report "${label}"${path === "" ? "" : ` with ${path}`} in ${file}`);
    process.exit(1);
  }
  console.log(typeof value === "string" ? value : JSON.stringify(value));
}
