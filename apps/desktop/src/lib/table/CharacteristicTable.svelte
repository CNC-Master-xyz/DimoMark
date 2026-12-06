<script lang="ts">
  import EmptyState from "$lib/components/EmptyState.svelte";
  import {
    columnSizingFeature,
    createColumnHelper,
    createTable,
    tableFeatures,
  } from "@tanstack/svelte-table";
  import { untrack } from "svelte";
  import ToleranceBadges from "$lib/components/ToleranceBadges.svelte";
  import { m } from "$lib/i18n";
  import type { CharId, Characteristic, Command, CommandError } from "$lib/ipc/bindings";
  import { isMacPlatform, matchShortcut } from "$lib/shortcuts";
  import { keyboard } from "$lib/stores/keyboard.svelte";
  import { numberingStore } from "$lib/stores/numbering.svelte";
  import { projectStore, type ProjectStore } from "$lib/stores/project.svelte";
  import { selection, type SelectionStore } from "$lib/stores/selection.svelte";
  import CellEditor, { type EditMove } from "./CellEditor.svelte";
  import ChoiceEditor from "./ChoiceEditor.svelte";
  import {
    COLUMNS,
    REQUIREMENT_COLUMN,
    type EditorKind,
    choiceOptions,
    displayText,
    fieldValue,
    isEditable,
    rawText,
  } from "./columns";
  import { isNumberingLocked, lockExplanation, refusalDetail } from "./refusal";
  import { moveStep, moveToGap } from "./reorder";
  import {
    STATE_FILTERS,
    filterLabel,
    passesFilter,
    revisionStateLabel,
    stateMarker,
  } from "$lib/revision/items";
  import { revisionStore } from "$lib/stores/revisions.svelte";
  import { RowVirtualizer } from "./virtual.svelte";

  interface Props {
    /** The project shown; the app's project store unless a test passes its own. */
    project?: ProjectStore;
    /** The shared selection; the app's selection unless a test passes its own. */
    selected?: SelectionStore;
  }

  let { project = projectStore, selected = selection }: Props = $props();

  /** Row and header height in CSS px. One fixed height keeps virtualization exact. */
  const ROW_HEIGHT = 28;
  const HEADER_HEIGHT = 28;
  /** Rows rendered above and below the visible ones. */
  const OVERSCAN = 8;
  /** Distance from the top or bottom edge where a drag scrolls the list. */
  const AUTO_SCROLL_EDGE = 24;

  // TanStack Table holds the column model and the row model (placement order, D-21). There is
  // no sorting: the order of the table is the numbering order. After a revision import the rows
  // can be filtered by revision state (A.20); the filter only hides rows.
  const features = tableFeatures({ columnSizingFeature });
  const helper = createColumnHelper<typeof features, Characteristic>();
  const columns = COLUMNS.map((spec) =>
    helper.accessor((c: Characteristic): unknown => rawText(c, spec.id), {
      id: spec.id,
      size: spec.size,
    }),
  );
  const table = createTable({
    features,
    columns,
    get data() {
      const filter = revisionStore.tableFilter;
      const all = project.characteristics as Characteristic[];
      return filter === "all" ? all : all.filter((c) => passesFilter(c, filter));
    },
    getRowId: (c: Characteristic) => c.id,
  });

  const rows = $derived(table.getRowModel().rows);
  const order = $derived(rows.map((r) => r.id));
  const indexById = $derived(new Map(order.map((id, i) => [id, i])));
  const totalWidth = $derived(table.getTotalSize());
  const columnLeft = $derived(
    COLUMNS.map((_, i) => COLUMNS.slice(0, i).reduce((sum, c) => sum + c.size, 0)),
  );
  const lock = $derived(project.project?.numbering.lock ?? null);

  const virtualizer = new RowVirtualizer({
    rowHeight: ROW_HEIGHT,
    overscan: OVERSCAN,
    headerHeight: HEADER_HEIGHT,
  });

  let grid = $state<HTMLElement | null>(null);
  let body = $state<HTMLElement | null>(null);

  $effect(() => {
    const element = grid;
    if (element === null) {
      return;
    }
    // Development builds: the scroll check of the dev tools scrolls this element (T1.7).
    if (import.meta.env.DEV) {
      void import("$lib/dev/dev-tools.svelte").then(({ devTools }) => {
        devTools.tableScroller = element;
      });
    }
    const detach = virtualizer.attach(element);
    // Its keys are the `table` scope: while it has the focus the window runs only app keys.
    const unregister = keyboard.register({ scope: "table", element: () => element });
    return () => {
      detach();
      unregister();
      if (import.meta.env.DEV) {
        void import("$lib/dev/dev-tools.svelte").then(({ devTools }) => {
          if (devTools.tableScroller === element) {
            devTools.tableScroller = null;
          }
        });
      }
    };
  });

  $effect.pre(() => {
    virtualizer.setCount(rows.length);
  });

  /** The cell keyboard input goes to, by characteristic ID and column index. */
  let active = $state<{ id: CharId; col: number } | null>(null);
  /** Start of a Shift range selection. */
  let anchor: CharId | null = null;
  /** `seq` of the last focus request the table answered or raised itself. */
  let handledFocus = 0;

  /** The cell being edited. `error`: Rust refused the last attempt. */
  let editing = $state<{
    id: CharId;
    col: number;
    text: string;
    selectAll: boolean;
    pending: boolean;
    error: boolean;
  } | null>(null);

  /** Line under the header: why the last change was refused or why moving is not possible. */
  let notice = $state<string | null>(null);

  /** A running row drag. `gap`: where the rows would go (0 = before the first row). */
  let drag = $state<{ pointer: number; moving: ReadonlySet<CharId>; gap: number | null } | null>(
    null,
  );
  let dragY = 0;
  let autoScroll = 0;

  const activeRow = $derived(active === null ? -1 : (indexById.get(active.id) ?? -1));

  function cellId(id: CharId, col: number): string {
    return `ct-${id}-${COLUMNS[col]?.id ?? ""}`;
  }

  const activeDescendant = $derived.by(() => {
    if (active === null || activeRow < 0) {
      return undefined;
    }
    const shown = virtualizer.items.some((item) => item.index === activeRow);
    return shown ? cellId(active.id, active.col) : undefined;
  });

  function focusGrid() {
    grid?.focus({ preventScroll: true });
  }

  /** Scrolls row `index` and column `col` into view. */
  function reveal(index: number, col: number) {
    virtualizer.scrollToIndex(index);
    const element = grid;
    const left = columnLeft[col];
    const width = COLUMNS[col]?.size ?? 0;
    if (element === null || left === undefined) {
      return;
    }
    if (left < element.scrollLeft) {
      element.scrollLeft = left;
    } else if (left + width > element.scrollLeft + element.clientWidth) {
      element.scrollLeft = left + width - element.clientWidth;
    }
  }

  function setActive(index: number, col: number) {
    const id = order[index];
    if (id === undefined) {
      return;
    }
    active = { id, col: Math.max(0, Math.min(COLUMNS.length - 1, col)) };
    reveal(index, active.col);
  }

  /**
   * The selection as the table last set it (a copy), or `null`. The effect that follows
   * selections made elsewhere skips a change that equals it, so the table's own clicks and keys
   * (for example deselecting the active row with Ctrl+click) do not move the active cell or the
   * scroll position.
   */
  let ownSelection: ReadonlySet<CharId> | null = null;

  /**
   * Changes the shared selection on behalf of the table (see {@link ownSelection}). `replace`
   * selects `ids` with `primary` (default: the last one) as primary; `toggle` adds or removes
   * each ID.
   */
  function choose(ids: Iterable<CharId>, mode: "replace" | "toggle", primary?: CharId | null) {
    if (mode === "toggle") {
      for (const id of ids) {
        selected.toggle(id);
      }
    } else {
      selected.select(ids, primary);
    }
    ownSelection = selected.ids;
  }

  function sameIds(a: ReadonlySet<CharId>, b: ReadonlySet<CharId>): boolean {
    return a.size === b.size && [...a].every((id) => b.has(id));
  }

  /** Selects the rows from the anchor to `index`. */
  function selectRange(index: number) {
    const from = anchor === null ? index : (indexById.get(anchor) ?? index);
    const [a, b] = from <= index ? [from, index] : [index, from];
    choose(order.slice(a, b + 1), "replace", order[index] ?? null);
  }

  /** Moves the active row to `index`, selecting it or extending the selection. */
  function goToRow(index: number, extend: boolean) {
    const target = Math.max(0, Math.min(order.length - 1, index));
    const id = order[target];
    if (id === undefined) {
      return;
    }
    setActive(target, active?.col ?? 0);
    if (extend) {
      selectRange(target);
    } else {
      anchor = id;
      choose([id], "replace");
    }
  }

  /**
   * Sends a command. Returns `null` on success, else Rust's refusal, which the table shows itself
   * (so the window wide error line does not repeat it).
   */
  async function send(command: Command): Promise<CommandError | null> {
    const result = await project.attempt(command);
    return result.status === "ok" ? null : result.error;
  }

  /** The line shown for a refused change of a value. */
  function valueRefused(error: CommandError, editor?: EditorKind): string {
    const input = editor === "decimal" || editor === "quantity" ? editor : undefined;
    return m.table_value_refused({ message: refusalDetail(error, { input }) });
  }

  function startEdit(index: number, col: number, typed: string | null = null) {
    const c = rows[index]?.original;
    const column = COLUMNS[col];
    if (c === undefined || column === undefined || !isEditable(column)) {
      return;
    }
    setActive(index, col);
    if (!selected.has(c.id)) {
      // The row being edited is selected, so the drawing rings its balloon. Both the selection
      // and the focus request are the table's own: the effects below do not answer them.
      selected.focus(c.id, "table");
      ownSelection = selected.ids;
      handledFocus = selected.focusRequest?.seq ?? handledFocus;
    }
    if (column.editor === "check") {
      void toggleInspect(c);
      return;
    }
    if (column.editor === "choice" && typed !== null) {
      return;
    }
    notice = null;
    editing = {
      id: c.id,
      col,
      text: typed ?? rawText(c, column.id),
      selectAll: typed === null,
      pending: false,
      error: false,
    };
  }

  function cancelEdit() {
    editing = null;
    notice = null;
    focusGrid();
  }

  /** Confirms the edit; on success applies `move`. Rust parses and validates the value. */
  async function commitEdit(move: EditMove) {
    const edit = editing;
    if (edit === null || edit.pending) {
      return;
    }
    const c = project.characteristicById.get(edit.id);
    const column = COLUMNS[edit.col];
    const value = column === undefined ? null : fieldValue(column.id, edit.text);
    if (c === undefined || column === undefined || edit.text === rawText(c, column.id) || !value) {
      editing = null;
      afterEdit(edit.id, edit.col, move);
      return;
    }
    editing = { ...edit, pending: true };
    const refused = await send({ type: "update_fields", ids: [edit.id], values: [value] });
    if (editing?.id !== edit.id || editing.col !== edit.col) {
      return;
    }
    if (refused === null) {
      editing = null;
      notice = null;
      afterEdit(edit.id, edit.col, move);
    } else {
      editing = { ...edit, pending: false, error: true };
      notice = valueRefused(refused, column.editor);
    }
  }

  function afterEdit(id: CharId, col: number, move: EditMove) {
    if (move === "blur") {
      return;
    }
    focusGrid();
    const index = indexById.get(id);
    if (index === undefined) {
      return;
    }
    switch (move) {
      case "up":
        goToRow(index - 1, false);
        break;
      case "down":
        goToRow(index + 1, false);
        break;
      case "next":
        setActive(index, nextEditable(col, 1));
        break;
      case "previous":
        setActive(index, nextEditable(col, -1));
        break;
      case "none":
        break;
    }
  }

  function nextEditable(col: number, step: 1 | -1): number {
    for (let c = col + step; c >= 0 && c < COLUMNS.length; c += step) {
      const column = COLUMNS[c];
      if (column && isEditable(column)) {
        return c;
      }
    }
    return col;
  }

  async function pickChoice(value: string) {
    const edit = editing;
    const column = edit === null ? undefined : COLUMNS[edit.col];
    const field = column === undefined ? null : fieldValue(column.id, value);
    if (edit === null || field === null) {
      return;
    }
    const refused = await send({ type: "update_fields", ids: [edit.id], values: [field] });
    notice = refused === null ? null : valueRefused(refused);
  }

  function closeChoice() {
    editing = null;
    // Bits UI gives the focus back to the trigger, which is gone by now.
    requestAnimationFrame(focusGrid);
  }

  async function toggleInspect(c: Characteristic) {
    const refused = await send({
      type: "update_fields",
      ids: [c.id],
      values: [{ field: "inspect", value: !c.inspect }],
    });
    notice = refused === null ? null : valueRefused(refused);
  }

  /** IDs to move: the selection, or the active row if it is not selected. */
  function movingIds(): ReadonlySet<CharId> {
    if (active !== null && !selected.has(active.id)) {
      return new Set([active.id]);
    }
    return selected.ids;
  }

  async function sendMove(command: Command | null) {
    if (command === null) {
      return;
    }
    // Rust decides: a move while numbering is locked is refused with `NumberingLocked`.
    const refused = await send(command);
    if (refused === null) {
      notice = null;
    } else if (isNumberingLocked(refused)) {
      notice = refusalDetail(refused, { lock });
    } else {
      notice = m.table_move_refused({ message: refusalDetail(refused) });
    }
    if (refused === null && active !== null) {
      const index = indexById.get(active.id);
      if (index !== undefined) {
        reveal(index, active.col);
      }
    }
  }

  function onKeyDown(event: KeyboardEvent) {
    if (event.target !== grid || event.defaultPrevented || event.isComposing) {
      return; // Keys inside an editor or picker belong to it.
    }
    const shortcut = matchShortcut(event, isMacPlatform(), "table");
    const index = activeRow;
    const col = active?.col ?? 0;
    if (shortcut === null) {
      // A printable character belongs to the table while it has the focus: it starts editing a
      // text or number cell with that character; on other cells it does nothing. Either way it
      // must not reach the window shortcuts (`+`, `-`, `0` would zoom the drawing).
      const printable = event.key.length === 1 && !event.ctrlKey && !event.metaKey;
      if (printable) {
        event.preventDefault();
        const column = COLUMNS[col];
        if (index >= 0 && column && column.editor !== "check" && column.editor !== "choice") {
          if (isEditable(column)) {
            startEdit(index, col, event.key);
          }
        }
      }
      return;
    }
    event.preventDefault();
    if (order.length === 0) {
      return;
    }
    const current = Math.max(0, index);
    switch (shortcut.action) {
      case "table_up":
        goToRow(index < 0 ? 0 : index - 1, false);
        break;
      case "table_down":
        goToRow(index + 1, false);
        break;
      case "table_extend_up":
        goToRow(current - 1, true);
        break;
      case "table_extend_down":
        goToRow(current + 1, true);
        break;
      case "table_left":
        setActive(current, col - 1);
        break;
      case "table_right":
        setActive(current, col + 1);
        break;
      case "table_first_column":
        setActive(current, 0);
        break;
      case "table_last_column":
        setActive(current, COLUMNS.length - 1);
        break;
      case "table_first_row":
        goToRow(0, false);
        break;
      case "table_last_row":
        goToRow(order.length - 1, false);
        break;
      case "table_select_all":
        choose(order, "replace", selected.primary);
        break;
      case "table_toggle": {
        const id = order[current];
        if (COLUMNS[col]?.editor === "check") {
          startEdit(current, col);
        } else if (id !== undefined) {
          setActive(current, col);
          anchor = id;
          choose([id], "toggle");
        }
        break;
      }
      case "table_edit":
        startEdit(current, col);
        break;
      case "table_cancel":
        notice = null;
        break;
      case "table_move_up":
        void sendMove(moveStep(order, movingIds(), -1));
        break;
      case "table_move_down":
        void sendMove(moveStep(order, movingIds(), 1));
        break;
      default:
        break;
    }
  }

  /** Row and column of the cell under a pointer event, from the cell's data attributes. */
  function cellAt(target: EventTarget | null): { index: number; col: number } | null {
    const cell = target instanceof Element ? target.closest<HTMLElement>("[data-col]") : null;
    const row = cell?.closest<HTMLElement>("[data-row]");
    if (!cell || !row) {
      return null;
    }
    return { index: Number(row.dataset.row), col: Number(cell.dataset.col) };
  }

  function onCellPointerDown(event: PointerEvent) {
    if (event.button !== 0) {
      return;
    }
    const target = event.target instanceof Element ? event.target : null;
    const hit = cellAt(target);
    if (hit === null) {
      return;
    }
    const id = order[hit.index];
    if (id === undefined) {
      return;
    }
    if (target?.closest("[data-handle]")) {
      startDrag(event, id);
      return;
    }
    if (target?.closest("input, button")) {
      return; // The editor, the picker and the check box handle their own pointer.
    }
    setActive(hit.index, hit.col);
    const toggle = isMacPlatform() ? event.metaKey : event.ctrlKey;
    if (event.shiftKey) {
      selectRange(hit.index);
    } else if (toggle) {
      anchor = id;
      choose([id], "toggle");
    } else {
      anchor = id;
      choose([id], "replace");
    }
  }

  function onCellDoubleClick(event: MouseEvent) {
    const target = event.target instanceof Element ? event.target : null;
    const hit = cellAt(target);
    if (hit === null || target?.closest("input, button, [data-handle]")) {
      return;
    }
    if (COLUMNS[hit.col]?.editor !== "check") {
      startEdit(hit.index, hit.col);
    }
  }

  // Row drag (FR-BAL-06): drag the number handle, drop between rows. One command on release.

  function startDrag(event: PointerEvent, id: CharId) {
    event.preventDefault();
    focusGrid();
    if (!selected.has(id)) {
      anchor = id;
      choose([id], "replace");
    }
    const index = indexById.get(id) ?? 0;
    active = { id, col: 0 };
    grid?.setPointerCapture(event.pointerId);
    dragY = event.clientY;
    drag = { pointer: event.pointerId, moving: new Set(selected.ids), gap: index };
    autoScroll = requestAnimationFrame(scrollWhileDragging);
  }

  function gapAt(clientY: number): number {
    const top = body?.getBoundingClientRect().top ?? 0;
    return Math.max(0, Math.min(order.length, Math.round((clientY - top) / ROW_HEIGHT)));
  }

  function scrollWhileDragging() {
    if (drag === null || grid === null) {
      return;
    }
    const rect = grid.getBoundingClientRect();
    if (dragY < rect.top + HEADER_HEIGHT + AUTO_SCROLL_EDGE) {
      grid.scrollTop -= ROW_HEIGHT / 2;
    } else if (dragY > rect.bottom - AUTO_SCROLL_EDGE) {
      grid.scrollTop += ROW_HEIGHT / 2;
    }
    drag = { ...drag, gap: gapAt(dragY) };
    autoScroll = requestAnimationFrame(scrollWhileDragging);
  }

  function onPointerMove(event: PointerEvent) {
    if (drag?.pointer === event.pointerId) {
      dragY = event.clientY;
    }
  }

  function endDrag(event: PointerEvent, drop: boolean) {
    const current = drag;
    if (current?.pointer !== event.pointerId) {
      return;
    }
    cancelAnimationFrame(autoScroll);
    drag = null;
    if (drop) {
      void sendMove(moveToGap(order, current.moving, gapAt(event.clientY)));
    }
  }

  // Selection made elsewhere (the drawing): bring the first selected row into view.
  $effect(() => {
    const ids = selected.ids;
    untrack(() => {
      const own = ownSelection;
      ownSelection = null; // Consumed: a later equal selection from elsewhere is revealed again.
      if (own !== null && sameIds(own, ids)) {
        return;
      }
      if (ids.size === 0) {
        return;
      }
      if (active !== null && ids.has(active.id)) {
        if (activeRow >= 0) {
          virtualizer.scrollToIndex(activeRow);
        }
        return;
      }
      const first = order.findIndex((id) => ids.has(id));
      if (first >= 0) {
        anchor = order[first] ?? null;
        setActive(first, active?.col ?? 0);
      }
    });
  });

  // "Edit this characteristic". From the drawing (a balloon was just placed, or Enter on a
  // balloon): the drawing's value editor has the keyboard, so the table only makes the row's
  // requirement cell active and scrolls it into view. From the table: open the requirement
  // editor here. `focus` has already selected the characteristic.
  $effect(() => {
    const request = selected.focusRequest;
    untrack(() => {
      if (request === null || request.seq === handledFocus) {
        return;
      }
      handledFocus = request.seq;
      const index = indexById.get(request.id);
      if (index === undefined) {
        return;
      }
      anchor = request.id;
      if (request.from === "table") {
        startEdit(index, REQUIREMENT_COLUMN);
      } else {
        setActive(index, REQUIREMENT_COLUMN);
      }
    });
  });
</script>

<!-- The characteristic table (T1.7): a virtualized ARIA grid. Focus stays on the grid and
     `aria-activedescendant` names the active cell; editors take the focus while they are open. -->
<div class="flex min-h-0 flex-1 flex-col">
  <!-- One status line: why the last change was refused, else the numbering lock. A fixed line,
       so a message never shifts the rows. -->
  <header class="flex h-6 shrink-0 items-center gap-3 px-3 text-xs text-text-muted">
    <h2 class="font-semibold text-text">{m.table_label()}</h2>
    <span class="shrink-0">{m.table_count({ count: String(rows.length) })}</span>
    {#if (project.project?.revisions.length ?? 0) > 1 || revisionStore.tableFilter !== "all"}
      <!-- A.20: show only the rows of one revision state. -->
      <label class="flex shrink-0 items-center gap-1">
        {m.table_filter_revision()}
        <select
          class="h-5 rounded border border-border-strong bg-surface px-1 text-xs text-text"
          data-field="revision-filter"
          value={revisionStore.tableFilter}
          onchange={(e) => {
            const value = STATE_FILTERS.find((f) => f === e.currentTarget.value);
            revisionStore.tableFilter = value ?? "all";
          }}
        >
          {#each STATE_FILTERS as filter (filter)}
            <option value={filter}>{filterLabel(filter)}</option>
          {/each}
        </select>
      </label>
    {/if}
    <span
      class="flex min-w-0"
      class:flex-1={notice !== null}
      role="alert"
      title={notice ?? undefined}
    >
      {#if notice !== null}
        <span class="flex min-w-0 items-center gap-1 text-danger">
          <svg class="size-3.5 shrink-0" viewBox="0 0 16 16" fill="none" aria-hidden="true">
            <path
              d="M8 1.5 15 14H1L8 1.5Z"
              stroke="currentColor"
              stroke-width="1.5"
              stroke-linejoin="round"
            />
            <path d="M8 6.5v3.5" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" />
            <circle cx="8" cy="12" r="0.9" fill="currentColor" />
          </svg>
          <span class="truncate">{notice}</span>
        </span>
      {/if}
    </span>
    {#if notice === null && lock !== null}
      <span class="flex min-w-0 flex-1 items-center gap-1" title={lockExplanation(lock)}>
        <svg class="size-3.5 shrink-0" viewBox="0 0 16 16" fill="none" aria-hidden="true">
          <rect
            x="3"
            y="7"
            width="10"
            height="7"
            rx="1.5"
            stroke="currentColor"
            stroke-width="1.5"
          />
          <path
            d="M5.5 7V5a2.5 2.5 0 0 1 5 0v2"
            stroke="currentColor"
            stroke-width="1.5"
            stroke-linecap="round"
          />
        </svg>
        <span class="truncate">{lockExplanation(lock)}</span>
      </span>
    {/if}
  </header>
  <div
    bind:this={grid}
    class="grid-scroll relative min-h-0 flex-1 overflow-auto text-sm outline-none"
    class:dragging={drag !== null}
    role="grid"
    tabindex="0"
    aria-label={m.table_label()}
    aria-rowcount={rows.length + 1}
    aria-colcount={COLUMNS.length}
    aria-multiselectable="true"
    aria-activedescendant={activeDescendant}
    onkeydown={onKeyDown}
    onpointerdown={onCellPointerDown}
    onpointermove={onPointerMove}
    onpointerup={(event) => {
      endDrag(event, true);
    }}
    onpointercancel={(event) => {
      endDrag(event, false);
    }}
    ondblclick={onCellDoubleClick}
  >
    <div class="sticky top-0 z-10" role="rowgroup" style:width="{totalWidth}px">
      <div
        class="flex border-b border-border bg-surface-raised text-xs font-semibold text-text-muted"
        role="row"
        aria-rowindex={1}
        style:height="{HEADER_HEIGHT}px"
      >
        {#each table.getFlatHeaders() as header, col (header.id)}
          {@const spec = COLUMNS[col]}
          <div
            class="flex shrink-0 items-center truncate border-r border-border px-2"
            class:justify-end={spec?.numeric}
            role="columnheader"
            aria-colindex={col + 1}
            style:width="{header.getSize()}px"
          >
            {spec?.label()}
          </div>
        {/each}
      </div>
    </div>
    {#if rows.length === 0}
      <div class="sticky left-0 w-fit max-w-xl">
        <EmptyState
          size="inline"
          title={m.empty_table_title()}
          text={m.empty_table_text()}
          actions={[{ command: "place_tool" }]}
        />
      </div>
    {/if}
    <div
      bind:this={body}
      class="relative"
      role="rowgroup"
      style:height="{virtualizer.totalSize}px"
      style:width="{totalWidth}px"
    >
      {#each virtualizer.items as item (rows[item.index]?.id ?? item.key)}
        {@const c = rows[item.index]?.original}
        {#if c}
          {@const isSelected = selected.has(c.id)}
          <div
            class="row absolute left-0 flex border-b border-border"
            class:selected={isSelected}
            class:moving={drag?.moving.has(c.id)}
            role="row"
            aria-rowindex={item.index + 2}
            aria-selected={isSelected}
            data-row={item.index}
            style:transform="translateY({virtualizer.rowTop(item)}px)"
            style:height="{ROW_HEIGHT}px"
            style:width="{totalWidth}px"
          >
            {#each COLUMNS as column, col (column.id)}
              {@const isActive = active?.id === c.id && active.col === col}
              {@const isEditing = editing?.id === c.id && editing.col === col}
              <div
                id={cellId(c.id, col)}
                class="cell relative flex shrink-0 items-center border-r border-border"
                class:active={isActive}
                class:justify-end={column.numeric}
                role="gridcell"
                aria-colindex={col + 1}
                aria-readonly={!isEditable(column)}
                data-col={col}
                style:width="{column.size}px"
              >
                {#if isEditing && editing && column.editor === "choice"}
                  <ChoiceEditor
                    value={rawText(c, column.id)}
                    options={choiceOptions(column.id)}
                    label={column.label()}
                    onPick={(value) => void pickChoice(value)}
                    onClose={closeChoice}
                  />
                {:else if isEditing && editing}
                  <CellEditor
                    text={editing.text}
                    pending={editing.pending}
                    invalid={editing.error}
                    numeric={column.numeric ?? false}
                    label={column.label()}
                    selectAll={editing.selectAll}
                    onInput={(text) => {
                      if (editing) {
                        editing = { ...editing, text, error: false };
                      }
                    }}
                    onCommit={(move) => void commitEdit(move)}
                    onCancel={cancelEdit}
                  />
                {:else if column.id === "number"}
                  <span
                    class="handle px-1 text-text-muted"
                    class:locked={lock !== null}
                    data-handle
                    title={lock === null
                      ? m.table_drag_handle({ number: String(c.number) })
                      : lockExplanation(lock)}
                    aria-hidden="true">⠿</span
                  >
                  {#if c.revision_state !== "unchanged"}
                    <!-- A.20: the revision state, shape plus color. -->
                    <span
                      class="revision-mark pl-1 font-mono text-xs"
                      data-state={c.revision_state}
                      title={revisionStateLabel(c.revision_state)}
                      >{stateMarker(c.revision_state)}</span
                    >
                  {/if}
                  <span class="flex-1 px-2 text-right font-semibold tabular-nums">{c.number}</span>
                  {@const ghost = numberingStore.ghosts[c.id]}
                  {#if ghost !== undefined}
                    <!-- FR-BAL-05: the number the previewed strategy gives, dashed box. -->
                    <span
                      class="ghost mr-1 px-1 tabular-nums"
                      class:changed={ghost !== c.number}
                      title={m.numbering_ghost({ number: ghost })}>→{ghost}</span
                    >
                  {/if}
                {:else if column.id === "rule"}
                  {@const text = displayText(c, column.id)}
                  <span class="flex min-w-0 flex-1 items-center gap-1 px-2" title={text}>
                    <span class="truncate">{text}</span>
                    <ToleranceBadges derivation={c.derivation} compact />
                  </span>
                {:else if column.editor === "check"}
                  <input
                    type="checkbox"
                    class="mx-auto"
                    tabindex="-1"
                    checked={c.inspect}
                    aria-label={m.table_inspect_cell({ number: String(c.number) })}
                    onclick={(event) => {
                      event.preventDefault();
                      setActive(item.index, col);
                      void toggleInspect(c);
                    }}
                  />
                {:else}
                  {@const text = displayText(c, column.id)}
                  <span class="truncate px-2" class:tabular-nums={column.numeric} title={text}
                    >{text}</span
                  >
                {/if}
              </div>
            {/each}
          </div>
        {/if}
      {/each}
      {#if drag !== null && drag.gap !== null}
        <div
          class="drop-line pointer-events-none absolute left-0 h-0.5 bg-accent"
          style:top="{drag.gap * ROW_HEIGHT - 1}px"
          style:width="{totalWidth}px"
        ></div>
      {/if}
    </div>
  </div>
</div>

<style>
  .revision-mark[data-state="changed"] {
    color: var(--dimo-accent-strong);
  }
  .revision-mark[data-state="new"] {
    color: var(--dimo-success);
  }
  .revision-mark[data-state="removed"] {
    color: var(--dimo-danger);
  }
  .row {
    background: var(--dimo-surface);
    top: 0;
  }

  .row.selected {
    background: color-mix(in srgb, var(--dimo-accent) 16%, var(--dimo-surface));
  }

  /* Shape as well as color: a bar at the start of selected rows. */
  .row.selected::before {
    content: "";
    position: absolute;
    inset-block: 0;
    inset-inline-start: 0;
    width: 3px;
    background: var(--dimo-accent);
    z-index: 1;
  }

  .row.moving {
    opacity: 0.55;
  }

  .grid-scroll:focus-visible .cell.active,
  .grid-scroll:focus .cell.active {
    outline: 2px solid var(--dimo-focus);
    outline-offset: -2px;
  }

  .cell.active {
    outline: 1px dashed var(--dimo-border);
    outline-offset: -2px;
  }

  /* Ghost number of the numbering preview (FR-BAL-05): dashed box, bold when it changes. */
  .ghost {
    border: 1px dashed var(--dimo-text-muted);
    border-radius: 3px;
    color: var(--dimo-text-muted);
    font-style: italic;
  }

  .ghost.changed {
    border-color: var(--dimo-accent);
    color: var(--dimo-accent-strong);
    font-weight: 700;
  }

  .handle {
    cursor: grab;
    touch-action: none;
  }

  .handle.locked {
    cursor: not-allowed;
    opacity: 0.4;
  }

  .dragging,
  .dragging .handle {
    cursor: grabbing;
  }
</style>
