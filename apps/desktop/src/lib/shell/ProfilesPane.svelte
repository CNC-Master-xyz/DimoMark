<script lang="ts">
  /**
   * File > Profiles (FR-SET-01, FR-SET-02): the library of customer profiles. Lists the profiles
   * of the user's library, creates, edits, renames, deletes, imports and exports them, saves the
   * settings of the open project as a profile and opens the dialog that applies one. Rust keeps
   * the files and checks them; this pane shows the list and the refusals. A file that cannot be
   * used stays in the list with the reason, so nothing is hidden.
   */
  import ErrorDetails from "$lib/components/ErrorDetails.svelte";
  import { commandErrorMessage, errorDetail, profileReasonText } from "$lib/errors";
  import { m, strategyLabel } from "$lib/i18n";
  import { entryName, skipText, templateLabel } from "$lib/profile-labels";
  import { exportStore } from "$lib/stores/export.svelte";
  import { projectStore } from "$lib/stores/project.svelte";
  import { profileStore as appProfiles, type ProfileStore } from "$lib/stores/profiles.svelte";
  import { buttonClass, fieldClass } from "$lib/ui/fields";
  import { onMount } from "svelte";

  interface Props {
    /** The profile store; the app's by default, a fake in tests. */
    profiles?: ProfileStore;
    /** Whether a project is open, which the apply and save buttons need; the app's by default. */
    projectOpen?: boolean;
  }

  let { profiles = appProfiles, projectOpen }: Props = $props();
  const hasProject = $derived(projectOpen ?? projectStore.isOpen);

  onMount(() => {
    void profiles.load();
  });

  /** The ID of the entry being renamed or asked about deleting, `null` for none. */
  let renaming = $state<string | null>(null);
  let renameText = $state("");
  let deleting = $state<string | null>(null);
  let currentName = $state("");

  function startRename(id: string, name: string): void {
    deleting = null;
    renaming = id;
    renameText = name;
  }

  async function finishRename(): Promise<void> {
    if (renaming === null) {
      return;
    }
    const saved = await profiles.rename(renaming, renameText.trim());
    if (saved !== undefined) {
      renaming = null;
    }
  }

  async function confirmDelete(id: string): Promise<void> {
    if (await profiles.remove(id)) {
      deleting = null;
    }
  }

  async function saveCurrent(): Promise<void> {
    const saved = await profiles.saveCurrent(currentName.trim(), exportStore.document);
    if (saved !== undefined) {
      currentName = "";
    }
  }

  const notice = $derived(profiles.notice);
  const error = $derived(profiles.error);

  const boxClass = "flex flex-col gap-3 rounded-xl border border-border bg-surface p-4 shadow-sm";
  const headingClass = "font-heading text-base font-semibold";
  const inputClass = fieldClass("w-full max-w-80");
</script>

<div class="flex max-w-4xl flex-col gap-5" data-testid="file-profiles">
  <div>
    <h1 class="font-heading text-3xl font-semibold tracking-tight">{m.profiles_title()}</h1>
    <p class="mt-1 text-text-muted">{m.profiles_lead()}</p>
  </div>

  {#if error !== null}
    <div role="alert" class="text-danger" data-testid="profiles-error">
      <p><span aria-hidden="true">⚠</span> {commandErrorMessage(error)}</p>
      <ErrorDetails detail={errorDetail(error)} />
    </div>
  {:else if notice !== null}
    <div role="status" class="text-sm text-text" data-testid="profiles-notice">
      {#if notice.kind === "saved"}
        <p><span aria-hidden="true">✓</span> {m.profiles_notice_saved({ name: notice.name })}</p>
      {:else if notice.kind === "imported"}
        <p><span aria-hidden="true">✓</span> {m.profiles_notice_imported({ name: notice.name })}</p>
      {:else if notice.kind === "exported"}
        <p><span aria-hidden="true">✓</span> {m.profiles_notice_exported({ file: notice.file })}</p>
      {:else if notice.kind === "deleted"}
        <p><span aria-hidden="true">✓</span> {m.profiles_notice_deleted({ name: notice.name })}</p>
      {:else}
        <p><span aria-hidden="true">✓</span> {m.profiles_notice_applied({ name: notice.name })}</p>
      {/if}
      {#if (notice.kind === "saved" || notice.kind === "applied") && notice.skipped.length > 0}
        <p class="mt-1 text-text-muted">{m.profiles_left_out()}:</p>
        <ul class="list-disc pl-5 text-text-muted">
          {#each notice.skipped as skip (skip.setting)}
            <li>{skipText(skip)}</li>
          {/each}
        </ul>
      {/if}
    </div>
  {/if}

  <section class={boxClass} aria-labelledby="profiles-library">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <h2 id="profiles-library" class={headingClass}>{m.profiles_library()}</h2>
      <div class="flex flex-wrap gap-2">
        <button
          type="button"
          class={buttonClass.secondary}
          data-action="profile-new"
          disabled={profiles.busy}
          onclick={() => {
            profiles.edit(null);
          }}>{m.profiles_new()}</button
        >
        <button
          type="button"
          class={buttonClass.secondary}
          data-action="profile-import"
          disabled={profiles.busy}
          onclick={() => void profiles.importFile()}>{m.profiles_import()}</button
        >
      </div>
    </div>

    {#if profiles.entries.length === 0}
      <p class="text-text-muted" data-testid="profiles-empty">{m.profiles_empty()}</p>
    {:else}
      <ul class="flex flex-col divide-y divide-border" data-testid="profile-list">
        {#each profiles.entries as entry (entry.id)}
          {@const name = entryName(entry)}
          <li class="flex flex-col gap-1.5 py-2.5" data-profile={entry.id}>
            <div class="flex flex-wrap items-center justify-between gap-2">
              {#if renaming === entry.id}
                <form
                  class="flex flex-wrap items-center gap-2"
                  onsubmit={(e) => {
                    e.preventDefault();
                    void finishRename();
                  }}
                >
                  <label class="flex items-center gap-2">
                    <span class="text-text-muted">{m.profiles_rename_label()}</span>
                    <input
                      class={inputClass}
                      type="text"
                      autocomplete="off"
                      data-field="profile-rename"
                      bind:value={renameText}
                    />
                  </label>
                  <button type="submit" class={buttonClass.primary} data-action="profile-rename-ok"
                    >{m.profile_save()}</button
                  >
                  <button
                    type="button"
                    class={buttonClass.secondary}
                    onclick={() => {
                      renaming = null;
                    }}>{m.profile_cancel()}</button
                  >
                </form>
              {:else}
                <span class="font-semibold" data-testid="profile-name">{name}</span>
                <div class="flex flex-wrap gap-1.5">
                  {#if entry.profile !== null}
                    <button
                      type="button"
                      class={buttonClass.secondary}
                      data-action="profile-apply"
                      disabled={!hasProject}
                      onclick={() => {
                        profiles.openApply(entry.id);
                      }}>{m.profiles_apply()}</button
                    >
                    <button
                      type="button"
                      class={buttonClass.secondary}
                      data-action="profile-edit"
                      onclick={() => {
                        profiles.edit(entry.id);
                      }}>{m.profiles_edit()}</button
                    >
                    <button
                      type="button"
                      class={buttonClass.secondary}
                      data-action="profile-rename"
                      onclick={() => {
                        startRename(entry.id, name);
                      }}>{m.profiles_rename()}</button
                    >
                    <button
                      type="button"
                      class={buttonClass.secondary}
                      data-action="profile-export"
                      disabled={profiles.busy}
                      onclick={() => void profiles.exportFile(entry.id)}
                      >{m.profiles_export()}</button
                    >
                  {/if}
                  <button
                    type="button"
                    class={buttonClass.secondary}
                    data-action="profile-delete"
                    onclick={() => {
                      renaming = null;
                      deleting = entry.id;
                    }}>{m.profiles_delete()}</button
                  >
                </div>
              {/if}
            </div>

            {#if entry.profile !== null}
              <p class="text-xs text-text-muted">
                {m.profiles_summary_numbering()}: {strategyLabel(entry.profile.numbering.strategy)}
                {#if entry.profile.tolerance.default_general !== ""}
                  · {m.profiles_summary_general()}: {entry.profile.tolerance.default_general}
                {/if}
                {#if entry.profile.export.templates.length > 0}
                  · {entry.profile.export.templates.map(templateLabel).join(", ")}
                {/if}
              </p>
            {:else if entry.problem !== null}
              <div class="text-sm text-danger" data-testid="profile-problem">
                <p>
                  <span aria-hidden="true">⚠</span>
                  {m.profiles_invalid()}: {profileReasonText(entry.problem.reason)}
                </p>
                <ErrorDetails detail={entry.problem.message} />
              </div>
            {/if}

            {#if deleting === entry.id}
              <div class="flex flex-wrap items-center gap-2" role="alert">
                <span>{m.profiles_delete_question({ name })}</span>
                <button
                  type="button"
                  class={buttonClass.danger}
                  data-action="profile-delete-confirm"
                  onclick={() => void confirmDelete(entry.id)}>{m.profiles_delete()}</button
                >
                <button
                  type="button"
                  class={buttonClass.secondary}
                  onclick={() => {
                    deleting = null;
                  }}>{m.profile_cancel()}</button
                >
              </div>
            {/if}
          </li>
        {/each}
      </ul>
    {/if}
  </section>

  <section class={boxClass} aria-labelledby="profiles-current">
    <h2 id="profiles-current" class={headingClass}>{m.profiles_save_current()}</h2>
    <p class="text-text-muted">
      {hasProject ? m.profiles_save_current_hint() : m.profiles_no_project()}
    </p>
    <form
      class="flex flex-wrap items-center gap-2"
      onsubmit={(e) => {
        e.preventDefault();
        void saveCurrent();
      }}
    >
      <label class="flex items-center gap-2">
        <span class="text-text-muted">{m.profile_name()}</span>
        <input
          class={inputClass}
          type="text"
          autocomplete="off"
          disabled={!hasProject}
          data-field="profile-current-name"
          bind:value={currentName}
        />
      </label>
      <button
        type="submit"
        class={buttonClass.primary}
        data-action="profile-save-current"
        disabled={!hasProject || profiles.busy || currentName.trim() === ""}
        >{m.profiles_save_current_button()}</button
      >
    </form>
  </section>
</div>
