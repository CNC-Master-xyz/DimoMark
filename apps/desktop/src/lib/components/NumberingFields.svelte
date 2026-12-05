<script lang="ts">
  /**
   * The numbering choices (D-21, D-22, D-23, FR-BAL-11) as fields: how repeated features are
   * numbered, which number a characteristic gets when it is added while numbering is locked,
   * and, where the caller asks for them, the strategy and whether issuing a report locks. The
   * fields show values and report each change. The numbering options of the project send
   * undoable commands (`NumberingOptions`), the profile editor changes a profile.
   */
  import { fieldClass } from "$lib/ui/fields";
  import { m, strategyLabel } from "$lib/i18n";
  import type { InsertPolicy, MultiInstance, NumberingStrategy } from "$lib/ipc/bindings";
  import {
    INSERT_POLICIES,
    MULTI_INSTANCE,
    STRATEGIES,
    type NumberingValues,
  } from "$lib/stores/numbering.svelte";

  interface Props {
    values: NumberingValues;
    /** Shows the strategy picker (a profile sets it; the project picks it on the Home tab). */
    withStrategy?: boolean;
    /** Shows "issuing a report locks the numbering". */
    withLock?: boolean;
    onchange: (change: Partial<NumberingValues>) => void;
  }

  let { values, withStrategy = false, withLock = false, onchange }: Props = $props();

  function multiLabel(value: MultiInstance): string {
    return value === "sub_number" ? m.numbering_multi_sub_number() : m.numbering_multi_quantity();
  }

  function policyLabel(policy: InsertPolicy): string {
    switch (policy) {
      case "next_free":
        return m.numbering_insert_next_free();
      case "sub_number":
        return m.numbering_insert_sub_number();
      case "letter_suffix":
        return m.numbering_insert_letter_suffix();
    }
  }

  const labelClass = "flex flex-col gap-1 text-sm text-text-muted";
  const inputClass = fieldClass("text-sm");
</script>

{#if withStrategy && values.strategy !== undefined}
  <label class={labelClass}>
    {m.numbering_strategy()}
    <select
      class={inputClass}
      data-field="numbering-strategy"
      value={values.strategy}
      onchange={(e) => {
        onchange({ strategy: e.currentTarget.value as NumberingStrategy });
      }}
    >
      {#each STRATEGIES as strategy (strategy)}
        <option value={strategy}>{strategyLabel(strategy)}</option>
      {/each}
    </select>
  </label>
{/if}
<label class={labelClass}>
  {m.numbering_multi_instance()}
  <select
    class={inputClass}
    data-field="numbering-multi-instance"
    value={values.multi_instance}
    onchange={(e) => {
      onchange({ multi_instance: e.currentTarget.value as MultiInstance });
    }}
  >
    {#each MULTI_INSTANCE as value (value)}
      <option {value}>{multiLabel(value)}</option>
    {/each}
  </select>
</label>
<label class={labelClass}>
  {m.numbering_insert_policy()}
  <select
    class={inputClass}
    data-field="numbering-insert-policy"
    value={values.insert_when_locked}
    onchange={(e) => {
      onchange({ insert_when_locked: e.currentTarget.value as InsertPolicy });
    }}
  >
    {#each INSERT_POLICIES as policy (policy)}
      <option value={policy}>{policyLabel(policy)}</option>
    {/each}
  </select>
</label>
{#if withLock && values.lock_on_issue !== undefined}
  <label class="flex items-center gap-2 text-sm text-text">
    <input
      type="checkbox"
      data-field="numbering-lock-on-issue"
      checked={values.lock_on_issue}
      onchange={(e) => {
        onchange({ lock_on_issue: e.currentTarget.checked });
      }}
    />
    {m.numbering_lock_on_issue()}
  </label>
{/if}
