// @vitest-environment happy-dom
/**
 * `Followed` (MF D.8): asks again when its key changes and drops overtaken answers. The key
 * here reads the numbering and project stores, which hold runes state.
 */

import { flushSync } from "svelte";
import { describe, expect, it } from "vitest";
import { fakeProjectApi } from "$lib/test/fakes";
import { emptyProject, loaded } from "./fixtures";
import { Followed } from "./follow.svelte";
import { ProjectStore } from "./project.svelte";

/** A loader whose answers the test gives one by one. */
function manual<T>() {
  const asked: string[] = [];
  const pending: ((answer: T) => void)[] = [];
  return {
    asked,
    load: (key: string) => {
      asked.push(key);
      return new Promise<T>((resolve) => pending.push(resolve));
    },
    answer: (index: number, value: T) => {
      pending[index]?.(value);
    },
  };
}

async function settled(): Promise<void> {
  flushSync();
  await new Promise((resolve) => setTimeout(resolve, 0));
  flushSync();
}

describe("Followed (MF D.8)", () => {
  it("delivers the answer for the key as it is", async () => {
    const rust = manual<number>();
    const got: (number | null)[] = [];
    const started: string[] = [];
    let key: string | null = "a";
    const followed = new Followed({
      key: () => key,
      load: rust.load,
      start: () => started.push("start"),
      deliver: (answer) => got.push(answer),
    });
    const done = followed.refresh();
    expect(started).toEqual(["start"]);
    rust.answer(0, 1);
    await done;
    expect(rust.asked).toEqual(["a"]);
    expect(got).toEqual([1]);

    // Nothing to ask: `null` is delivered at once, without a request or a loading state.
    key = null;
    await followed.refresh();
    expect(got).toEqual([1, null]);
    expect(rust.asked).toEqual(["a"]);
    expect(started).toEqual(["start"]);
  });

  it("drops the answer of a request that a newer one overtook", async () => {
    const rust = manual<string>();
    const got: (string | null)[] = [];
    let key = "old";
    const followed = new Followed({ key: () => key, load: rust.load, deliver: (a) => got.push(a) });
    const first = followed.refresh();
    key = "new";
    const second = followed.refresh();
    // The newer answer arrives first, the older one late.
    rust.answer(1, "for new");
    rust.answer(0, "for old");
    await Promise.all([first, second]);
    expect(got).toEqual(["for new"]);

    // A cancelled request delivers nothing either.
    const third = followed.refresh();
    followed.cancel();
    rust.answer(2, "cancelled");
    await third;
    expect(got).toEqual(["for new"]);
  });

  it("follows what the key reads until it is stopped", async () => {
    const project = new ProjectStore(fakeProjectApi().api);
    const rust = manual<string>();
    const got: (string | null)[] = [];
    const followed = new Followed({
      key: () => (project.project === null ? null : `session ${String(project.session)}`),
      load: rust.load,
      deliver: (answer) => got.push(answer),
    });
    const stop = followed.followAlways();
    await settled();
    expect(got).toEqual([null]); // No project yet.

    project.load(loaded(1, emptyProject()), true);
    await settled();
    expect(rust.asked).toEqual(["session 1"]);
    rust.answer(0, "one");
    await settled();
    expect(got).toEqual([null, "one"]);

    // Another project: asked again, once.
    project.load(loaded(2, emptyProject()), true);
    await settled();
    expect(rust.asked).toEqual(["session 1", "session 2"]);
    rust.answer(1, "two");
    await settled();
    expect(got).toEqual([null, "one", "two"]);

    // What the loader or the receiver read does not count as part of the key.
    expect(rust.asked.length).toBe(2);

    stop();
    project.load(loaded(3, emptyProject()), true);
    await settled();
    expect(rust.asked.length).toBe(2);
  });
});
