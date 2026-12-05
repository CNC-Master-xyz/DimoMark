// @vitest-environment happy-dom
import { describe, expect, it } from "vitest";
import { reviewStore } from "$lib/stores/review.svelte";
import { runReviewKey } from "./keys";

function key(key: string, target: EventTarget | null = null) {
  return { key, target, metaKey: false, ctrlKey: false, altKey: false, shiftKey: false };
}

describe("review keys (A.10, FR-REV-04)", () => {
  it("takes a review key also when its command is disabled", () => {
    reviewStore.stopFollowing();
    reviewStore.queue = null;
    reviewStore.activeKey = null;
    // Nothing to reject or accept: the key is still the queue's, so it never reaches the
    // drawing shortcut on the same key (Delete would remove the selected balloons).
    expect(runReviewKey(key("Delete"), false)).toBe(true);
    expect(runReviewKey(key("Enter"), false)).toBe(true);
    // Other keys and keys typed into a field are left alone.
    expect(runReviewKey(key("x"), false)).toBe(false);
    const field = document.createElement("input");
    expect(runReviewKey(key("Delete", field), false)).toBe(false);
  });
});
