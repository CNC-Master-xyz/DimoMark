<script lang="ts">
  import NumberingFields from "$lib/components/NumberingFields.svelte";
  import { m } from "$lib/i18n";
  import {
    numberingStore as appNumbering,
    type NumberingStore,
    type NumberingValues,
  } from "$lib/stores/numbering.svelte";

  /**
   * Numbering options of the project (D-22, D-23, FR-BAL-11), in the dialog that "Numbering
   * options" on the Home tab opens (T3.18): how repeated features are numbered and which number
   * a characteristic gets when it is added while numbering is locked. The strategy, its preview
   * and Renumber are on the Home tab itself. Each change is one undoable Rust command.
   */
  interface Props {
    /** The numbering store; the app's by default, a fake in tests. */
    numberingStore?: NumberingStore;
  }

  let { numberingStore = appNumbering }: Props = $props();

  const settings = $derived(numberingStore.settings);

  /** Only the two options of this dialog reach the project (the strategy has its own place). */
  function change(values: Partial<NumberingValues>): void {
    void numberingStore.setSettings({
      ...(values.multi_instance === undefined ? {} : { multi_instance: values.multi_instance }),
      ...(values.insert_when_locked === undefined
        ? {}
        : { insert_when_locked: values.insert_when_locked }),
    });
  }
</script>

{#if settings}
  <div class="flex flex-col gap-3 text-sm text-text" data-testid="numbering-options">
    {#if numberingStore.locked}
      <p class="m-0 text-sm text-text-muted" role="note">{m.numbering_locked()}</p>
    {/if}
    <NumberingFields values={settings} onchange={change} />
  </div>
{/if}
