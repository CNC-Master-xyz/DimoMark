<script lang="ts">
  /**
   * The review queue under the drawing (A.10, FR-REV-02): proposals and characteristics that
   * are not reviewed yet, in the order Rust sorts them, lowest confidence first. Filters for
   * sheet and state, the counts of each state, and a virtualized list (frontend.md: never all
   * rows), so 500 entries scroll as fast as 5. Picking an entry shows its source on the drawing.
   */
  import EmptyState from "$lib/components/EmptyState.svelte";
  import { confidenceFieldLabel, kindLabel, m, reviewStateLabel, tabLabel } from "$lib/i18n";
  import { icons } from "$lib/icons";
  import type { CharacteristicStatus, ReviewEntry } from "$lib/ipc/bindings";
  import { keyboard } from "$lib/stores/keyboard.svelte";
  import { projectStore } from "$lib/stores/project.svelte";
  import {
    STATE_FILTERS,
    itemKey,
    reviewStore as appReview,
    type ReviewStore,
  } from "$lib/stores/review.svelte";
  import { RowVirtualizer } from "$lib/table/virtual.svelte";
  import { fieldClass } from "$lib/ui/fields";
  import { runReviewKey } from "./keys";

  interface Props {
    store?: ReviewStore;
    /** Height of the panel in CSS px. */
    height?: number;
  }

  let { store = appReview, height = 240 }: Props = $props();

  const ROW_HEIGHT = 36;
  const OVERSCAN = 8;
  const uid = $props.id();

  const virtualizer = new RowVirtualizer({
    rowHeight: ROW_HEIGHT,
    overscan: OVERSCAN,
    headerHeight: 0,
  });
  let list = $state<HTMLElement | null>(null);

  $effect(() => {
    const element = list;
    if (element === null) {
      return;
    }
    const detach = virtualizer.attach(element);
    // The queue is the `review` focus scope: its keys are handled here (FR-REV-04).
    const unregister = keyboard.register({ scope: "review", element: () => element });
    return () => {
      detach();
      unregister();
    };
  });

  $effect.pre(() => {
    virtualizer.setCount(store.entries.length);
  });

  // The active entry stays in view, also when the keys move it.
  $effect(() => {
    const index = store.activeIndex;
    if (index >= 0) {
      virtualizer.scrollToIndex(index);
    }
  });

  const counts = $derived(store.queue?.counts ?? null);
  const total = $derived(store.queue?.total ?? null);
  const nothingAtAll = $derived(
    total !== null && total.proposed + total.accepted + total.verified + total.rejected === 0,
  );
  const allReviewed = $derived(
    total !== null && !nothingAtAll && total.proposed + total.accepted === 0,
  );

  function stateFilterLabel(state: (typeof STATE_FILTERS)[number]): string {
    switch (state) {
      case "open":
        return m.review_state_open();
      case "all":
        return m.review_state_all();
      default:
        return reviewStateLabel(state);
    }
  }

  /** A shape per state, so the state does not rest on color alone. */
  const STATE_MARK: Record<CharacteristicStatus, string> = {
    proposed: "◇",
    accepted: "○",
    verified: "✓",
    rejected: "✕",
  };

  function percent(entry: ReviewEntry): string {
    const c = entry.confidence;
    return c === null ? "–" : m.review_percent({ percent: String(Math.round(c.overall / 10)) });
  }

  function onKeyDown(event: KeyboardEvent) {
    if (runReviewKey(event)) {
      event.preventDefault();
    }
  }

  const rowId = (index: number) => `${uid}-row-${String(index)}`;

  /** Rows keep their element while their entry stays, also when entries before it go. */
  function rowKey(index: number, fallback: string | number | bigint): string {
    const e = store.entries[index];
    return e === undefined ? String(fallback) : itemKey(e.item);
  }
</script>

<section
  class="flex shrink-0 flex-col border-t border-border bg-surface text-text"
  style:height="{height}px"
  aria-labelledby="{uid}-title"
  data-testid="review-queue"
>
  <header class="flex flex-wrap items-center gap-x-4 gap-y-1 border-b border-border px-3 py-1.5">
    <h2 id="{uid}-title" class="m-0 font-heading text-sm font-semibold">
      {m.review_queue_title()}
    </h2>
    {#if counts}
      <p class="m-0 text-xs text-text-muted" data-testid="review-counts" aria-live="polite">
        {m.review_counts({
          proposed: String(counts.proposed),
          accepted: String(counts.accepted),
          verified: String(counts.verified),
          rejected: String(counts.rejected),
        })}
      </p>
    {/if}
    <div class="ml-auto flex items-center gap-3">
      <label class="flex items-center gap-1.5 text-xs text-text-muted">
        {m.review_filter_sheet()}
        <select
          class={fieldClass("min-h-7 text-sm")}
          data-field="review-sheet"
          value={store.sheet ?? ""}
          onchange={(e) => {
            const value = e.currentTarget.value;
            store.setSheet(value === "" ? null : value);
          }}
        >
          <option value="">{m.review_filter_all_sheets()}</option>
          {#each projectStore.sheets as sheet, i (sheet.id)}
            <option value={sheet.id}>{m.status_sheet({ number: String(i + 1) })}</option>
          {/each}
        </select>
      </label>
      <label class="flex items-center gap-1.5 text-xs text-text-muted">
        {m.review_filter_state()}
        <select
          class={fieldClass("min-h-7 text-sm")}
          data-field="review-state"
          value={store.state}
          onchange={(e) => {
            const value = STATE_FILTERS.find((s) => s === e.currentTarget.value);
            if (value !== undefined) {
              store.setState(value);
            }
          }}
        >
          {#each STATE_FILTERS as state (state)}
            <option value={state}>{stateFilterLabel(state)}</option>
          {/each}
        </select>
      </label>
    </div>
  </header>

  {#if store.queue !== null && store.entries.length === 0}
    <div class="min-h-0 flex-1 overflow-auto" data-testid="review-empty">
      {#if nothingAtAll}
        <EmptyState
          size="inline"
          icon={icons.review}
          title={m.review_empty_title()}
          text={m.review_empty_text()}
          actions={[{ tab: "home", label: tabLabel("home") }]}
        />
      {:else if allReviewed && store.state === "open" && store.sheet === null}
        <EmptyState
          size="inline"
          icon={icons.reviewVerify}
          title={m.review_done_title()}
          text={m.review_done_text()}
          actions={[{ tab: "report", label: tabLabel("report") }]}
        />
      {:else}
        <div class="flex flex-col items-start gap-2 p-3">
          <p class="m-0 text-sm text-text-muted">{m.review_filtered_empty()}</p>
          <button
            type="button"
            class="min-h-8 rounded-md border border-border-strong px-3 text-sm hover:bg-hover"
            data-action="review-show-all"
            onclick={() => {
              store.setSheet(null);
              store.setState("all");
            }}
          >
            {m.review_show_all()}
          </button>
        </div>
      {/if}
    </div>
  {/if}

  <!-- The list is one focus stop; the active entry is announced through
       aria-activedescendant, keys move it (FR-REV-04). -->
  <div
    bind:this={list}
    class="relative min-h-0 flex-1 overflow-auto focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-accent"
    style:display={store.entries.length === 0 ? "none" : null}
    role="listbox"
    tabindex="0"
    aria-labelledby="{uid}-title"
    aria-activedescendant={store.activeIndex >= 0 ? rowId(store.activeIndex) : undefined}
    data-testid="review-list"
    onkeydown={onKeyDown}
  >
    <div class="relative" style:height="{virtualizer.totalSize}px">
      {#each virtualizer.items as item (rowKey(item.index, item.key))}
        {@const entry = store.entries[item.index]}
        {#if entry}
          {@const active = item.index === store.activeIndex}
          <div
            id={rowId(item.index)}
            class="row absolute right-0 left-0 flex cursor-default items-center gap-3 border-b border-border px-3 text-sm"
            class:active
            role="option"
            tabindex="-1"
            aria-selected={active}
            data-row={item.index}
            data-item={itemKey(entry.item)}
            data-state={entry.state}
            style:height="{ROW_HEIGHT}px"
            style:transform="translateY({virtualizer.rowTop(item)}px)"
            onpointerdown={() => {
              store.select(item.index);
            }}
          >
            <span
              class="w-12 shrink-0 text-right font-mono tabular-nums"
              class:text-warning={entry.low_fields.length > 0}
              title={m.field_confidence()}
              data-field="confidence"
            >
              {#if entry.low_fields.length > 0}<span aria-hidden="true">⚠ </span>{/if}{percent(
                entry,
              )}
            </span>
            <span class="flex w-28 shrink-0 items-center gap-1" data-field="state">
              <span aria-hidden="true" class="w-3 text-center">{STATE_MARK[entry.state]}</span>
              {reviewStateLabel(entry.state)}
            </span>
            <span class="w-10 shrink-0 font-mono tabular-nums" data-field="number">
              {entry.number ?? ""}
            </span>
            <span class="w-28 shrink-0 truncate" data-field="kind">{kindLabel(entry.kind)}</span>
            <span class="min-w-0 flex-1 truncate font-mono" data-field="text">
              {entry.requirement_text}
            </span>
            {#if entry.low_fields.length > 0}
              <span class="max-w-60 shrink-0 truncate text-xs text-text-muted" data-field="unsure">
                {m.review_unsure({ fields: entry.low_fields.map(confidenceFieldLabel).join(", ") })}
              </span>
            {/if}
          </div>
        {/if}
      {/each}
    </div>
  </div>
</section>

<style>
  .row:hover {
    background: var(--color-hover);
  }
  .row.active {
    background: var(--color-accent-soft);
    box-shadow: inset 3px 0 0 var(--color-accent);
  }
</style>
