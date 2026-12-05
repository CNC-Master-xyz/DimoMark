<script lang="ts">
  /**
   * The source of a review entry cut out of the drawing (FR-REV-03): tiles of the tile service
   * (`dimo://tile/...`, no new protocol) around the source region, with the region outlined.
   * The tiles are asked through the drawing's canvas (`extra-tiles.svelte.ts`), so the crop
   * never cancels the drawing's own tiles. Shows the sheet unturned.
   */
  import { untrack } from "svelte";
  import { SvelteMap, SvelteSet } from "svelte/reactivity";
  import type { OrientedBox } from "$lib/ipc/bindings";
  import { placeTiles, tileRangeFor, tileZoomFor, zoomScale } from "$lib/viewport/tiles";
  import { extraTiles as appExtra, type ExtraTiles } from "$lib/viewport/extra-tiles.svelte";
  import type { Size } from "$lib/viewport/view-math";
  import { cropArea, regionCorners } from "./geometry";

  interface Props {
    /** Document key of the tile service. */
    doc: string;
    /** Page index of the sheet. */
    page: number;
    /** Page size in sheet units. */
    sheet: Size;
    region: OrientedBox;
    label: string;
    /** Largest size of the crop in CSS px. */
    width?: number;
    height?: number;
    extra?: ExtraTiles;
    /** Tile base URL; the platform's inside Tauri. */
    base?: string;
  }

  let {
    doc,
    page,
    sheet,
    region,
    label,
    width = 280,
    height = 150,
    extra = appExtra,
    base,
  }: Props = $props();

  /** The crop never enlarges more than this, in CSS px per sheet unit. */
  const MAX_SCALE = 8;
  const MAX_RETRIES = 6;

  const area = $derived(cropArea(region, sheet));
  const scale = $derived(
    area === null ? 1 : Math.min(MAX_SCALE, width / area.width, height / area.height),
  );
  const zoom = $derived(tileZoomFor(scale, window.devicePixelRatio || 1));
  const range = $derived(area === null ? null : tileRangeFor(page, sheet, zoom, area));

  $effect(() => {
    const wanted = range;
    if (wanted === null) {
      return;
    }
    return untrack(() => extra.request(doc, [wanted]));
  });

  const failed = new SvelteSet<string>();
  const retries = new SvelteMap<string, number>();

  const tiles = $derived(
    range === null
      ? []
      : (base === undefined
          ? placeTiles(doc, sheet, range)
          : placeTiles(doc, sheet, range, base)
        ).filter((t) => !failed.has(t.url)),
  );

  function onTileError(url: string) {
    const count = (retries.get(url) ?? 0) + 1;
    retries.set(url, count);
    failed.add(url);
    if (count <= MAX_RETRIES) {
      // The drawing sends the crop's tiles with its next interest; ask again a bit later.
      setTimeout(() => failed.delete(url), 200 * count);
    }
  }

  const layerScale = $derived(scale / zoomScale(zoom));
  const outline = $derived(
    area === null
      ? ""
      : regionCorners(region)
          .map((p) => `${String((p.x - area.x) * scale)},${String((p.y - area.y) * scale)}`)
          .join(" "),
  );
</script>

{#if area !== null}
  <div
    class="relative overflow-hidden rounded-md border border-border bg-white"
    style:width="{area.width * scale}px"
    style:height="{area.height * scale}px"
    role="img"
    aria-label={label}
    data-testid="source-crop"
  >
    <div
      class="absolute top-0 left-0 origin-top-left"
      style:transform="translate({-area.x * scale}px, {-area.y * scale}px) scale({layerScale})"
    >
      {#each tiles as tile (tile.url)}
        <img
          src={tile.url}
          alt=""
          draggable="false"
          class="absolute max-w-none select-none"
          style:left="{tile.left}px"
          style:top="{tile.top}px"
          style:width="{tile.width}px"
          style:height="{tile.height}px"
          onerror={() => {
            onTileError(tile.url);
          }}
        />
      {/each}
    </div>
    <svg class="pointer-events-none absolute inset-0 size-full" aria-hidden="true">
      <polygon points={outline} class="fill-none stroke-accent" stroke-width="1.5" />
    </svg>
  </div>
{/if}
