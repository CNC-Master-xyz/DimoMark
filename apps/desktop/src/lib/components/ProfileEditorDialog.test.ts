// @vitest-environment happy-dom
import { flushSync, mount, tick, unmount } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import { m } from "$lib/i18n";
import type { CommandError, Profile, ProfileChoices } from "$lib/ipc/bindings";
import { emptyProject, loaded } from "$lib/stores/fixtures";
import { newProfile, ProfileStore, type ProfileApi } from "$lib/stores/profiles.svelte";
import { ProjectStore } from "$lib/stores/project.svelte";
import { fakeProjectApi, ok, unused } from "$lib/test/fakes";
import ProfileEditorDialog from "./ProfileEditorDialog.svelte";

let component: ReturnType<typeof mount> | null = null;

afterEach(() => {
  if (component) {
    void unmount(component);
    component = null;
  }
  document.body.innerHTML = "";
});

const CHOICES: ProfileChoices = {
  general: [
    { text: "ISO 2768-mK", draft: false },
    { text: "ISO 13920-BF", draft: true },
  ],
  templates: ["check-sheet", "inspection-report"],
};

async function render(refusal: CommandError | null = null) {
  const saved: { id: string | null; profile: Profile }[] = [];
  const api: ProfileApi = {
    profileLibrary: () => ok([]),
    profileChoices: () => ok(CHOICES),
    saveProfile: (id, profile) => {
      saved.push({ id, profile });
      return Promise.resolve(
        refusal === null
          ? { status: "ok", data: { id: "x", entries: [], skipped: [] } }
          : { status: "error", error: refusal },
      );
    },
    renameProfile: unused,
    deleteProfile: unused,
    importProfile: unused,
    exportProfile: unused,
    saveProjectAsProfile: unused,
    previewProfile: unused,
    applyProfile: unused,
    profileReport: () => ok(null),
  };
  const project = new ProjectStore(fakeProjectApi().api);
  project.load(loaded(1, emptyProject()));
  const profiles = new ProfileStore(api, project, { offerGeneral: () => undefined });
  await profiles.load();
  component = mount(ProfileEditorDialog, { target: document.body, props: { profiles } });
  flushSync();
  return { profiles, saved };
}

function field<T extends HTMLElement>(name: string): T {
  const found = document.body.querySelector<T>(`[data-field=${name}]`);
  if (!found) {
    throw new Error(`no field ${name}`);
  }
  return found;
}

function type(input: HTMLInputElement, value: string): void {
  input.value = value;
  input.dispatchEvent(new Event("input", { bubbles: true }));
}

function choose(select: HTMLSelectElement, value: string): void {
  select.value = value;
  select.dispatchEvent(new Event("change", { bubbles: true }));
}

function saveButton(): HTMLButtonElement {
  const found = document.body.querySelector<HTMLButtonElement>("button[data-action=save-profile]");
  if (!found) {
    throw new Error("no save button");
  }
  return found;
}

describe("profile editor (FR-SET-01)", () => {
  it("is closed until a profile is opened", async () => {
    await render();
    expect(document.querySelector("[data-testid=profile-editor]")).toBeNull();
  });

  it("offers the general tolerances Rust lists and the report templates", async () => {
    const { profiles } = await render();
    profiles.edit(null);
    flushSync();
    await tick();
    const options = [...field<HTMLSelectElement>("profile-general").options].map((o) => o.value);
    expect(options).toEqual(["", "ISO 2768-mK", "ISO 13920-BF"]);
    expect(document.querySelectorAll("input[data-template]")).toHaveLength(2);
  });

  it("saves what was edited as a new profile", async () => {
    const { profiles, saved } = await render();
    profiles.edit(null);
    flushSync();
    await tick();

    type(field<HTMLInputElement>("profile-name"), "  Customer A  ");
    choose(field<HTMLSelectElement>("numbering-strategy"), "view");
    choose(field<HTMLSelectElement>("profile-general"), "ISO 2768-mK");
    type(field<HTMLInputElement>("profile-marker"), "CC");
    document.querySelector<HTMLButtonElement>("button[data-action=add-marker]")?.click();
    const template = document.querySelector<HTMLInputElement>(
      "input[data-template=inspection-report]",
    );
    if (template) {
      template.checked = true;
      template.dispatchEvent(new Event("change", { bubbles: true }));
    }
    flushSync();
    await tick();

    saveButton().click();
    await vi.waitFor(() => {
      expect(saved).toHaveLength(1);
    });
    const [first] = saved;
    if (first === undefined) {
      throw new Error("nothing saved");
    }
    const { id, profile } = first;
    expect(id).toBeNull();
    expect(profile.profile.name).toBe("Customer A");
    expect(profile.numbering.strategy).toBe("view");
    expect(profile.tolerance.default_general).toBe("ISO 2768-mK");
    expect(profile.classification.critical_markers).toEqual(["CC"]);
    expect(profile.export.templates).toEqual(["inspection-report"]);
    await vi.waitFor(() => {
      expect(profiles.editing).toBeNull();
    });
  });

  it("edits a copy: Cancel leaves the stored profile as it was", async () => {
    const { profiles } = await render();
    profiles.entries = [{ id: "a", profile: newProfile("Customer A"), problem: null }];
    profiles.edit("a");
    flushSync();
    await tick();
    type(field<HTMLInputElement>("profile-name"), "Changed");
    profiles.closeEditor();
    flushSync();
    expect(profiles.entry("a")?.profile?.profile.name).toBe("Customer A");
  });

  it("keeps the dialog open and shows the refusal", async () => {
    const { profiles } = await render({ kind: "profile", reason: "name_taken", message: "x" });
    profiles.edit(null);
    flushSync();
    await tick();
    type(field<HTMLInputElement>("profile-name"), "Customer A");
    saveButton().click();
    await vi.waitFor(() => {
      expect(document.querySelector("[data-testid=profile-editor-error]")?.textContent).toContain(
        m.error_profile_name_taken(),
      );
    });
    expect(profiles.editing).not.toBeNull();
  });

  it("shows a stored general tolerance this version does not list", async () => {
    const { profiles } = await render();
    const profile = newProfile("Old");
    profile.tolerance.default_general = "ISO 9013-3";
    profiles.entries = [{ id: "old", profile, problem: null }];
    profiles.edit("old");
    flushSync();
    await tick();
    const select = field<HTMLSelectElement>("profile-general");
    expect(select.value).toBe("ISO 9013-3");
    expect(select.selectedOptions[0]?.textContent).toContain(
      m.profile_general_unavailable({ text: "ISO 9013-3" }),
    );
  });
});
