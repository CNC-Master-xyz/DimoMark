// @vitest-environment happy-dom
/**
 * The profile store (FR-SET-01, FR-SET-02): mirrors the library, sends the commands, keeps the
 * refusal of a library action and applies a profile through the project store. Rust decides
 * everything else; the fakes answer what Rust would.
 */

import { describe, expect, it } from "vitest";
import type {
  Command,
  CommandError,
  GeneralOffer,
  ProfileApplied,
  ProfileChoices,
  ProfileEntry,
  ProfilePreview,
  ProfileSaved,
  ProjectPatched,
  ReportDocument,
} from "$lib/ipc/bindings";
import type { Result } from "$lib/ipc/result";
import { emptyPatch, ok, unused } from "$lib/test/fakes";
import { emptyProject } from "./fixtures";
import { newProfile, ProfileStore, type ProfileApi, type ProfileProject } from "./profiles.svelte";

const NAME_TAKEN: CommandError = { kind: "profile", reason: "name_taken", message: "" };

function entry(id: string, name: string): ProfileEntry {
  return { id, profile: newProfile(name), problem: null };
}

const CHOICES: ProfileChoices = {
  general: [{ text: "ISO 2768-mK", draft: true }],
  templates: ["check-sheet", "inspection-report"],
};

const PREVIEW: ProfilePreview = {
  changes: ["numbering_strategy"],
  skipped: [{ setting: "general_geometric", reason: "table_unavailable" }],
  characteristics: 2,
};

/** Rust's side: a library in memory, the commands sent and the project commands answered. */
function rust(initial: ProfileEntry[] = [entry("a", "Customer A")]) {
  const sent: string[] = [];
  const executed: Command[] = [];
  let library = initial;
  let refuse: CommandError | null = null;
  let report: ReportDocument | null = "check_sheet";
  const offers: (GeneralOffer | null)[] = [];

  const api: ProfileApi = {
    profileLibrary: () => ok(library),
    profileChoices: () => ok(CHOICES),
    saveProfile: (id, profile) => {
      sent.push(`save:${id ?? "new"}:${profile.profile.name}`);
      if (refuse !== null) {
        return Promise.resolve({ status: "error", error: refuse });
      }
      const saved = { id: "new", profile, problem: null };
      library = [...library, saved];
      return ok<ProfileSaved>({ id: "new", entries: library, skipped: [] });
    },
    renameProfile: unused,
    deleteProfile: (id) => {
      sent.push(`delete:${id}`);
      library = library.filter((e) => e.id !== id);
      return ok(library);
    },
    importProfile: () => ok({ result: "cancelled" }),
    exportProfile: (id) => {
      sent.push(`export:${id}`);
      return ok({ result: "exported", file_name: `${id}.toml` });
    },
    saveProjectAsProfile: (name, kind) => {
      sent.push(`current:${name}:${kind}`);
      return ok<ProfileSaved>({ id: "cur", entries: library, skipped: [] });
    },
    previewProfile: () => ok(PREVIEW),
    applyProfile: (id) => {
      sent.push(`apply:${id}`);
      if (refuse !== null) {
        return Promise.resolve({ status: "error", error: refuse });
      }
      return ok<ProfileApplied>({
        patched: emptyPatch(),
        preview: PREVIEW,
        general_offer: { count: 2, removing: false },
      });
    },
    profileReport: () => ok(report),
  };

  const state: ProfileProject = {
    project: emptyProject(),
    session: 1,
    revision: 0,
    async attemptWith<T>(
      send: () => Promise<Result<T>>,
      patchedOf: (answer: T) => ProjectPatched | null,
    ) {
      const result = await send();
      if (result.status === "ok") {
        patchedOf(result.data);
      }
      return result;
    },
    execute: (command: Command) => {
      executed.push(command);
      return Promise.resolve({ changes: [] });
    },
  };
  return {
    api,
    state,
    sent,
    executed,
    offers,
    refuseWith: (error: CommandError | null) => {
      refuse = error;
    },
    reportIs: (kind: ReportDocument | null) => {
      report = kind;
    },
    store: () =>
      new ProfileStore(api, state, {
        offerGeneral: (offer) => {
          offers.push(offer);
        },
      }),
  };
}

describe("profile store", () => {
  it("reads the library and the editor choices", async () => {
    const store = rust().store();
    await store.load();
    expect(store.entries.map((e) => e.id)).toEqual(["a"]);
    expect(store.usable).toHaveLength(1);
    expect(store.choices).toEqual(CHOICES);
    expect(store.error).toBeNull();
  });

  it("lists a file that cannot be used but does not offer it to apply", async () => {
    const r = rust([
      entry("a", "Customer A"),
      {
        id: "broken",
        profile: null,
        problem: { reason: "not_toml", message: "line 1" },
      },
    ]);
    const store = r.store();
    await store.load();
    expect(store.entries).toHaveLength(2);
    expect(store.usable.map((e) => e.id)).toEqual(["a"]);
  });

  it("keeps the refusal of a save and the list as it was", async () => {
    const r = rust();
    const store = r.store();
    await store.load();
    r.refuseWith(NAME_TAKEN);
    expect(await store.save(null, newProfile("Customer A"))).toBeUndefined();
    expect(store.error).toEqual(NAME_TAKEN);
    expect(store.entries).toHaveLength(1);

    r.refuseWith(null);
    const saved = await store.save(null, newProfile("Customer B"));
    expect(saved?.id).toBe("new");
    expect(store.error).toBeNull();
    expect(store.entries).toHaveLength(2);
  });

  it("deletes a profile and says which", async () => {
    const r = rust();
    const store = r.store();
    await store.load();
    expect(await store.remove("a")).toBe(true);
    expect(store.entries).toHaveLength(0);
    expect(store.notice).toEqual({ kind: "deleted", name: "Customer A" });
  });

  it("exports to a file chosen in Rust", async () => {
    const r = rust();
    const store = r.store();
    await store.load();
    await store.exportFile("a");
    expect(store.notice).toEqual({ kind: "exported", file: "a.toml" });
  });

  it("saves the open project's settings with the report the user chose", async () => {
    const r = rust();
    const store = r.store();
    await store.saveCurrent("Shop", "inspection_report");
    expect(r.sent).toContain("current:Shop:inspection_report");
    expect(store.notice).toEqual({ kind: "saved", name: "Shop", skipped: [] });
  });

  it("applies a profile through the project and sets the general tolerance offer", async () => {
    const r = rust();
    const store = r.store();
    await store.load();
    const result = await store.apply("a");
    expect(result.status).toBe("ok");
    expect(r.sent).toContain("apply:a");
    // The old offer is dropped first, the new one set from Rust's answer.
    expect(r.offers).toEqual([null, { count: 2, removing: false }]);
    expect(store.notice).toEqual({
      kind: "applied",
      name: "Customer A",
      skipped: PREVIEW.skipped,
    });
  });

  it("returns the refusal of an application to the dialog", async () => {
    const r = rust();
    const store = r.store();
    r.refuseWith({ kind: "profile", reason: "not_found", message: "" });
    const result = await store.apply("gone");
    expect(result.status).toBe("error");
    expect(r.offers).toEqual([null]);
    expect(store.notice).toBeNull();
  });

  it("removes the profile from the project with one command", async () => {
    const r = rust();
    await r.store().clear();
    expect(r.executed).toEqual([{ type: "clear_profile" }]);
  });

  it("opens the editor with a copy, so the list keeps its profile until Save", async () => {
    const store = rust().store();
    await store.load();
    store.edit("a");
    expect(store.editing?.id).toBe("a");
    if (store.editing !== null) {
      store.editing.profile.profile.name = "Changed";
    }
    expect(store.entry("a")?.profile?.profile.name).toBe("Customer A");
    store.edit(null);
    expect(store.editing?.id).toBeNull();
    expect(store.editing?.profile.profile.name).toBe("");
    store.closeEditor();
    expect(store.editing).toBeNull();
  });

  it("opens the apply dialog with a profile chosen", () => {
    const store = rust().store();
    store.openApply("a");
    expect(store.applyOpen).toBe(true);
    expect(store.applyId).toBe("a");
    store.closeApply();
    expect(store.applyOpen).toBe(false);
  });

  it("asks Rust which report the project's profile preselects", async () => {
    const r = rust();
    const got: (ReportDocument | null)[] = [];
    const store = r.store();
    const followed = store.followReport((kind) => got.push(kind));
    // No profile in the project: nothing to ask, nothing chosen.
    await followed.refresh();
    expect(got).toEqual([null]);

    if (r.state.project !== null) {
      r.state.project.profile = newProfile("Customer A");
    }
    await followed.refresh();
    expect(got).toEqual([null, "check_sheet"]);
  });

  it("a new profile starts with the defaults of a new project", () => {
    const profile = newProfile("X");
    expect(profile.numbering.strategy).toBe("sheet_zone");
    expect(profile.numbering.lock_on_issue).toBe(true);
    expect(profile.tolerance.default_general).toBe("");
    expect(profile.export.templates).toEqual([]);
  });
});
