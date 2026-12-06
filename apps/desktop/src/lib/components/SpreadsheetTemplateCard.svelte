<script lang="ts">
  import { commandErrorMessage, errorDetail, m } from "$lib/i18n";
  import {
    SpreadsheetTemplateStore,
    templateStore as appStore,
  } from "$lib/stores/spreadsheet-template.svelte";
  import {
    templateBlockText,
    templateProblemText,
    templateReasonText,
    templateWhere,
  } from "$lib/template-texts";
  import ErrorDetails from "./ErrorDetails.svelte";

  interface Props {
    /** The template store; the app's unless a test passes its own. */
    store?: SpreadsheetTemplateStore;
  }

  let { store = appStore }: Props = $props();

  /**
   * Fill a spreadsheet template (FR-EXP-05, A.24): choose the Excel file, see which placeholders
   * and repeated rows Rust found and what is wrong with them, then export a filled copy. The
   * card shows what Rust reports; it reads no workbook.
   */
  const info = $derived(store.info);
  const problems = $derived(info?.problems ?? []);
  const unknown = $derived((info?.placeholders ?? []).filter((p) => !p.known).length);

  const buttonClass =
    "min-h-10 shrink-0 rounded-lg bg-accent-strong px-4 text-accent-ink hover:opacity-90 disabled:opacity-40";
  const quietClass =
    "min-h-10 shrink-0 rounded-lg border border-border px-4 hover:bg-surface-muted disabled:opacity-40";
</script>

<section
  class="flex flex-col gap-3 rounded-xl border border-border bg-surface p-4 shadow-sm"
  data-testid="template-card"
  aria-labelledby="template-title"
>
  <div class="flex items-start gap-4">
    <div class="flex-1">
      <h2 id="template-title" class="font-semibold">{m.template_title()}</h2>
      <p class="text-text-muted">{m.template_description({ example: "{{part_number}}" })}</p>
    </div>
    <button
      type="button"
      class={info ? quietClass : buttonClass}
      disabled={store.busy}
      data-testid="template-choose"
      onclick={() => void store.choose()}
    >
      {info ? m.template_choose_other() : m.template_choose()}
    </button>
  </div>

  {#if store.refusal}
    <div role="alert" class="text-sm text-danger" data-testid="template-refusal">
      <p><span aria-hidden="true">⚠</span> {templateReasonText(store.refusal.reason)}</p>
      <ErrorDetails detail={store.refusal.message} />
    </div>
  {/if}

  {#if info}
    <div class="flex flex-col gap-3" data-testid="template-info">
      <div class="flex items-center gap-3">
        <p class="flex-1 font-medium break-all">{m.template_file({ name: info.name })}</p>
        <button
          type="button"
          class="text-sm font-medium text-accent-strong underline-offset-2 hover:underline"
          onclick={() => void store.clear()}
        >
          {m.template_forget()}
        </button>
      </div>

      <div>
        <h3 class="font-semibold">{m.template_placeholders()}</h3>
        {#if info.placeholders.length === 0}
          <p class="text-text-muted" data-testid="template-no-placeholders">
            {m.template_no_placeholders()}
          </p>
        {:else}
          <ul class="mt-1 flex flex-col gap-1" data-testid="template-placeholders">
            {#each info.placeholders as placeholder (placeholder.name)}
              <li class="flex flex-wrap items-baseline gap-x-2" data-known={placeholder.known}>
                <code class="font-mono">{"{{" + placeholder.name + "}}"}</code>
                {#if !placeholder.known}
                  <span class="font-medium text-danger">
                    <span aria-hidden="true">⚠</span>
                    {m.template_placeholder_unknown()}
                  </span>
                {/if}
                <span class="text-xs text-text-muted">
                  {m.template_placeholder_count({
                    count: String(placeholder.count),
                    where: templateWhere(placeholder.first),
                  })}
                </span>
              </li>
            {/each}
          </ul>
        {/if}
      </div>

      <div>
        <h3 class="font-semibold">{m.template_blocks_title()}</h3>
        {#if info.blocks.length === 0}
          <p class="text-text-muted" data-testid="template-no-blocks">{m.template_no_blocks()}</p>
        {:else}
          <ul class="mt-1 list-inside list-disc" data-testid="template-blocks">
            {#each info.blocks as block (block.sheet + ":" + String(block.first_row))}
              <li>{templateBlockText(block)}</li>
            {/each}
          </ul>
        {/if}
      </div>

      {#if problems.length > 0}
        <div data-testid="template-problems" data-unknown={unknown}>
          <h3 class="font-semibold">{m.template_problems()}</h3>
          <ul class="mt-1 flex flex-col gap-1">
            {#each problems as problem, index (index)}
              <li class="text-danger">
                <span aria-hidden="true">⚠</span>
                {templateProblemText(problem)}
              </li>
            {/each}
          </ul>
        </div>
      {/if}

      <div class="flex items-center gap-3">
        <button
          type="button"
          class={buttonClass}
          disabled={!store.canExport}
          data-testid="template-export"
          onclick={() => void store.export()}
        >
          {m.template_export()}
        </button>
      </div>
    </div>
  {/if}

  <div aria-live="polite" class="text-sm" data-testid="template-status">
    {#if store.busy && info}
      <p class="text-text-muted">{m.template_waiting()}</p>
    {:else if store.error}
      <p class="text-danger" role="alert">
        <span aria-hidden="true">⚠</span>
        {commandErrorMessage(store.error)}
      </p>
      <ErrorDetails detail={errorDetail(store.error)} />
    {:else if store.exportRefusal}
      <p class="text-danger" role="alert" data-testid="template-export-refusal">
        <span aria-hidden="true">⚠</span>
        {templateReasonText(store.exportRefusal.reason)}
      </p>
      <ErrorDetails detail={store.exportRefusal.message} />
    {:else if store.done}
      <p class="text-success" data-testid="template-done">
        <span aria-hidden="true">✓</span>
        {m.template_done({ file: store.done.fileName })}
      </p>
      {#if store.done.openError}
        <p class="text-danger" role="alert">
          <span aria-hidden="true">⚠</span>
          {m.template_open_failed({ message: commandErrorMessage(store.done.openError) })}
        </p>
        <ErrorDetails detail={errorDetail(store.done.openError)} />
      {/if}
    {/if}
  </div>
</section>
