// @vitest-environment happy-dom
import { flushSync, mount, tick, unmount } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import { m } from "$lib/i18n";
import type { ProfileEntry, ProfilePreview } from "$lib/ipc/bindings";
import { skipText } from "$lib/profile-labels";
import { emptyProject, loaded } from "$lib/stores/fixtures";
import { newProfile, ProfileStore, type ProfileApi } from "$lib/stores/profiles.svelte";
import { ProjectStore } from "$lib/stores/project.svelte";
import { emptyPatch, fakeProjectApi, ok, unused } from "$lib/test/fakes";
import ProfileApplyDialog from "./ProfileApplyDialog.svelte";

let component: ReturnType<typeof mount> | null = null;

afterEach(() => {
  if (component) {
    void unmount(component);
    component = null;
  }
  document.body.innerHTML = "";
});

const PREVIEW: ProfilePreview = {
  changes: ["numbering_strategy", "general_tolerance"],
  skipped: [{ setting: "general_geometric", reason: "table_unavailable" }],
  characteristics: 3,
};

function entry(id: string, name: string): ProfileEntry {
  return { id, profile: newProfile(name), problem: null };
}

async function render(entries: ProfileEntry[], preview: ProfilePreview = PREVIEW) {
  const applied: string[] = [];
  const asked: string[] = [];
  const api: ProfileApi = {
    profileLibrary: () => ok(entries),
    profileChoices: unused,
    saveProfile: unused,
    renameProfile: unused,
    deleteProfile: unused,
    importProfile: unused,
    exportProfile: unused,
    saveProjectAsProfile: unused,
    previewProfile: (id) => {
      asked.push(id);
      return ok(preview);
    },
    applyProfile: (id) => {
      applied.push(id);
      return ok({ patched: emptyPatch(), preview, general_offer: null });
    },
    profileReport: () => ok(null),
  };
  const project = new ProjectStore(fakeProjectApi().api);
  project.load(loaded(1, emptyProject()));
  const profiles = new ProfileStore(api, project, { offerGeneral: () => undefined });
  await profiles.load();
  component = mount(ProfileApplyDialog, {
    target: document.body,
    props: { profiles, projectStore: project },
  });
  flushSync();
  return { profiles, applied, asked, project };
}

function select(): HTMLSelectElement {
  const found = document.body.querySelector<HTMLSelectElement>("[data-field=profile-apply-select]");
  if (!found) {
    throw new Error("no select");
  }
  return found;
}

function applyButton(): HTMLButtonElement {
  const found = document.body.querySelector<HTMLButtonElement>("button[data-action=apply-profile]");
  if (!found) {
    throw new Error("no apply button");
  }
  return found;
}

describe("apply profile dialog (FR-SET-01)", () => {
  it("lists the usable profiles and starts with the one it was opened for", async () => {
    const { profiles, asked } = await render([
      entry("a", "Customer A"),
      { id: "broken", profile: null, problem: { reason: "not_toml", message: "x" } },
      entry("b", "Customer B"),
    ]);
    profiles.openApply("b");
    flushSync();
    await tick();
    const options = [...select().options].map((o) => o.value);
    expect(options).toEqual(["", "a", "b"]);
    expect(select().value).toBe("b");
    await vi.waitFor(() => {
      expect(asked).toContain("b");
    });
  });

  it("shows what changes, what is left out and says limits stay", async () => {
    const { profiles } = await render([entry("a", "Customer A")]);
    profiles.openApply("a");
    flushSync();
    await vi.waitFor(() => {
      expect(document.querySelector("[data-testid=profile-apply-summary]")).not.toBeNull();
    });
    const changes = document.querySelector("[data-testid=profile-apply-changes]");
    expect(changes?.querySelectorAll("li")).toHaveLength(2);
    const skipped = document.querySelector("[data-testid=profile-apply-skipped]");
    expect(skipped?.textContent).toContain(
      skipText({ setting: "general_geometric", reason: "table_unavailable" }),
    );
    expect(document.body.textContent).toContain(
      m.profile_apply_characteristics_other({ count: "3" }),
    );
  });

  it("says when nothing changes", async () => {
    const { profiles } = await render([entry("a", "Customer A")], {
      changes: [],
      skipped: [],
      characteristics: 0,
    });
    profiles.openApply("a");
    flushSync();
    await vi.waitFor(() => {
      expect(document.body.textContent).toContain(m.profile_apply_nothing());
    });
  });

  it("applies the chosen profile and closes", async () => {
    const { profiles, applied } = await render([entry("a", "Customer A")]);
    profiles.openApply("a");
    flushSync();
    await vi.waitFor(() => {
      expect(applyButton().disabled).toBe(false);
    });
    applyButton().click();
    await vi.waitFor(() => {
      expect(applied).toEqual(["a"]);
      expect(profiles.applyOpen).toBe(false);
    });
  });

  it("cannot apply before a profile is chosen", async () => {
    const { profiles } = await render([entry("a", "Customer A")]);
    profiles.openApply();
    flushSync();
    await tick();
    expect(applyButton().disabled).toBe(true);
  });

  it("tells an empty library where to make a profile", async () => {
    const { profiles } = await render([]);
    profiles.openApply();
    flushSync();
    await tick();
    expect(document.body.textContent).toContain(m.profile_apply_empty());
  });
});
