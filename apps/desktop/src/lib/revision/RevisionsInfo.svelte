<script lang="ts">
  /**
   * The drawing revisions of the project in File > Info (A.20, FR-RVC-01, FR-RVC-04): file name,
   * label, fingerprint, import date and which one is current. Another revision can be made
   * current, and one that nothing refers to any more can be removed; Rust refuses the removal
   * otherwise (`revision_in_use`). Both are undoable document commands.
   */
  import { m } from "$lib/i18n";
  import { projectStore as appProject, type ProjectStore } from "$lib/stores/project.svelte";
  import CommandButton from "$lib/shell/CommandButton.svelte";

  interface Props {
    projectStore?: ProjectStore;
  }

  let { projectStore = appProject }: Props = $props();

  const project = $derived(projectStore.project);
  const revisions = $derived(project?.revisions ?? []);
  const linkClass =
    "text-sm font-medium text-accent-strong underline-offset-2 hover:underline disabled:opacity-45";
</script>

{#if project}
  <ul class="flex flex-col gap-2 text-sm" data-testid="info-revisions">
    {#each revisions as revision, i (revision.id)}
      {@const current = revision.id === project.current_revision}
      <li
        class="flex flex-wrap items-center gap-x-3 gap-y-1 border-b border-border pb-2 last:border-b-0"
        data-current={current}
      >
        <span class="font-semibold"
          >{revision.label || m.revision_unlabelled({ number: String(i + 1) })}</span
        >
        <span class="min-w-0 break-all">{revision.file_name}</span>
        <code class="font-mono text-xs text-text-muted" title={revision.sha256}
          >{revision.sha256.slice(0, 12)}…</code
        >
        <span class="text-xs text-text-muted">{revision.imported_at.slice(0, 10)}</span>
        {#if current}
          <strong class="ml-auto text-xs text-success"
            ><span aria-hidden="true">✓</span> {m.info_revision_current()}</strong
          >
        {:else}
          <span class="ml-auto flex gap-3">
            <button
              type="button"
              class={linkClass}
              disabled={projectStore.busy}
              onclick={() =>
                void projectStore.execute({ type: "set_current_revision", revision: revision.id })}
              >{m.info_revision_make_current()}</button
            >
            <button
              type="button"
              class={linkClass}
              disabled={projectStore.busy}
              onclick={() =>
                void projectStore.execute({ type: "remove_revision", revision: revision.id })}
              >{m.info_revision_remove()}</button
            >
          </span>
        {/if}
      </li>
    {/each}
  </ul>
  <div class="flex flex-wrap gap-2">
    <CommandButton id="new_revision" />
    <CommandButton id="compare_revisions" />
  </div>
{/if}
