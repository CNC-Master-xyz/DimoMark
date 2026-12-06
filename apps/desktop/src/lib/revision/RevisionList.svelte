<script lang="ts">
  /**
   * The walk-through list of a revision comparison (A.20, FR-RVC-03): what is left to look at,
   * one item at a time. Up and down move, Enter takes the first action of the item (accept the
   * new reading, accept the new dimension, mark checked, keep), Backspace or Delete the second
   * (keep the old values, reject, delete). The keys act only while the list has the focus.
   */
  import { m } from "$lib/i18n";
  import { actionLabels, type RevisionItem } from "./items";

  interface Props {
    items: readonly RevisionItem[];
    /** Key of the selected item. */
    selected: string | null;
    onSelect: (item: RevisionItem) => void;
    /** Runs action 0 (Enter) or 1 (Backspace, Delete) of `item`. */
    onAction: (item: RevisionItem, action: 0 | 1) => void;
    /** True while an action runs. */
    busy?: boolean;
  }

  let { items, selected, onSelect, onAction, busy = false }: Props = $props();

  function kindLabel(item: RevisionItem): string {
    switch (item.kind) {
      case "changed":
        return m.revision_kind_changed();
      case "new":
        return m.revision_kind_new();
      case "check":
        return m.revision_kind_check();
      case "removed":
        return m.revision_kind_removed();
    }
  }

  const MARKS: Record<RevisionItem["kind"], string> = {
    changed: "◆",
    new: "+",
    check: "?",
    removed: "✕",
  };

  const index = $derived(items.findIndex((i) => i.key === selected));

  function move(step: number): void {
    if (items.length === 0) {
      return;
    }
    const next = Math.max(0, Math.min(items.length - 1, (index < 0 ? -step : index) + step));
    const item = items[next];
    if (item) {
      onSelect(item);
      document.getElementById(`revision-item-${item.key}`)?.scrollIntoView({ block: "nearest" });
    }
  }

  function onKeyDown(event: KeyboardEvent): void {
    if (event.metaKey || event.ctrlKey || event.altKey) {
      return;
    }
    const item = items[index];
    switch (event.key) {
      case "ArrowDown":
        event.preventDefault();
        move(1);
        break;
      case "ArrowUp":
        event.preventDefault();
        move(-1);
        break;
      case "Enter":
        if (item && !busy) {
          event.preventDefault();
          onAction(item, 0);
        }
        break;
      case "Backspace":
      case "Delete":
        if (item && !busy && actionLabels(item)[1] !== null) {
          event.preventDefault();
          onAction(item, 1);
        }
        break;
    }
  }
</script>

<div class="flex min-h-0 flex-1 flex-col">
  {#if items.length === 0}
    <p class="p-3 text-sm text-text-muted" data-testid="revision-list-done">
      <span aria-hidden="true">✓</span>
      {m.revision_list_done()}
    </p>
  {:else}
    <p class="px-3 pt-2 text-xs text-text-muted">{m.revision_list_keys()}</p>
    <!-- A listbox with its own keys (Enter, Backspace), handled here while it has the focus. -->
    <ul
      class="min-h-0 flex-1 overflow-auto p-2 outline-none"
      role="listbox"
      tabindex="0"
      aria-label={m.revision_list_label()}
      aria-activedescendant={index >= 0 ? `revision-item-${items[index]?.key}` : undefined}
      onkeydown={onKeyDown}
      data-testid="revision-list"
    >
      {#each items as item (item.key)}
        {@const isSelected = item.key === selected}
        {@const [first, second] = actionLabels(item)}
        <!-- svelte-ignore a11y_click_events_have_key_events -->
        <li
          id="revision-item-{item.key}"
          role="option"
          aria-selected={isSelected}
          class="mb-1 flex flex-col gap-1 rounded-md border px-2 py-1.5 text-sm"
          class:border-accent={isSelected}
          class:bg-accent-soft={isSelected}
          class:border-border={!isSelected}
          data-kind={item.kind}
          onclick={() => {
            onSelect(item);
          }}
        >
          <span class="flex items-center gap-2">
            <span class="mark font-mono" data-kind={item.kind} aria-hidden="true"
              >{MARKS[item.kind]}</span
            >
            <span class="text-xs text-text-muted">{kindLabel(item)}</span>
            {#if item.kind !== "new"}
              <strong class="ml-auto font-mono">{item.number}</strong>
            {/if}
          </span>
          {#if item.kind === "changed"}
            <span class="flex flex-col text-xs">
              <span><span class="text-text-muted">{m.revision_old()}</span> {item.oldText}</span>
              <span
                ><span class="text-text-muted">{m.revision_new()}</span>
                {item.newText ?? m.info_none()}</span
              >
            </span>
          {:else}
            <span class="truncate text-xs">{item.text}</span>
          {/if}
          {#if isSelected}
            <span class="flex flex-wrap gap-1">
              <button
                type="button"
                class="min-h-7 rounded-md bg-accent-strong px-2 text-xs text-accent-ink"
                data-action="first"
                disabled={busy}
                onclick={(e) => {
                  e.stopPropagation();
                  onAction(item, 0);
                }}>{first}</button
              >
              {#if second !== null}
                <button
                  type="button"
                  class="min-h-7 rounded-md border border-border px-2 text-xs hover:bg-hover"
                  data-action="second"
                  disabled={busy}
                  onclick={(e) => {
                    e.stopPropagation();
                    onAction(item, 1);
                  }}>{second}</button
                >
              {/if}
            </span>
          {/if}
        </li>
      {/each}
    </ul>
  {/if}
</div>

<style>
  .mark[data-kind="changed"] {
    color: var(--dimo-accent-strong);
  }
  .mark[data-kind="new"] {
    color: var(--dimo-success);
  }
  .mark[data-kind="removed"] {
    color: var(--dimo-danger);
  }
  .mark[data-kind="check"] {
    color: var(--dimo-warning);
  }
</style>
