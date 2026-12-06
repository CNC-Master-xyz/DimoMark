<script lang="ts">
  /**
   * The uncovered text of the shown sheet (A.10, FR-REV-05): drawing text that no
   * characteristic, pending proposal or ignored region covers, as Rust finds it. Each text can
   * be shown on the drawing, made a characteristic through box select (the proposal card opens
   * on the drawing) or ignored; ignored text can be taken back. Title block and table text count
   * like any other text until ignored.
   */
  import { m } from "$lib/i18n";
  import type { UncoveredText } from "$lib/ipc/bindings";
  import PaneSection from "$lib/pane/PaneSection.svelte";
  import { balloonTools, NO_OVERRIDE } from "$lib/stores/balloon-tools.svelte";
  import { documentStore } from "$lib/stores/document.svelte";
  import { projectStore } from "$lib/stores/project.svelte";
  import type { ReviewStore } from "$lib/stores/review.svelte";
  import { viewport } from "$lib/stores/viewport.svelte";
  import { placeBalloon, resolveStyle, UNITS_PER_MM } from "$lib/viewport/balloons";
  import { upRight } from "$lib/viewport/gestures.svelte";
  import { regionBounds } from "./geometry";

  interface Props {
    store: ReviewStore;
  }

  let { store }: Props = $props();

  const coverage = $derived(store.coverage);
  const ignored = $derived(store.ignoredOnShownSheet);

  /** Reads the text by box select; the proposal card opens next to it on the drawing. */
  async function makeCharacteristic(text: UncoveredText) {
    const sheet = documentStore.sheetSize;
    const project = projectStore.project;
    if (sheet === null || project === null) {
      return;
    }
    store.pickText(text);
    const size = resolveStyle(project.settings.balloon_style, NO_OVERRIDE).sizeMm * UNITS_PER_MM;
    const rect = regionBounds(text.region);
    await balloonTools.place(placeBalloon(rect, sheet, size, upRight(viewport.view)), rect);
  }

  const buttonClass =
    "min-h-7 rounded-md border border-border-strong px-2 text-xs whitespace-nowrap hover:bg-hover";
</script>

<PaneSection id="review.coverage" title={m.review_section_coverage()}>
  <div class="flex flex-col gap-2 text-sm" data-testid="coverage-list">
    {#if coverage === null}
      <p class="m-0 text-text-muted" role="status">{m.review_coverage_loading()}</p>
    {:else if !coverage.has_text}
      <p class="m-0 text-text-muted" role="status">{m.review_coverage_no_text()}</p>
    {:else if coverage.uncovered.length === 0}
      <p class="m-0" role="status" data-testid="coverage-none">
        <span aria-hidden="true">✓</span>
        {m.review_coverage_none()}
      </p>
    {:else}
      <p class="m-0" role="status" data-testid="coverage-count">
        {m.review_coverage_count({
          count: String(coverage.uncovered.length),
          runs: String(coverage.runs),
        })}
      </p>
      <p class="m-0 text-xs text-text-muted">{m.review_coverage_hint()}</p>
      <ul class="m-0 flex max-h-72 list-none flex-col gap-1 overflow-y-auto p-0">
        {#each coverage.uncovered as text, i (i)}
          <li
            class="flex items-center gap-1.5 rounded-md px-1 py-0.5"
            class:bg-accent-soft={store.isPicked(text)}
            data-uncovered={i}
          >
            <button
              type="button"
              class="min-w-0 flex-1 truncate rounded-sm px-1 text-left font-mono hover:bg-hover"
              title={m.review_coverage_show()}
              onclick={() => {
                store.pickText(text);
              }}
            >
              {text.text}
            </button>
            <button
              type="button"
              class={buttonClass}
              data-action="make-characteristic"
              title={m.review_make_characteristic_desc()}
              onclick={() => void makeCharacteristic(text)}
            >
              {m.review_make_characteristic()}
            </button>
            <button
              type="button"
              class={buttonClass}
              data-action="ignore-text"
              title={m.review_ignore_text_desc()}
              onclick={() => void store.ignoreText(text)}
            >
              {m.cmd_review_ignore()}
            </button>
          </li>
        {/each}
      </ul>
    {/if}
    {#if ignored.length > 0}
      <h4 class="m-0 mt-1 text-xs font-normal text-text-muted">{m.review_ignored_title()}</h4>
      <ul class="m-0 flex max-h-40 list-none flex-col gap-1 overflow-y-auto p-0">
        {#each ignored as region, i (i)}
          <li class="flex items-center gap-1.5 px-1" data-ignored={i}>
            <span class="min-w-0 flex-1 truncate font-mono text-text-muted">
              {region.text === "" ? "…" : region.text}
            </span>
            <button
              type="button"
              class={buttonClass}
              data-action="unignore-text"
              title={m.review_unignore_desc()}
              onclick={() => {
                const sheet = projectStore.sheets[documentStore.sheet]?.id;
                if (sheet !== undefined) {
                  void store.unignore(sheet, region);
                }
              }}
            >
              {m.review_unignore()}
            </button>
          </li>
        {/each}
      </ul>
    {/if}
  </div>
</PaneSection>
