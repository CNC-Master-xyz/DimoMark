<script lang="ts">
  /**
   * The fields of a balloon style (FR-BAL-03, D-24): shape, size, optionally the line width,
   * outline color and leader line. They show a style and report each change; where the style is
   * stored is the caller's business: the project balloon style sends an undoable command
   * (`ProjectBalloonStyle`), the profile editor changes a profile in the library.
   * Rust validates every value; these are only the offered options.
   */
  import { fieldClass } from "$lib/ui/fields";
  import {
    COLORS,
    OUTLINES_MM,
    SHAPES,
    SIZES_MM,
    shapeLabel,
    type StyleValues,
  } from "$lib/balloon-style-options";
  import ShapeIcon from "$lib/components/ShapeIcon.svelte";
  import { m } from "$lib/i18n";

  interface Props {
    style: StyleValues;
    /** Shows the line width too; a profile does not set it. */
    outline?: boolean;
    onchange: (change: Partial<StyleValues>) => void;
  }

  let { style, outline = true, onchange }: Props = $props();

  const inputClass = fieldClass();
  const optionClass =
    "flex min-h-8 items-center gap-1 rounded border border-border px-2 py-1 text-xs text-text hover:bg-hover aria-pressed:border-accent aria-pressed:ring-2 aria-pressed:ring-accent";
</script>

<fieldset class="flex flex-wrap items-center gap-2">
  <legend class="float-left w-32">{m.balloon_shape()}</legend>
  {#each SHAPES as shape (shape)}
    <button
      type="button"
      class={optionClass}
      data-shape={shape}
      aria-pressed={style.shape === shape}
      onclick={() => {
        onchange({ shape });
      }}
    >
      <ShapeIcon {shape} />
      {shapeLabel(shape)}
    </button>
  {/each}
</fieldset>
<label class="flex flex-wrap items-center gap-2">
  <span class="w-32">{m.balloon_size()}</span>
  <select
    class={inputClass}
    data-field="balloon-size"
    value={String(style.size_mm)}
    onchange={(e) => {
      onchange({ size_mm: Number(e.currentTarget.value) });
    }}
  >
    {#if style.size_mm !== null && !SIZES_MM.includes(style.size_mm)}
      <option value={String(style.size_mm)}>{m.size_mm({ size: String(style.size_mm) })}</option>
    {/if}
    {#each SIZES_MM as size (size)}
      <option value={String(size)}>{m.size_mm({ size: String(size) })}</option>
    {/each}
  </select>
</label>
{#if outline && style.outline_mm !== undefined}
  <label class="flex flex-wrap items-center gap-2">
    <span class="w-32">{m.balloon_outline()}</span>
    <select
      class={inputClass}
      value={String(style.outline_mm)}
      onchange={(e) => {
        onchange({ outline_mm: Number(e.currentTarget.value) });
      }}
    >
      {#if style.outline_mm !== null && !OUTLINES_MM.includes(style.outline_mm)}
        <option value={String(style.outline_mm)}>
          {m.size_mm({ size: String(style.outline_mm) })}
        </option>
      {/if}
      {#each OUTLINES_MM as width (width)}
        <option value={String(width)}>{m.size_mm({ size: String(width) })}</option>
      {/each}
    </select>
  </label>
{/if}
<fieldset class="flex flex-wrap items-center gap-2">
  <legend class="float-left w-32">{m.balloon_color()}</legend>
  {#each COLORS as option (option.color)}
    <button
      type="button"
      class={optionClass}
      data-color={option.color}
      aria-pressed={style.outline_color.toUpperCase() === option.color}
      onclick={() => {
        onchange({ outline_color: option.color });
      }}
    >
      <span
        class="inline-block h-3 w-3 rounded-full border border-border"
        style:background={option.color}
        aria-hidden="true"
      ></span>
      {option.label()}
    </button>
  {/each}
</fieldset>
<label class="flex items-center gap-2">
  <input
    type="checkbox"
    data-field="balloon-leader"
    checked={style.leader}
    onchange={(e) => {
      onchange({ leader: e.currentTarget.checked });
    }}
  />
  {m.balloon_leader()}
</label>
