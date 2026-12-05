<script lang="ts">
  /**
   * Decimal place rules (FR-TOL-06): a nominal written with N decimals gets a symmetric
   * tolerance. The list with its change and remove buttons and the form that adds one. The
   * fields show rules and report each change; the project's rules send undoable commands
   * (`ToleranceSettings`), the profile editor changes the rules of a profile. Tolerances are
   * typed text, never parsed here: Rust reads them as exact decimals and refuses what is wrong.
   */
  import { fieldClass } from "$lib/ui/fields";
  import { m } from "$lib/i18n";
  import type { DecimalPlaceRule } from "$lib/ipc/bindings";

  interface Props {
    rules: readonly DecimalPlaceRule[];
    /** Adds a rule; resolves to true if it was accepted, so the form can clear. */
    onadd: (rule: DecimalPlaceRule) => Promise<boolean> | boolean;
    /** Changes the tolerance of the rule for `places`. */
    onset: (rule: DecimalPlaceRule) => void;
    /** Removes the rule for `places`. */
    onremove: (places: number) => void;
  }

  let { rules, onadd, onset, onremove }: Props = $props();

  /** Whole numbers only; anything else is `null` and not sent (Rust checks the range). */
  function places(text: string): number | null {
    return /^\d+$/.test(text.trim()) ? Number(text.trim()) : null;
  }

  /** True while the last typed number of places is not a whole number. */
  let placesInvalid = $state(false);
  let newPlaces = $state("");
  let newTolerance = $state("");

  async function addRule() {
    if (newPlaces.trim() === "" || newTolerance.trim() === "") {
      return;
    }
    const count = places(newPlaces);
    placesInvalid = count === null;
    if (count === null) {
      return;
    }
    // Rust keeps the rules in order of places; it refuses a second rule for the same places.
    if (await onadd({ places: count, tolerance: newTolerance.trim() })) {
      newPlaces = "";
      newTolerance = "";
    }
  }

  const inputClass = fieldClass();
  const buttonClass =
    "min-h-8 rounded border border-border px-2 py-1 text-xs hover:bg-hover disabled:opacity-50";
</script>

<div class="flex flex-col gap-2" data-testid="decimal-rules">
  {#each rules as rule (rule.places)}
    <div class="flex flex-wrap items-center gap-2" data-rule={rule.places}>
      <span class="w-40 tabular-nums">{m.tolerance_places()}: {rule.places}</span>
      <label class="flex items-center gap-2">
        <span>{m.tolerance_value()}</span>
        <input
          class="{inputClass} w-24 font-mono tabular-nums"
          type="text"
          spellcheck="false"
          value={rule.tolerance}
          onchange={(e) => {
            onset({ places: rule.places, tolerance: e.currentTarget.value.trim() });
          }}
        />
      </label>
      <button
        type="button"
        class={buttonClass}
        aria-label={m.tolerance_remove_rule({ places: String(rule.places) })}
        onclick={() => {
          onremove(rule.places);
        }}>✕</button
      >
    </div>
  {/each}
  <form
    class="flex flex-wrap items-center gap-2"
    onsubmit={(e) => {
      e.preventDefault();
      void addRule();
    }}
  >
    <label class="flex items-center gap-2">
      <span class="w-40">{m.tolerance_places()}</span>
      <input
        class="{inputClass} w-16 font-mono tabular-nums"
        type="text"
        inputmode="numeric"
        aria-invalid={placesInvalid}
        data-field="rule-places"
        bind:value={newPlaces}
      />
    </label>
    <label class="flex items-center gap-2">
      <span>{m.tolerance_value()}</span>
      <input
        class="{inputClass} w-24 font-mono tabular-nums"
        type="text"
        spellcheck="false"
        data-field="rule-tolerance"
        bind:value={newTolerance}
      />
    </label>
    <button type="submit" class={buttonClass} data-action="add-rule"
      >{m.tolerance_add_rule()}</button
    >
  </form>
  {#if placesInvalid}
    <p class="text-xs text-danger" role="alert">
      <span aria-hidden="true">⚠</span>
      {m.tolerance_places_invalid()}
    </p>
  {/if}
</div>
