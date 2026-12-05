<script lang="ts">
  import AppDialog from "./AppDialog.svelte";
  import ErrorDetails from "./ErrorDetails.svelte";
  import { untrack } from "svelte";
  import { commandErrorMessage, errorDetail } from "$lib/errors";
  import { LOCALE_NAMES, getLocale, m } from "$lib/i18n";
  import { locales } from "$lib/paraglide/runtime.js";
  import type { KeyboardStore } from "$lib/stores/keyboard.svelte";
  import { settingsStore, type SettingsStore } from "$lib/stores/settings.svelte";
  import { buttonClass, fieldClass } from "$lib/ui/fields";

  /**
   * The first run dialog (R.8, NFR-UX-02): language, user name and company name, asked once per
   * user. Rust says when it is due (`first_run_pending`) and remembers the answer in the
   * settings (`first_run_done`), also when the dialog is skipped. Every choice stays changeable
   * in File > Options. No update question (D-05).
   */
  interface Props {
    settings?: SettingsStore;
    keyboard?: KeyboardStore;
  }

  let { settings = settingsStore, keyboard }: Props = $props();

  const SYSTEM = "system";

  // What is typed stays here until Continue; Skip stores none of it.
  const stored = untrack(() => settings.current);
  let locale = $state(stored.locale ?? SYSTEM);
  let userName = $state(stored.user_name);
  let companyName = $state(stored.company_name);
  let busy = $state(false);

  /** Skip, Escape and the close button: the dialog is answered, nothing else changes. */
  async function skip(): Promise<void> {
    if (!busy) {
      busy = true;
      await settings.update({ first_run_done: true });
      busy = false;
    }
  }

  /** Continue: stores the names and the language. A new language reloads the window. */
  async function start(): Promise<void> {
    if (busy) {
      return;
    }
    busy = true;
    const chosen = locale === SYSTEM ? null : locale;
    const languageChanged = chosen !== settings.current.locale;
    const saved = await settings.update({
      first_run_done: true,
      user_name: userName,
      company_name: companyName,
    });
    if (saved && languageChanged) {
      await settings.setLocale(chosen);
    }
    busy = false;
  }

  const inputClass = fieldClass("w-full");
</script>

<AppDialog
  open={settings.firstRunPending}
  onClose={() => void skip()}
  title={m.first_run_title()}
  description={m.first_run_text()}
  closeLabel={m.setup_skip()}
  alert
  width="wide"
  testid="first-run-dialog"
  {keyboard}
>
  <div class="flex flex-col gap-3 text-sm">
    <label class="flex flex-col gap-1 text-text-muted">
      {m.language_label()}
      <select class={inputClass} bind:value={locale}>
        <option value={SYSTEM}>{m.language_system()} ({LOCALE_NAMES[getLocale()]})</option>
        {#each locales as l (l)}
          <option value={l}>{LOCALE_NAMES[l]}</option>
        {/each}
      </select>
    </label>
    <label class="flex flex-col gap-1 text-text-muted">
      {m.user_name_label()}
      <input
        class={inputClass}
        type="text"
        autocomplete="off"
        spellcheck="false"
        placeholder={settings.osUserName}
        bind:value={userName}
      />
      <span class="text-xs">{m.first_run_user_hint({ name: settings.osUserName })}</span>
    </label>
    <label class="flex flex-col gap-1 text-text-muted">
      {m.company_name_label()}
      <input
        class={inputClass}
        type="text"
        autocomplete="off"
        spellcheck="false"
        bind:value={companyName}
      />
      <span class="text-xs">{m.first_run_company_hint()}</span>
    </label>
    {#if settings.error}
      <p class="text-danger" role="alert">
        <span aria-hidden="true">⚠</span>
        {commandErrorMessage(settings.error)}
      </p>
      <ErrorDetails detail={errorDetail(settings.error)} />
    {/if}
  </div>
  {#snippet actions()}
    <button
      type="button"
      class={buttonClass.primary}
      disabled={busy}
      data-action="first_run_start"
      onclick={() => void start()}
    >
      {m.first_run_start()}
    </button>
  {/snippet}
</AppDialog>
