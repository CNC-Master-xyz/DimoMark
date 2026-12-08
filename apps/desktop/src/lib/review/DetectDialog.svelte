<script lang="ts">
  /**
   * The Detect dialog (A.12, FR-REC-03, FR-DOC-08): which sheets to read, the progress of the
   * job with Cancel, then what was added to the review queue per sheet, sheets without PDF
   * text, and what the title block offers. "Use for the project" takes the ticked settings
   * over as one undo step; nothing of the title block changes the project before that.
   */
  import AppDialog from "$lib/components/AppDialog.svelte";
  import { commandErrorMessage } from "$lib/errors";
  import { m } from "$lib/i18n";
  import type { SheetId } from "$lib/ipc/bindings";
  import {
    detectionStore as appDetection,
    type DetectionStore,
  } from "$lib/stores/detection.svelte";
  import { view } from "$lib/stores/view.svelte";
  import { buttonClass } from "$lib/ui/fields";
  import { takeOverLabel, titleKeyLabel } from "./detect-labels";

  interface Props {
    /** The detection store; the app's unless a test passes its own. */
    detection?: DetectionStore;
    /** The sheet on screen: its ID and number from 1. */
    shown?: { id: SheetId; number: number } | undefined;
    /** Number of sheets of the current drawing. */
    sheetCount?: number;
  }

  let { detection = appDetection, shown, sheetCount = 0 }: Props = $props();

  const uid = $props.id();
  const current = $derived(detection.current);
  const done = $derived(current.state === "done" ? current.summary : null);
  const offer = $derived(done?.title_block ?? null);
  const taking = $derived(detection.takeOver);
  /** Without a sheet on screen a run reads all sheets, whatever was chosen before. */
  const allSheets = $derived(detection.scope === "all" || shown === undefined);
</script>

<AppDialog
  open={current.state !== "closed"}
  onClose={() => void detection.close()}
  title={m.detect_title()}
  description={current.state === "choose" ? m.detect_lead() : undefined}
  closeLabel={detection.running ? m.detect_cancel() : m.detect_close()}
  width="wide"
  testid="detect"
>
  {#if current.state === "choose"}
    <fieldset class="flex flex-col gap-1 text-sm">
      <legend class="mb-1 text-text-muted">{m.detect_scope()}</legend>
      <label class="flex items-center gap-2">
        <input
          type="radio"
          name="{uid}-scope"
          value="sheet"
          disabled={shown === undefined}
          checked={!allSheets}
          onchange={() => {
            detection.scope = "sheet";
          }}
        />
        {m.detect_scope_sheet({ number: String(shown?.number ?? 1) })}
      </label>
      <label class="flex items-center gap-2">
        <input
          type="radio"
          name="{uid}-scope"
          value="all"
          checked={allSheets}
          onchange={() => {
            detection.scope = "all";
          }}
        />
        {m.detect_scope_all({ count: String(sheetCount) })}
      </label>
    </fieldset>
  {:else if current.state === "starting" || current.state === "running"}
    {@const fraction = current.state === "running" ? current.fraction : 0}
    <div class="flex flex-col gap-2" data-testid="detect-progress" aria-live="polite">
      <span class="text-sm">
        {current.state === "running" && current.cancelling
          ? m.detect_cancelling()
          : m.detect_running()}
      </span>
      <progress class="w-full" max="1" value={fraction} aria-label={m.detect_progress_label()}
      ></progress>
    </div>
  {:else if current.state === "cancelled"}
    <p class="text-sm text-text-muted" role="status" data-testid="detect-cancelled">
      <span aria-hidden="true">⊘</span>
      {m.detect_cancelled()}
    </p>
  {:else if current.state === "project_changed"}
    <p class="text-sm text-danger" role="alert">
      <span aria-hidden="true">⚠</span>
      {m.detect_project_changed()}
    </p>
  {:else if current.state === "failed"}
    <p class="text-sm text-danger" role="alert">
      <span aria-hidden="true">✕</span>
      {commandErrorMessage(current.error)}
    </p>
  {:else if done}
    <section class="flex flex-col gap-1 text-sm" data-testid="detect-result" aria-live="polite">
      <p class={done.added > 0 ? "text-success" : ""}>
        <span aria-hidden="true">{done.added > 0 ? "✓" : "ℹ"}</span>
        {done.added === 0
          ? m.detect_added_none()
          : done.added === 1
            ? m.detect_added_one()
            : m.detect_added_other({ count: String(done.added) })}
      </p>
      <ul class="flex flex-col gap-0.5 text-xs text-text-muted">
        {#each done.sheets as sheet (sheet.sheet)}
          <li data-sheet={sheet.number}>
            {#if sheet.has_text}
              {m.detect_sheet_line({
                number: String(sheet.number),
                added: String(sheet.added),
                skipped: String(sheet.skipped_existing),
                uncovered: String(sheet.uncovered),
              })}
              {#if sheet.ocr}
                <span class="block text-warning" data-ocr>
                  <span aria-hidden="true">⚠</span>
                  {m.detect_sheet_ocr({ number: String(sheet.number) })}
                </span>
              {/if}
            {:else}
              <span class="text-warning" role="alert">
                <span aria-hidden="true">⚠</span>
                {m.detect_sheet_no_text({ number: String(sheet.number) })}
              </span>
            {/if}
            {#if sheet.truncated}
              <span class="block text-warning">
                <span aria-hidden="true">⚠</span>
                {m.detect_sheet_truncated({ number: String(sheet.number) })}
              </span>
            {/if}
          </li>
        {/each}
        {#if done.links > 0}
          <li>{m.detect_links({ count: String(done.links) })}</li>
        {/if}
        {#if done.unmatched_flags > 0}
          <li>{m.detect_unmatched_flags({ count: String(done.unmatched_flags) })}</li>
        {/if}
      </ul>
      {#if done.added > 0}
        <p class="text-xs">{m.detect_check_all()}</p>
      {/if}
    </section>

    {#if offer}
      <section
        aria-labelledby="{uid}-title-block"
        class="flex flex-col gap-2 border-t border-border pt-2 text-sm"
        data-testid="detect-title-block"
      >
        <h3 id="{uid}-title-block" class="font-semibold">{m.detect_title_block()}</h3>
        <p class="text-xs text-text-muted">{m.detect_title_block_lead()}</p>
        <dl class="grid grid-cols-[auto_minmax(0,1fr)] gap-x-4 gap-y-0.5 text-xs">
          {#each offer.fields as field (field.key)}
            <dt class="text-text-muted">{titleKeyLabel(field.key)}</dt>
            <dd class="break-words">{field.text}</dd>
          {/each}
        </dl>
        {#each offer.settings as setting (setting.setting)}
          <label class="flex items-start gap-2" data-setting={setting.setting}>
            <input
              type="checkbox"
              class="mt-1"
              disabled={!setting.available || taking.state === "taken"}
              checked={detection.chosen.includes(setting.setting)}
              onchange={(e) => {
                detection.toggle(setting.setting, e.currentTarget.checked);
              }}
            />
            <span class="flex flex-col">
              <span>{takeOverLabel(setting.setting)}: {setting.text}</span>
              <span class="text-xs text-text-muted">
                {setting.current === ""
                  ? m.detect_setting_empty()
                  : m.detect_setting_current({ value: setting.current })}
              </span>
              {#if !setting.available}
                <span class="text-xs text-warning">{m.detect_setting_unavailable()}</span>
              {/if}
            </span>
          </label>
        {/each}
        {#if taking.state === "taken"}
          <p class="text-xs text-success" role="status">
            <span aria-hidden="true">✓</span>
            {m.detect_taken()}
          </p>
        {:else if taking.state === "failed"}
          <p class="text-xs text-danger" role="alert">
            <span aria-hidden="true">✕</span>
            {commandErrorMessage(taking.error)}
          </p>
        {/if}
      </section>
    {/if}
  {/if}

  {#snippet actions()}
    {#if current.state === "choose"}
      <button
        type="button"
        class={buttonClass.primary}
        data-action="detect"
        onclick={() => void detection.start(shown?.id)}
      >
        {m.detect_start()}
      </button>
    {:else if done}
      {#if offer && taking.state !== "taken"}
        <button
          type="button"
          class={buttonClass.secondary}
          data-action="take-over"
          disabled={taking.state === "busy"}
          onclick={() => void detection.takeOverTitleBlock()}
        >
          {m.detect_take_over()}
        </button>
      {/if}
      {#if done.added > 0}
        <button
          type="button"
          class={buttonClass.primary}
          data-action="show-queue"
          onclick={() => {
            view.set("review");
            void detection.close();
          }}
        >
          {m.detect_show_queue()}
        </button>
      {/if}
    {:else if current.state === "project_changed" || current.state === "cancelled"}
      <button
        type="button"
        class={buttonClass.primary}
        data-action="again"
        onclick={() => {
          detection.open();
        }}
      >
        {m.detect_start()}
      </button>
    {/if}
  {/snippet}
</AppDialog>
