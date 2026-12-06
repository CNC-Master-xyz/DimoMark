<script lang="ts">
  /**
   * The revision comparison (A.20, FR-RVC-02, FR-RVC-03): the old revision laid over the
   * current one with the alignment Rust found, each in its own tint (old ink in one color, new
   * ink in another, ink on both stays dark), a slider from "new only" to "both", the changed
   * regions outlined, removed balloons struck through on the old sheet, and the walk-through
   * list of what is left to look at. Covers the drawing area while open; its own view, so the
   * zoom of the drawing stays.
   */
  import SheetCanvas, { type TileSource } from "$lib/components/SheetCanvas.svelte";
  import { m } from "$lib/i18n";
  import type { Command } from "$lib/ipc/bindings";
  import { balloonTools } from "$lib/stores/balloon-tools.svelte";
  import { documentStore } from "$lib/stores/document.svelte";
  import { projectStore } from "$lib/stores/project.svelte";
  import { revisionStore } from "$lib/stores/revisions.svelte";
  import { selection } from "$lib/stores/selection.svelte";
  import { ViewportStore } from "$lib/stores/viewport.svelte";
  import { buttonClass } from "$lib/ui/fields";
  import {
    centerOn,
    matrix,
    sheetToScreen,
    viewRotation,
    type ViewTransform,
  } from "$lib/viewport/view-math";
  import { alignedView, boxBounds, oldToNew } from "./compare";
  import { revisionItems, type RevisionItem } from "./items";
  import RevisionList from "./RevisionList.svelte";

  const comparison = $derived(revisionStore.comparison);
  const project = $derived(projectStore.project);
  const sheets = $derived(projectStore.sheets);
  const index = $derived(documentStore.sheet);
  const sheet = $derived(sheets[index]);
  const pair = $derived(comparison?.pairs[index] ?? null);
  const items = $derived(project ? revisionItems(project) : []);
  const oldRevision = $derived(
    project?.revisions.find((r) => r.id === comparison?.old_revision) ?? null,
  );

  const newView = new ViewportStore();
  const oldView = new ViewportStore();

  /** Share of the old revision in the overlay, 0 (new only) to 100 (both at full strength). */
  let oldShare = $state(100);
  let selected = $state<string | null>(null);
  let busy = $state(false);

  const newSource = $derived.by((): TileSource | null => {
    const info = documentStore.current?.sheets[index];
    const doc = documentStore.current?.doc;
    return info && doc
      ? { doc, page: index, size: { width: info.width ?? 0, height: info.height ?? 0 } }
      : null;
  });
  const oldSource = $derived.by((): TileSource | null => {
    const at = pair?.old_index;
    const info = at === null || at === undefined ? undefined : comparison?.old_drawing.sheets[at];
    return info && comparison && at !== null && at !== undefined
      ? {
          doc: comparison.old_drawing.doc,
          page: at,
          size: { width: info.width ?? 0, height: info.height ?? 0 },
        }
      : null;
  });
  const rotation = $derived(sheet?.rotation ?? "deg0");

  // The old sheet follows the view of the new one through the alignment.
  $effect(() => {
    oldView.view = alignedView(newView.view, pair?.alignment);
  });

  // The comparison ends when the revision it shows is no longer current (undo, a switch).
  $effect(() => {
    const current = project?.current_revision;
    if (comparison && current !== undefined && current !== comparison.new_revision) {
      void revisionStore.closeComparison();
    }
  });

  /** Removed characteristics with a balloon on the old sheet of this pair. */
  const removedBalloons = $derived.by(() => {
    const oldSheet = pair?.old_sheet;
    if (!project || !oldSheet) {
      return [];
    }
    return projectStore.balloonsOnSheet(oldSheet).flatMap((b) => {
      const c = projectStore.characteristicById.get(b.characteristic);
      return c?.revision_state === "removed" ? [{ balloon: b, number: c.number }] : [];
    });
  });

  const selectedItem = $derived(items.find((i) => i.key === selected) ?? null);

  // Keeps a selection while items go away: the next item at the same place.
  let lastIndex = 0;
  $effect(() => {
    const at = items.findIndex((i) => i.key === selected);
    if (at >= 0) {
      lastIndex = at;
    } else if (items.length > 0) {
      const next = items[Math.min(lastIndex, items.length - 1)];
      if (next) {
        selected = next.key;
      }
    } else {
      selected = null;
    }
  });

  /** Shows the sheet of `item` and centers its region. */
  function select(item: RevisionItem): void {
    selected = item.key;
    if (item.region === null || item.sheet === null) {
      return;
    }
    const removed = item.kind === "removed";
    let at = sheets.findIndex((s) => s.id === item.sheet);
    if (removed) {
      at = comparison?.pairs.findIndex((p) => p.old_sheet === item.sheet) ?? -1;
    }
    if (at < 0) {
      return;
    }
    documentStore.setSheet(at);
    const b = boxBounds(item.region);
    let center = { x: b.x + b.width / 2, y: b.y + b.height / 2 };
    if (removed) {
      center = oldToNew(center, comparison?.pairs[at]?.alignment);
    }
    newView.set(
      centerOn(
        center,
        Math.max(newView.view.scale, 1),
        newView.size,
        viewRotation(sheets[at]?.rotation ?? "deg0"),
      ),
    );
  }

  function run(command: Command): Promise<unknown> {
    return projectStore.execute(command);
  }

  async function act(item: RevisionItem, action: 0 | 1): Promise<void> {
    busy = true;
    try {
      switch (item.kind) {
        case "changed":
          await revisionStore.resolve(item.id, action === 0);
          break;
        case "new":
          await run(
            action === 0
              ? { type: "accept_pending", ids: [item.id], insert_after: null }
              : { type: "set_proposals_rejected", ids: [item.id], rejected: true },
          );
          break;
        case "check":
          await run({ type: "set_status", ids: [item.id], status: "accepted" });
          break;
        case "removed":
          if (action === 1) {
            selection.select([item.id], item.id);
            await balloonTools.deleteSelection();
          } else {
            const at = items.findIndex((i) => i.key === item.key);
            const next = items[at + 1];
            if (next) {
              select(next);
            }
          }
          break;
      }
    } finally {
      busy = false;
    }
  }

  function regionStyle(view: ViewTransform): string {
    return `transform: ${matrix(view)}; transform-origin: 0 0;`;
  }
</script>

{#if comparison}
  <section
    class="absolute inset-0 z-30 flex bg-bg"
    aria-label={m.revision_compare_title()}
    data-testid="revision-compare"
  >
    <div class="flex min-w-0 flex-1 flex-col">
      <div class="flex flex-wrap items-center gap-3 border-b border-border bg-surface px-3 py-2">
        <h2 class="font-heading text-sm font-semibold">
          {m.revision_compare_with({
            label: oldRevision?.label || oldRevision?.file_name || m.info_none(),
          })}
        </h2>
        <span class="flex items-center gap-1 text-xs">
          <span class="swatch" style:background="var(--dimo-revision-old)" aria-hidden="true"
          ></span>
          {m.revision_old()}
          <span class="swatch ml-2" style:background="var(--dimo-revision-new)" aria-hidden="true"
          ></span>
          {m.revision_new()}
          <span class="swatch changed ml-2" aria-hidden="true"></span>
          {m.revision_changed_region()}
        </span>
        <label class="flex items-center gap-2 text-xs">
          {m.revision_overlay()}
          <input
            type="range"
            min="0"
            max="100"
            step="5"
            bind:value={oldShare}
            aria-valuetext={m.revision_overlay_value({ percent: String(oldShare) })}
            data-testid="revision-slider"
          />
        </label>
        <button
          type="button"
          class="min-h-8 rounded-md border border-border px-2 text-xs hover:bg-hover"
          aria-pressed={oldShare > 0}
          onclick={() => {
            oldShare = oldShare > 0 ? 0 : 100;
          }}>{oldShare > 0 ? m.revision_hide_old() : m.revision_show_old()}</button
        >
        {#if sheets.length > 1}
          <span class="flex items-center gap-1 text-xs">
            <button
              type="button"
              class="min-h-8 rounded-md border border-border px-2 hover:bg-hover"
              disabled={index <= 0}
              aria-label={m.revision_previous_sheet()}
              onclick={() => {
                documentStore.previousSheet();
              }}>‹</button
            >
            {m.revision_sheet({ number: String(index + 1) })}
            <button
              type="button"
              class="min-h-8 rounded-md border border-border px-2 hover:bg-hover"
              disabled={index >= sheets.length - 1}
              aria-label={m.revision_next_sheet()}
              onclick={() => {
                documentStore.nextSheet();
              }}>›</button
            >
          </span>
        {/if}
        <button
          type="button"
          class="{buttonClass.secondary} ml-auto"
          data-action="close-compare"
          onclick={() => void revisionStore.closeComparison()}>{m.close()}</button
        >
      </div>
      {#if pair?.old_index === null}
        <p class="border-b border-border bg-surface px-3 py-1 text-xs text-text-muted">
          {m.revision_pair_unpaired()}
        </p>
      {/if}
      <div class="relative flex min-h-0 flex-1">
        <div class="layer new">
          <SheetCanvas
            store={newView}
            source={newSource}
            {rotation}
            label={m.revision_compare_title()}
          >
            {#snippet overlay(view)}
              {@const size = newSource?.size}
              {#if size}
                <svg
                  class="pointer-events-none absolute top-0 left-0 overflow-visible"
                  width={size.width}
                  height={size.height}
                  style={regionStyle(view)}
                  aria-hidden="true"
                >
                  {#each pair?.changed_regions ?? [] as r, i (i)}
                    <rect
                      class="changed"
                      x={r.origin.x ?? 0}
                      y={r.origin.y ?? 0}
                      width={r.size.width ?? 0}
                      height={r.size.height ?? 0}
                      vector-effect="non-scaling-stroke"
                    />
                  {/each}
                  {#if selectedItem?.region && selectedItem.kind !== "removed" && selectedItem.sheet === sheet?.id}
                    {@const b = boxBounds(selectedItem.region)}
                    <rect
                      class="focus"
                      x={b.x - 3}
                      y={b.y - 3}
                      width={b.width + 6}
                      height={b.height + 6}
                      vector-effect="non-scaling-stroke"
                    />
                  {/if}
                </svg>
              {/if}
            {/snippet}
          </SheetCanvas>
        </div>
        {#if oldSource}
          <div class="layer old" style:opacity={oldShare / 100} data-testid="revision-old-layer">
            <SheetCanvas
              store={oldView}
              source={oldSource}
              {rotation}
              label={m.revision_old()}
              onFirstShow={() => true}
            >
              {#snippet overlay(view)}
                {#each removedBalloons as { balloon, number } (balloon.id)}
                  {@const p = sheetToScreen(view, {
                    x: balloon.position.x ?? 0,
                    y: balloon.position.y ?? 0,
                  })}
                  <span
                    class="removed absolute"
                    style:left="{p.x}px"
                    style:top="{p.y}px"
                    data-removed={number}>{number}</span
                  >
                {/each}
              {/snippet}
            </SheetCanvas>
          </div>
        {/if}
      </div>
    </div>
    <aside class="flex w-80 shrink-0 flex-col border-l border-border bg-surface">
      <h3 class="px-3 pt-3 text-sm font-semibold">{m.revision_list_title()}</h3>
      <RevisionList
        {items}
        {selected}
        {busy}
        onSelect={select}
        onAction={(item, action) => void act(item, action)}
      />
    </aside>
  </section>
{/if}

<style>
  .layer {
    position: absolute;
    inset: 0;
    display: flex;
  }
  /* Ink in the color of its revision: black lines take the tint, the white sheet stays white. */
  .layer::after {
    content: "";
    position: absolute;
    inset: 0;
    pointer-events: none;
    mix-blend-mode: screen;
  }
  .layer.new::after {
    background: var(--dimo-revision-new);
  }
  .layer.old {
    /* Laid over the new revision: ink on both stays dark, ink on one shows its color. */
    mix-blend-mode: multiply;
    pointer-events: none;
  }
  .layer.old::after {
    background: var(--dimo-revision-old);
  }
  .swatch {
    display: inline-block;
    width: 0.75rem;
    height: 0.75rem;
    border-radius: 2px;
  }
  .swatch.changed {
    border: 2px solid var(--dimo-revision-changed);
  }
  rect.changed {
    fill: none;
    stroke: var(--dimo-revision-changed);
    stroke-width: 2;
    stroke-dasharray: 6 3;
  }
  rect.focus {
    fill: none;
    stroke: var(--dimo-balloon-selected);
    stroke-width: 3;
  }
  .removed {
    transform: translate(-50%, -50%);
    min-width: 1.6rem;
    padding: 0 0.25rem;
    border: 2px solid var(--dimo-revision-old);
    border-radius: 999px;
    background: #ffffff;
    color: var(--dimo-revision-old);
    font-weight: 600;
    font-size: 0.75rem;
    text-align: center;
    text-decoration: line-through;
    text-decoration-thickness: 2px;
  }
</style>
