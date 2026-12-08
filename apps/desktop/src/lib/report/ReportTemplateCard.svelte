<script lang="ts">
  import { untrack } from "svelte";
  import ErrorDetails from "$lib/components/ErrorDetails.svelte";
  import { commandErrorMessage, errorDetail, m } from "$lib/i18n";
  import type { ReportTemplateEntry } from "$lib/ipc/bindings";
  import {
    reportTemplates as appTemplates,
    type ReportTemplateStore,
  } from "./report-templates.svelte";
  import { documentTitle, templateReason } from "./template-reasons";

  interface Props {
    /** The report templates; the app's unless a test passes its own. */
    store?: ReportTemplateStore;
  }

  let { store = appTemplates }: Props = $props();

  /**
   * The templates of the Report tab (A.22, FR-EXP-07, FR-EXP-08): the choice of the template
   * the reports and the preview use, the folders that cannot be used with the reason, and
   * import, export and removal of template packs. Rust checks every folder and says what is
   * wrong; this card shows it. The template folder is shown as text because the app cannot
   * open a folder (NFR-SEC-01).
   */
  const listed = $derived(store.templates);
  const chosen = $derived(listed?.selected ?? null);
  const usable = $derived((listed?.entries ?? []).filter((e) => e.problem === null));
  const broken = $derived((listed?.entries ?? []).filter((e) => e.problem !== null));
  const own = $derived(usable.filter((e) => !e.bundled));
  const notice = $derived(store.notice);

  /** The folder the user is asked about before it is removed. */
  let removing = $state<ReportTemplateEntry | null>(null);

  // Ask again when the choice changes (the user, the remembered setting or a profile).
  $effect(() => {
    void store.chosen;
    untrack(() => {
      void store.load();
    });
  });

  function label(entry: ReportTemplateEntry): string {
    if (entry.bundled) {
      return m.tpl_bundled();
    }
    return m.tpl_option({ id: entry.id ?? "", version: String(entry.version ?? 0) });
  }

  function documents(entry: ReportTemplateEntry): string {
    return entry.documents.map(documentTitle).join(", ");
  }

  const buttonClass =
    "min-h-9 rounded-lg border border-border-strong bg-surface px-3 text-sm text-text hover:bg-hover aria-disabled:opacity-45";
  const dangerClass =
    "min-h-9 rounded-lg border border-danger bg-surface px-3 text-sm text-danger hover:bg-hover aria-disabled:opacity-45";
</script>

<section
  class="flex flex-col gap-2 border-b border-border px-3.5 py-3 text-sm"
  aria-label={m.tpl_title()}
  data-testid="report-templates"
>
  <h3 class="m-0 text-sm font-semibold">{m.tpl_title()}</h3>

  <label class="flex flex-col gap-1">
    <span class="text-text-muted">{m.tpl_choose()}</span>
    <select
      class="min-h-9 rounded-lg border border-border-strong bg-surface px-2 text-text"
      data-testid="template-select"
      value={chosen ?? ""}
      disabled={store.busy}
      onchange={(e) => {
        const id = e.currentTarget.value;
        void store.choose(id === "" ? null : id);
      }}
    >
      <option value="">{m.tpl_bundled()}</option>
      {#each own as entry (entry.folder)}
        <option value={entry.id ?? ""}>{label(entry)}</option>
      {/each}
    </select>
  </label>

  {#if listed?.missing}
    <p class="m-0 text-warning" role="status" data-testid="template-missing">
      <span aria-hidden="true">⚠</span>
      {m.tpl_missing({ id: listed.missing })}
    </p>
  {/if}
  {#if store.profileMissing}
    <p class="m-0 text-warning" role="status" data-testid="template-profile-missing">
      <span aria-hidden="true">⚠</span>
      {m.tpl_profile_missing({ id: store.profileMissing })}
    </p>
  {/if}

  {#if own.length === 0 && broken.length === 0 && listed !== null}
    <p class="m-0 text-text-muted" data-testid="template-empty">{m.tpl_empty()}</p>
  {/if}

  <ul class="m-0 flex list-none flex-col gap-2 p-0" data-testid="template-list">
    {#each usable as entry (entry.folder ?? "")}
      <li
        class="flex flex-col gap-1 rounded-lg border border-border p-2"
        data-template={entry.id}
        data-bundled={entry.bundled}
      >
        <span class="font-medium">{label(entry)}</span>
        <span class="text-xs text-text-muted"
          >{m.tpl_documents({ list: documents(entry) })}
          {#if !entry.spreadsheet}{m.tpl_pdf_only()}{/if}</span
        >
        <span class="flex flex-wrap gap-2">
          <button
            type="button"
            class={buttonClass}
            disabled={store.busy}
            aria-label={m.tpl_export_named({ name: entry.id ?? "" })}
            data-action="template-export"
            onclick={() => {
              if (entry.id !== null) {
                void store.exportPack(entry.id);
              }
            }}>{m.tpl_export()}</button
          >
          {#if !entry.bundled}
            <button
              type="button"
              class={dangerClass}
              disabled={store.busy}
              aria-label={m.tpl_remove_named({ name: entry.id ?? "" })}
              data-action="template-remove"
              onclick={() => {
                removing = entry;
              }}>{m.tpl_remove()}</button
            >
          {/if}
        </span>
      </li>
    {/each}
    {#each broken as entry (entry.folder ?? "")}
      <li
        class="flex flex-col gap-1 rounded-lg border border-warning p-2"
        data-template-broken={entry.folder}
      >
        <span class="font-medium">
          <span aria-hidden="true">⚠</span>
          {entry.folder}
          <span class="font-normal text-text-muted">({m.tpl_unusable()})</span>
        </span>
        {#if entry.problem}
          <span class="text-xs">{templateReason(entry.problem.reason)}</span>
          <ErrorDetails detail={entry.problem.message} />
        {/if}
        <span class="flex flex-wrap gap-2">
          <button
            type="button"
            class={dangerClass}
            disabled={store.busy}
            aria-label={m.tpl_remove_named({ name: entry.folder ?? "" })}
            data-action="template-remove"
            onclick={() => {
              removing = entry;
            }}>{m.tpl_remove()}</button
          >
        </span>
      </li>
    {/each}
  </ul>

  {#if removing}
    <div
      class="flex flex-col gap-2 rounded-lg border border-warning bg-bg p-3"
      role="alertdialog"
      aria-label={m.tpl_remove()}
      data-testid="template-remove-ask"
    >
      <p class="m-0">{m.tpl_remove_ask({ name: removing.id ?? removing.folder ?? "" })}</p>
      <div class="flex flex-wrap gap-2">
        <button
          type="button"
          class={dangerClass}
          data-action="template-remove-yes"
          onclick={() => {
            const entry = removing;
            removing = null;
            if (entry?.folder) {
              void store.remove(entry.folder, entry.id ?? entry.folder);
            }
          }}>{m.tpl_remove_yes()}</button
        >
        <button
          type="button"
          class={buttonClass}
          onclick={() => {
            removing = null;
          }}>{m.tpl_remove_no()}</button
        >
      </div>
    </div>
  {/if}

  <div class="flex flex-wrap gap-2">
    <button
      type="button"
      class={buttonClass}
      disabled={store.busy}
      data-action="template-import"
      onclick={() => void store.importPack()}>{m.tpl_import()}</button
    >
  </div>

  {#if notice}
    <div class="text-success" role="status" aria-live="polite" data-testid="template-notice">
      {#if notice.kind === "imported"}
        <p class="m-0">
          <span aria-hidden="true">✓</span>
          {notice.imported.length > 0
            ? m.tpl_imported({ names: notice.imported.join(", ") })
            : m.tpl_imported_none()}
        </p>
        {#each notice.skipped as skipped (skipped.name)}
          <p class="m-0 text-warning" data-testid="template-skipped">
            <span aria-hidden="true">⚠</span>
            {m.tpl_skipped({ name: skipped.name, reason: templateReason(skipped.problem.reason) })}
          </p>
          <ErrorDetails detail={skipped.problem.message} />
        {/each}
      {:else if notice.kind === "exported"}
        <p class="m-0"><span aria-hidden="true">✓</span> {m.tpl_exported({ file: notice.file })}</p>
      {:else}
        <p class="m-0"><span aria-hidden="true">✓</span> {m.tpl_removed({ name: notice.name })}</p>
      {/if}
    </div>
  {/if}
  {#if store.error}
    <div class="text-danger" role="alert" data-testid="template-error">
      <p class="m-0"><span aria-hidden="true">⚠</span> {commandErrorMessage(store.error)}</p>
      <ErrorDetails detail={errorDetail(store.error)} />
    </div>
  {/if}

  {#if listed}
    <p class="m-0 text-xs text-text-muted break-all" data-testid="template-folder">
      {m.tpl_folder({ path: listed.folder })}
    </p>
    <p class="m-0 text-xs text-text-muted">{m.tpl_folder_hint()}</p>
  {/if}
</section>
