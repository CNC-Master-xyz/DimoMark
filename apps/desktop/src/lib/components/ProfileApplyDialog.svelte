<script lang="ts">
  /**
   * Apply a customer profile to the open project (FR-SET-01): choose a profile of the library,
   * read what applying would change and leave out, then apply it as one undo step. The summary
   * comes from Rust (`preview_profile`); nothing is decided here. A part that cannot be applied,
   * for example the numbering of a locked project or a general tolerance this version has no
   * table for, is listed with the reason and the rest is applied.
   */
  import { commandErrorMessage, errorDetail } from "$lib/errors";
  import { m } from "$lib/i18n";
  import type { CommandError, ProfilePreview } from "$lib/ipc/bindings";
  import { settingLabel, skipText } from "$lib/profile-labels";
  import { profileStore as appProfiles, type ProfileStore } from "$lib/stores/profiles.svelte";
  import { projectStore as appProject, type ProjectStore } from "$lib/stores/project.svelte";
  import { buttonClass, fieldClass } from "$lib/ui/fields";
  import { untrack } from "svelte";
  import AppDialog from "$lib/components/AppDialog.svelte";
  import ErrorDetails from "$lib/components/ErrorDetails.svelte";

  interface Props {
    /** The stores; the app's by default, fakes in tests. */
    profiles?: ProfileStore;
    projectStore?: ProjectStore;
  }

  let { profiles = appProfiles, projectStore = appProject }: Props = $props();

  const NONE = "";
  let chosen = $state(NONE);
  let preview = $state.raw<ProfilePreview | null>(null);
  let error = $state.raw<CommandError | null>(null);
  let turn = 0;
  let shown = false;

  const applied = $derived(projectStore.project?.profile?.profile.name ?? null);

  // The dialog starts with the profile it was opened for, and the library is read again.
  $effect(() => {
    const open = profiles.applyOpen;
    if (open !== shown) {
      shown = open;
      if (open) {
        untrack(() => {
          chosen = profiles.applyId ?? NONE;
          error = null;
          void profiles.load();
        });
      }
    }
  });

  // A closed project leaves nothing to apply the profile to.
  $effect(() => {
    if (!projectStore.isOpen) {
      untrack(() => {
        profiles.closeApply();
      });
    }
  });

  // The summary follows the choice and the project: another profile or an edit asks Rust again.
  $effect(() => {
    const id = chosen;
    const open = profiles.applyOpen;
    void projectStore.revision;
    const mine = ++turn;
    if (!open || id === NONE) {
      preview = null;
      return;
    }
    void untrack(() => profiles.preview(id)).then((result) => {
      if (mine !== turn) {
        return;
      }
      if (result.status === "ok") {
        preview = result.data;
        error = null;
      } else {
        preview = null;
        error = result.error;
      }
    });
  });

  async function apply(): Promise<void> {
    if (chosen === NONE) {
      return;
    }
    const result = await profiles.apply(chosen);
    if (result.status === "ok") {
      profiles.closeApply();
    } else {
      error = result.error;
    }
  }

  const selectClass = fieldClass("w-full");
  const characteristics = $derived(preview?.characteristics ?? 0);
</script>

<AppDialog
  open={profiles.applyOpen}
  onClose={() => {
    profiles.closeApply();
  }}
  title={m.profile_apply_title()}
  description={m.profile_apply_hint()}
  closeLabel={m.profile_apply_close()}
  width="wide"
  testid="profile-apply"
>
  <div class="flex flex-col gap-3 text-sm text-text">
    {#if applied !== null}
      <p class="text-text-muted" data-testid="profile-apply-current">
        {m.profile_apply_now({ name: applied })}
      </p>
    {/if}
    {#if profiles.usable.length === 0}
      <p class="text-text-muted" data-testid="profile-apply-empty">{m.profile_apply_empty()}</p>
    {:else}
      <label class="flex flex-col gap-1 text-text-muted">
        {m.profile_apply_select()}
        <select class={selectClass} data-field="profile-apply-select" bind:value={chosen}>
          <option value={NONE}>{m.profile_apply_choose()}</option>
          {#each profiles.usable as entry (entry.id)}
            <option value={entry.id}>{entry.profile?.profile.name ?? entry.id}</option>
          {/each}
        </select>
      </label>
    {/if}

    {#if preview !== null}
      <div class="flex flex-col gap-2" data-testid="profile-apply-summary">
        {#if preview.changes.length === 0}
          <p>{m.profile_apply_nothing()}</p>
        {:else}
          <p class="font-semibold">{m.profile_apply_changes()}</p>
          <ul class="list-disc pl-5" data-testid="profile-apply-changes">
            {#each preview.changes as setting (setting)}
              <li>{settingLabel(setting)}</li>
            {/each}
          </ul>
        {/if}
        {#if preview.skipped.length > 0}
          <p class="font-semibold">{m.profiles_left_out()}</p>
          <ul class="list-disc pl-5 text-text-muted" data-testid="profile-apply-skipped">
            {#each preview.skipped as skip (skip.setting)}
              <li>{skipText(skip)}</li>
            {/each}
          </ul>
        {/if}
        {#if characteristics > 0}
          <p class="text-text-muted">
            {characteristics === 1
              ? m.profile_apply_characteristics_one()
              : m.profile_apply_characteristics_other({ count: String(characteristics) })}
          </p>
        {/if}
      </div>
    {/if}

    {#if error !== null}
      <div role="alert" class="text-danger" data-testid="profile-apply-error">
        <p><span aria-hidden="true">⚠</span> {commandErrorMessage(error)}</p>
        <ErrorDetails detail={errorDetail(error)} />
      </div>
    {/if}
  </div>
  {#snippet actions()}
    <button
      type="button"
      class={buttonClass.primary}
      data-action="apply-profile"
      disabled={chosen === NONE || preview === null}
      onclick={() => void apply()}>{m.profile_apply_button()}</button
    >
  {/snippet}
</AppDialog>
