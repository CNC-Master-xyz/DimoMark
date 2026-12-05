<script lang="ts">
  /**
   * The review on the drawing (A.10): pending proposals of the shown sheet as ghost balloons
   * (dashed, like the ghost numbers of the numbering preview), the source region of the active
   * review entry, and with the coverage on the uncovered text highlighted (FR-REV-05). Drawn in
   * sheet space under the view transform; it takes no pointer input.
   */
  import { NO_OVERRIDE } from "$lib/stores/balloon-tools.svelte";
  import { documentStore } from "$lib/stores/document.svelte";
  import { projectStore } from "$lib/stores/project.svelte";
  import { itemKey, reviewStore as appReview, type ReviewStore } from "$lib/stores/review.svelte";
  import { view as appView } from "$lib/stores/view.svelte";
  import { resolveStyle, UNITS_PER_MM } from "$lib/viewport/balloons";
  import { matrix, type ViewTransform } from "$lib/viewport/view-math";
  import { plainPoint, regionCorners } from "./geometry";

  interface Props {
    view: ViewTransform;
    store?: ReviewStore;
  }

  let { view, store = appReview }: Props = $props();

  const sheet = $derived(projectStore.sheets[documentStore.sheet]);
  const px = $derived(1 / view.scale);
  const inReview = $derived(appView.current === "review");

  const size = $derived(
    projectStore.project === null
      ? 0
      : resolveStyle(projectStore.project.settings.balloon_style, NO_OVERRIDE).sizeMm *
          UNITS_PER_MM,
  );

  const activeKey = $derived(inReview ? store.activeKey : null);

  /** Open pending proposals on the shown sheet. */
  const ghosts = $derived(
    (projectStore.project?.proposals ?? []).filter(
      (p) => !p.rejected && p.proposal.source.sheet === sheet?.id,
    ),
  );

  function points(corners: { x: number; y: number }[]): string {
    return corners.map((p) => `${String(p.x)},${String(p.y)}`).join(" ");
  }

  const active = $derived.by(() => {
    const entry = inReview ? store.active : null;
    return entry === null || entry.region === null || entry.sheet !== sheet?.id
      ? null
      : points(regionCorners(entry.region));
  });

  const uncovered = $derived(
    store.coverageOn && store.coverage !== null && store.coverage.sheet === sheet?.id
      ? store.coverage.uncovered
      : [],
  );

  function upright(at: { x: number; y: number }): string | undefined {
    return view.rotation === 0
      ? undefined
      : `rotate(${String(-view.rotation)} ${String(at.x)} ${String(at.y)})`;
  }
</script>

<svg
  class="pointer-events-none absolute inset-0 h-full w-full"
  aria-hidden="true"
  data-testid="review-layer"
>
  <g transform={matrix(view)}>
    {#each uncovered as text, i (i)}
      <polygon
        class="uncovered"
        class:picked={store.isPicked(text)}
        points={points(regionCorners(text.region))}
        stroke-width={1.5 * px}
        data-uncovered={i}
      />
    {/each}
    {#each ghosts as pending (pending.id)}
      {@const p = pending.proposal}
      {@const at = plainPoint(p.placement.position)}
      {@const anchor = plainPoint(p.placement.anchor)}
      {@const on = activeKey === itemKey({ type: "proposal", id: pending.id })}
      <g class="pending" class:on data-proposal={pending.id}>
        <line
          x1={anchor.x}
          y1={anchor.y}
          x2={at.x}
          y2={at.y}
          stroke-width={1 * px}
          stroke-dasharray="{3 * px} {2 * px}"
        />
        <circle
          cx={at.x}
          cy={at.y}
          r={size / 2}
          stroke-width={(on ? 2 : 1.2) * px}
          stroke-dasharray="{3 * px} {2 * px}"
        />
        {#if p.confidence !== null}
          <text x={at.x} y={at.y} font-size={size * 0.34} transform={upright(at)}
            >{Math.round(p.confidence.overall / 10)}</text
          >
        {/if}
      </g>
    {/each}
    {#if active !== null}
      <polygon class="active" points={active} stroke-width={2.5 * px} />
    {/if}
  </g>
</svg>

<style>
  .pending line,
  .pending circle {
    stroke: var(--dimo-balloon-rejected);
  }

  .pending circle {
    fill: #ffffff;
    fill-opacity: 0.85;
  }

  .pending.on line,
  .pending.on circle {
    stroke: var(--dimo-balloon-selected);
  }

  .pending text {
    fill: var(--dimo-balloon-rejected);
    font-family: "Open Sans", system-ui, sans-serif;
    font-style: italic;
    text-anchor: middle;
    dominant-baseline: central;
  }

  .pending.on text {
    fill: var(--dimo-balloon-selected);
    font-weight: 700;
  }

  .active {
    fill: none;
    stroke: var(--dimo-balloon-selected);
  }

  .uncovered {
    fill: var(--color-warning);
    fill-opacity: 0.18;
    stroke: var(--color-warning);
  }

  .uncovered.picked {
    fill-opacity: 0.4;
  }
</style>
