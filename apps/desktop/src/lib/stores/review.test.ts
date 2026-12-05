// @vitest-environment happy-dom
import { describe, expect, it } from "vitest";
import { entry, fakeProject, fakeReview, pending, queueOf, BOX } from "$lib/review/fixtures";
import { SHEET_ID } from "./fixtures";
import { ReviewStore } from "./review.svelte";

function setup(proposals = [pending("p1", 300), pending("p3", 950)]) {
  const rust = fakeReview(
    queueOf([
      entry(1, "proposal", "proposed", 300, ["nominal"]),
      entry(2, "characteristic", "accepted", 600),
      entry(3, "proposal", "proposed", 950),
    ]),
  );
  const project = fakeProject(proposals);
  const store = new ReviewStore(rust.api, project.side, project.context);
  return { rust, project, store };
}

describe("review store (A.10, FR-REV-01 to FR-REV-04)", () => {
  it("asks Rust for the filtered queue and makes its first entry active", async () => {
    const { rust, store } = setup();
    await store.refresh();
    expect(rust.filters).toEqual([{ sheet: null, state: "open" }]);
    expect(store.active?.item).toEqual({ type: "proposal", id: "p1" });
    // The explanation follows the active entry (in the app an effect asks again).
    await store.refresh();
    expect(store.explanation).toBe("explained");
    store.setState("rejected");
    store.setSheet(SHEET_ID);
    await store.refresh();
    expect(rust.filters.at(-1)).toEqual({ sheet: SHEET_ID, state: "rejected" });
  });

  it("accepts a proposal as one command and moves on to the next entry", async () => {
    const { project, store } = setup();
    await store.refresh();
    expect(await store.accept()).toBe(true);
    expect(project.commands).toEqual([{ type: "accept_pending", ids: ["p1"], insert_after: null }]);
    expect(store.activeKey).toBe("characteristic:c2");
    // The region of the new active entry is shown on the drawing.
    expect(store.reveal?.region.center).toEqual({ x: 120, y: 80 });
  });

  it("moves on at once, so keys pressed in a row act on successive entries", async () => {
    const { project, store } = setup();
    await store.refresh();
    // No await between the two: the second key comes before Rust answered the first.
    const first = store.accept();
    const second = store.reject();
    await Promise.all([first, second]);
    expect(project.commands).toEqual([
      { type: "accept_pending", ids: ["p1"], insert_after: null },
      { type: "set_status", ids: ["c2"], status: "rejected" },
    ]);
    expect(store.activeKey).toBe("proposal:p3");
  });

  it("rejects and verifies characteristics by their review state", async () => {
    const { project, store } = setup();
    await store.refresh();
    store.select(1);
    await store.verify();
    // Verifying moves on, like accepting.
    expect(store.activeKey).toBe("proposal:p3");
    store.select(1);
    await store.reject();
    expect(project.commands).toEqual([
      { type: "set_status", ids: ["c2"], status: "verified" },
      { type: "set_status", ids: ["c2"], status: "rejected" },
    ]);
  });

  it("does not verify a pending proposal: accepting comes first", async () => {
    const { project, store } = setup();
    await store.refresh();
    expect(store.verifyBlocked).toBe("proposal");
    expect(await store.verify()).toBe(false);
    expect(project.commands).toEqual([]);
  });

  it("ignores the text of a proposal and discards it in one undo step", async () => {
    const { project, store } = setup();
    await store.refresh();
    await store.ignore();
    expect(project.commands).toEqual([
      {
        type: "batch",
        commands: [
          { type: "discard_proposals", ids: ["p1"] },
          {
            type: "ignore_regions",
            sheet: SHEET_ID,
            regions: [{ region: { ...BOX, center: { x: 110, y: 80 } }, text: "1.5" }],
          },
        ],
      },
    ]);
    store.select(1);
    expect(store.ignoreBlocked).toBe("characteristic");
  });

  it("edits a field of a proposal or of a characteristic", async () => {
    const { project, store } = setup();
    await store.refresh();
    await store.edit({ field: "nominal", value: "12" });
    store.select(1);
    await store.edit({ field: "nominal", value: "13" });
    expect(project.commands).toEqual([
      {
        type: "update_proposal",
        id: "p1",
        values: [{ field: "nominal", value: "12" }],
        source: null,
        placement: null,
      },
      { type: "update_fields", ids: ["c2"], values: [{ field: "nominal", value: "13" }] },
    ]);
  });

  it("runs the batches in Rust with the threshold and the sheet filter", async () => {
    const { rust, store } = setup([
      pending("p1", 950),
      pending("p2", 500),
      pending("p3", 990, true),
      pending("p4", null),
    ]);
    expect(store.threshold).toBe(900);
    // The counts on the buttons come from Rust, which counts with the batch's own rule.
    expect(store.aboveThreshold).toBe(0);
    await store.refresh();
    expect(rust.sizeAsks.at(-1)).toEqual([900, null, SHEET_ID]);
    expect(store.aboveThreshold).toBe(2);
    expect(store.rejectableCount).toBe(3);
    expect(store.rejectedCount).toBe(1);
    store.setThreshold(455.4);
    expect(store.threshold).toBe(455);
    await store.refresh();
    expect(rust.sizeAsks.at(-1)).toEqual([455, null, SHEET_ID]);
    await store.acceptAbove();
    await store.rejectSheet(SHEET_ID);
    await store.discardRejected();
    expect(rust.batches).toEqual([
      { type: "accept_above", threshold: 455, sheet: null },
      { type: "reject_sheet", sheet: SHEET_ID },
      { type: "discard_rejected", sheet: null },
    ]);
  });

  it("asks for the coverage only while it is shown (FR-REV-05)", async () => {
    const { rust, store } = setup();
    rust.state.coverage = {
      sheet: SHEET_ID,
      has_text: true,
      runs: 4,
      uncovered: [{ text: "Ra 1.6", region: BOX }],
    };
    await store.refresh();
    expect(store.coverage).toBeNull();
    expect(store.uncoveredOn(SHEET_ID)).toBeNull();
    store.setCoverage(true);
    await store.refresh();
    expect(store.uncovered.map((u) => u.text)).toEqual(["Ra 1.6"]);
    expect(store.uncoveredOn(SHEET_ID)).toBe(3);
    const [text] = store.uncovered;
    if (text === undefined) {
      throw new Error("no uncovered text");
    }
    store.pickText(text);
    expect(store.isPicked(text)).toBe(true);
    store.setCoverage(false);
    expect(store.coverage).toBeNull();
    expect(store.uncoveredOn(SHEET_ID)).toBeNull();
  });
});
