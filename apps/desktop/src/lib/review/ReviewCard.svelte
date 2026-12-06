<script lang="ts">
  /**
   * The card of the active review entry, right of the drawing (A.10, FR-REV-03): the source cut
   * out of the drawing next to the values DimoMark read, fields it is unsure of marked, the
   * explanation of the limits, and the decisions. The fields use the editors of the properties
   * pane; every edit is one undoable command (`update_proposal` for a proposal,
   * `update_fields` for a characteristic). With the coverage on, the uncovered text of the
   * shown sheet follows below.
   */
  import { confidenceFieldLabel, kindLabel, m, reviewStateLabel } from "$lib/i18n";
  import type { ConfidenceField, FieldValue } from "$lib/ipc/bindings";
  import Pane from "$lib/pane/Pane.svelte";
  import PaneSection from "$lib/pane/PaneSection.svelte";
  import CommandButton from "$lib/shell/CommandButton.svelte";
  import { documentStore } from "$lib/stores/document.svelte";
  import { keyboard } from "$lib/stores/keyboard.svelte";
  import { projectStore } from "$lib/stores/project.svelte";
  import { reviewStore as appReview, type ReviewStore } from "$lib/stores/review.svelte";
  import { KINDS, fieldValue, type ColumnId } from "$lib/table/columns";
  import { fieldClass } from "$lib/ui/fields";
  import CoverageList from "./CoverageList.svelte";
  import { runReviewKey } from "./keys";
  import SourceCrop from "./SourceCrop.svelte";

  interface Props {
    store?: ReviewStore;
  }

  let { store = appReview }: Props = $props();

  const uid = $props.id();
  let element = $state<HTMLElement | null>(null);

  $effect(() => {
    const el = element;
    if (el === null) {
      return;
    }
    // The card shares the `review` focus scope with the queue: its keys act here too.
    return keyboard.register({ scope: "review", element: () => el });
  });

  const entry = $derived(store.active);

  /** The values of the entry as the project holds them. */
  const values = $derived.by(() => {
    const e = entry;
    if (e === null) {
      return null;
    }
    if (e.item.type === "proposal") {
      const id = e.item.id;
      return projectStore.project?.proposals.find((p) => p.id === id)?.proposal ?? null;
    }
    return projectStore.characteristicById.get(e.item.id) ?? null;
  });

  /** The sheet of the entry in the current revision, with its page for the crop. */
  const page = $derived.by(() => {
    const e = entry;
    const doc = documentStore.current;
    if (e?.sheet === null || e === null || e.region === null || doc === null) {
      return null;
    }
    const index = projectStore.sheets.findIndex((s) => s.id === e.sheet);
    const info = doc.sheets[index];
    if (index < 0 || info === undefined) {
      return null;
    }
    return {
      doc: doc.doc,
      page: index,
      size: { width: info.width ?? 0, height: info.height ?? 0 },
      region: e.region,
    };
  });

  /** The card's editors in order, with the confidence field that covers each. */
  const FIELDS: readonly { id: ColumnId; label: () => string; field: ConfidenceField }[] = [
    { id: "requirement_text", label: () => m.pane_text(), field: "requirement_text" },
    { id: "kind", label: () => m.col_kind(), field: "kind" },
    { id: "nominal", label: () => m.col_nominal(), field: "nominal" },
    { id: "upper_dev", label: () => m.col_upper_dev(), field: "tolerance" },
    { id: "lower_dev", label: () => m.col_lower_dev(), field: "tolerance" },
    { id: "fit", label: () => m.col_fit(), field: "fit" },
    { id: "quantity", label: () => m.col_quantity(), field: "quantity" },
  ];

  function text(id: ColumnId): string {
    const v = values;
    if (v === null) {
      return "";
    }
    switch (id) {
      case "requirement_text":
        return v.requirement_text;
      case "kind":
        return v.kind;
      case "nominal":
      case "upper_dev":
      case "lower_dev":
      case "fit":
        return v[id] ?? "";
      case "quantity":
        return String(v.quantity);
      default:
        return "";
    }
  }

  function unsure(field: ConfidenceField): boolean {
    return entry?.low_fields.includes(field) ?? false;
  }

  function fieldPercent(field: ConfidenceField): string | null {
    const value = entry?.confidence?.fields.find((f) => f.field === field)?.value;
    return value === undefined
      ? null
      : m.review_percent({ percent: String(Math.round(value / 10)) });
  }

  /** Sends one edited field; afterwards the field shows what the project holds (rule 5). */
  async function edit(input: HTMLInputElement | HTMLSelectElement, id: ColumnId) {
    if (input.value === text(id)) {
      return;
    }
    const value: FieldValue | null = fieldValue(id, input.value);
    if (value !== null) {
      await store.edit(value);
    }
    input.value = text(id);
  }

  // E moves the keyboard into the first field DimoMark is unsure of, else the text.
  let fields = $state<HTMLElement | null>(null);
  let handledEdit: number | null = null;
  $effect(() => {
    const request = store.editRequest;
    const first = handledEdit === null;
    if (request === handledEdit) {
      return;
    }
    handledEdit = request;
    if (first) {
      return; // A request from before the card was shown.
    }
    focusFirstField();
  });

  function focusFirstField() {
    const first =
      fields?.querySelector<HTMLElement>("[data-unsure='true']") ??
      fields?.querySelector<HTMLElement>("input, select");
    first?.focus();
    if (first instanceof HTMLInputElement) {
      first.select();
    }
  }

  function onKeyDown(event: KeyboardEvent) {
    const target = event.target;
    // Esc in a field goes back to the queue, where the keys decide again.
    if (
      event.key === "Escape" &&
      target instanceof HTMLElement &&
      target.closest("input, select") !== null
    ) {
      event.preventDefault();
      document.querySelector<HTMLElement>("[data-testid='review-list']")?.focus();
      return;
    }
    if (runReviewKey(event)) {
      event.preventDefault();
    }
  }

  const title = $derived.by(() => {
    const e = entry;
    if (e === null) {
      return m.review_card_title();
    }
    return e.item.type === "proposal"
      ? m.review_proposal_title()
      : m.review_characteristic_title({ number: e.number ?? "" });
  });

  const gridClass =
    "grid grid-cols-[minmax(5.5rem,auto)_minmax(0,1fr)] items-center gap-x-2 gap-y-1.5";
  const keyClass = "flex flex-wrap items-center gap-1 text-sm text-text-muted";
  const inputClass = fieldClass("w-full min-w-0 text-sm");
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div bind:this={element} class="contents" onkeydown={onKeyDown}>
  <Pane {title} label={m.review_card_label()} testid="review-card">
    {#if entry === null || values === null}
      <p class="m-0 px-3.5 py-3 text-sm text-text-muted" data-testid="review-card-empty">
        {m.review_card_empty()}
      </p>
    {:else}
      {@const e = entry}
      <PaneSection id="review.source" title={m.review_section_source()}>
        <div class="flex flex-col gap-2">
          {#if page !== null}
            <SourceCrop
              doc={page.doc}
              page={page.page}
              sheet={page.size}
              region={page.region}
              label={m.review_crop_label({ text: e.requirement_text })}
            />
          {:else}
            <p class="m-0 text-sm text-text-muted">{m.review_crop_none()}</p>
          {/if}
          <dl class="m-0 {gridClass}">
            <dt class={keyClass}>{m.field_status()}</dt>
            <dd class="m-0 text-sm" data-field="state" data-state={e.state}>
              {reviewStateLabel(e.state)}
            </dd>
            <dt class={keyClass}>{m.field_confidence()}</dt>
            <dd class="m-0 font-mono text-sm" data-field="confidence">
              {e.confidence === null
                ? m.review_confidence_none()
                : m.review_percent({ percent: String(Math.round(e.confidence.overall / 10)) })}
            </dd>
          </dl>
          {#if e.parse_error}
            <p class="m-0 text-xs text-warning" role="note">
              <span aria-hidden="true">⚠</span>
              {m.proposal_parse_error({
                position: String(e.parse_error.position + 1),
                expected: e.parse_error.expected,
              })}
            </p>
          {/if}
        </div>
      </PaneSection>

      <PaneSection id="review.fields" title={m.review_section_fields()}>
        {#key `${e.item.type}:${e.item.id}`}
          <div bind:this={fields} class={gridClass} data-testid="review-fields">
            {#each FIELDS as f (f.id)}
              {@const isUnsure = unsure(f.field)}
              {@const percent = fieldPercent(f.field)}
              <label class={keyClass} for="{uid}-{f.id}">
                {f.label()}
                {#if isUnsure}
                  <span
                    class="rounded-sm border border-warning px-1 text-xs text-text"
                    title={percent === null
                      ? m.review_unsure_field()
                      : m.review_unsure_field_percent({ percent })}
                  >
                    <span aria-hidden="true">⚠</span>
                    {m.review_unsure_mark()}
                  </span>
                {/if}
              </label>
              {#if f.id === "kind"}
                <select
                  id="{uid}-{f.id}"
                  class={inputClass}
                  class:unsure={isUnsure}
                  data-field={f.id}
                  data-unsure={isUnsure ? "true" : undefined}
                  value={text(f.id)}
                  onchange={(ev) => void edit(ev.currentTarget, f.id)}
                >
                  {#each KINDS as kind (kind)}
                    <option value={kind}>{kindLabel(kind)}</option>
                  {/each}
                </select>
              {:else}
                <input
                  id="{uid}-{f.id}"
                  type="text"
                  autocomplete="off"
                  spellcheck="false"
                  class="{inputClass} {f.id === 'requirement_text' ? '' : 'font-mono'}"
                  class:unsure={isUnsure}
                  data-field={f.id}
                  data-unsure={isUnsure ? "true" : undefined}
                  value={text(f.id)}
                  onchange={(ev) => void edit(ev.currentTarget, f.id)}
                />
              {/if}
            {/each}
          </div>
        {/key}
        {#if values.lower_limit !== null || values.upper_limit !== null}
          <p class="m-0 mt-2 font-mono text-sm" data-field="limits">
            {m.detail_limits()}: {values.lower_limit ?? "–"} … {values.upper_limit ?? "–"}
          </p>
        {/if}
        {#if e.low_fields.length > 0}
          <p class="m-0 mt-2 text-xs text-text-muted" data-field="unsure">
            {m.review_unsure({ fields: e.low_fields.map(confidenceFieldLabel).join(", ") })}
          </p>
        {/if}
      </PaneSection>

      <PaneSection id="review.tolerance" title={m.pane_section_tolerance()}>
        <p
          class="m-0 rounded-lg bg-bg px-2.5 py-2 text-sm leading-normal whitespace-pre-line"
          data-field="explanation"
          aria-live="polite"
        >
          {store.explanation ?? m.detail_no_rule()}
        </p>
      </PaneSection>

      <PaneSection id="review.decide" title={m.review_section_decide()}>
        <div class="flex flex-wrap gap-1" data-testid="review-actions">
          <CommandButton id="review_accept" />
          <CommandButton id="review_reject" />
          <CommandButton id="review_verify" />
          <CommandButton id="review_ignore" />
        </div>
      </PaneSection>
    {/if}

    {#if store.coverageOn}
      <CoverageList {store} />
    {/if}
  </Pane>
</div>

<style>
  .unsure {
    border-color: var(--color-warning);
    box-shadow: inset 3px 0 0 var(--color-warning);
  }
</style>
