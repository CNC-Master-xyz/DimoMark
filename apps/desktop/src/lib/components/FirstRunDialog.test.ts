// @vitest-environment happy-dom
import { flushSync, mount, tick, unmount } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import { m } from "$lib/i18n";
import type { AppSettings, SettingsView } from "$lib/ipc/bindings";
import { KeyboardStore } from "$lib/stores/keyboard.svelte";
import { DEFAULT_SETTINGS, SettingsStore, type SettingsApi } from "$lib/stores/settings.svelte";
import FirstRunDialog from "./FirstRunDialog.svelte";

let component: ReturnType<typeof mount> | null = null;

afterEach(() => {
  if (component) {
    void unmount(component);
    component = null;
  }
  document.body.innerHTML = "";
});

/** A settings store over a fake Rust that decides `first_run_pending` as Rust does. */
async function settingsWith(stored: AppSettings = DEFAULT_SETTINGS) {
  const sent: AppSettings[] = [];
  const view = (settings: AppSettings): SettingsView => ({
    settings,
    os_user_name: "anna",
    first_run_pending: !settings.first_run_done,
    ocr: { built: false, allowed: true, folder: "", missing: [] },
  });
  const api: SettingsApi = {
    get: () => Promise.resolve(view(stored)),
    set: (s) => {
      sent.push(s);
      return Promise.resolve({
        status: "ok",
        data: view({ ...s, user_name: s.user_name.trim(), company_name: s.company_name.trim() }),
      });
    },
  };
  const settings = new SettingsStore(api);
  await settings.load();
  return { settings, sent };
}

async function render(settings: SettingsStore) {
  const keyboard = new KeyboardStore();
  component = mount(FirstRunDialog, { target: document.body, props: { settings, keyboard } });
  flushSync();
  await tick();
  return keyboard;
}

function dialog(): HTMLElement | null {
  return document.querySelector("[data-testid=first-run-dialog]");
}

function field(label: string): HTMLInputElement | HTMLSelectElement {
  const found = [...document.querySelectorAll("label")].find((l) =>
    l.textContent.trim().startsWith(label),
  );
  const input = found?.querySelector<HTMLInputElement | HTMLSelectElement>("input, select");
  if (!input) {
    throw new Error(`no field ${label}`);
  }
  return input;
}

function button(text: string): HTMLButtonElement {
  const found = [...document.querySelectorAll("button")].find((b) => b.textContent.trim() === text);
  if (!found) {
    throw new Error(`no button ${text}`);
  }
  return found;
}

function type(input: HTMLInputElement | HTMLSelectElement, value: string) {
  input.value = value;
  const others =
    input instanceof HTMLSelectElement ? [...input.options].filter((o) => o.value !== value) : [];
  // happy-dom does not match `option:checked`, which Svelte reads the choice with. Svelte then
  // takes the first option that is not disabled, so the others are disabled for the event.
  for (const option of others) {
    option.disabled = true;
  }
  const event = input instanceof HTMLSelectElement ? "change" : "input";
  input.dispatchEvent(new Event(event, { bubbles: true }));
  for (const option of others) {
    option.disabled = false;
  }
  flushSync();
}

describe("first run dialog (R.8, NFR-UX-02)", () => {
  it("asks for language, user name and company name, and nothing about updates", async () => {
    const { settings } = await settingsWith();
    await render(settings);
    expect(dialog()?.textContent).toContain(m.first_run_title());
    const labels = [...document.querySelectorAll("label")].map(
      (l) => l.firstChild?.textContent?.trim() ?? "",
    );
    expect(labels).toEqual([m.language_label(), m.user_name_label(), m.company_name_label()]);
    expect(field(m.language_label()).value).toBe("system");
    expect((field(m.user_name_label()) as HTMLInputElement).placeholder).toBe("anna");
    expect(dialog()?.textContent.toLowerCase()).not.toContain("update");
  });

  it("stores the names on Continue and is not shown again", async () => {
    const { settings, sent } = await settingsWith();
    const setLocale = vi.spyOn(settings, "setLocale");
    await render(settings);
    type(field(m.user_name_label()), " Anna Muster ");
    type(field(m.company_name_label()), "Muster GmbH");
    button(m.first_run_start()).click();
    await vi.waitFor(() => {
      expect(dialog()).toBeNull();
    });
    expect(sent).toEqual([
      {
        ...DEFAULT_SETTINGS,
        first_run_done: true,
        user_name: " Anna Muster ",
        company_name: "Muster GmbH",
      },
    ]);
    expect(settings.current.user_name).toBe("Anna Muster");
    expect(settings.firstRunPending).toBe(false);
    // The language stayed "same as the system": no reload.
    expect(setLocale).not.toHaveBeenCalled();
  });

  it("switches the language after the names are stored", async () => {
    const { settings, sent } = await settingsWith();
    const setLocale = vi.spyOn(settings, "setLocale").mockResolvedValue();
    await render(settings);
    type(field(m.language_label()), "de");
    button(m.first_run_start()).click();
    await vi.waitFor(() => {
      expect(setLocale).toHaveBeenCalledWith("de");
    });
    expect(sent[0]?.first_run_done).toBe(true);
  });

  it("can be skipped: only the answer is stored, the typed names are not", async () => {
    const { settings, sent } = await settingsWith();
    await render(settings);
    type(field(m.user_name_label()), "Anna");
    button(m.setup_skip()).click();
    await vi.waitFor(() => {
      expect(dialog()).toBeNull();
    });
    expect(sent).toEqual([{ ...DEFAULT_SETTINGS, first_run_done: true }]);
  });

  it("stays away once it was answered, and blocks window shortcuts while open", async () => {
    const answered = await settingsWith({ ...DEFAULT_SETTINGS, first_run_done: true });
    const keyboard = await render(answered.settings);
    expect(dialog()).toBeNull();
    expect(keyboard.modals).toBe(0);
    if (component) {
      void unmount(component);
      component = null;
    }
    const fresh = await settingsWith();
    const blocked = await render(fresh.settings);
    expect(dialog()).not.toBeNull();
    expect(blocked.modals).toBe(1);
  });
});
