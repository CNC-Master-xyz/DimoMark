<script lang="ts">
  import { disabledReason } from "$lib/commands.svelte";
  import { m } from "$lib/i18n";
  import { reviewStore } from "$lib/stores/review.svelte";
  import { RIBBON_FIELD_CLASS, RIBBON_LABEL_CLASS, fieldTitle } from "$lib/ui/fields";
  import CommandButton from "./CommandButton.svelte";
  import Ribbon from "./Ribbon.svelte";

  /**
   * Review tab (ADR 0007, A.10): decide on the active entry of the review queue, move through
   * the queue, act on several proposals at once and show the coverage. Detect (A.12) fills the
   * queue with the proposals of the whole drawing. The queue and the card
   * below do the work; every command is one undo step (FR-REV-04).
   */
  const thresholdReason = $derived(disabledReason("review_coverage"));
</script>

{#snippet detect()}
  <div class="flex flex-col gap-1">
    <CommandButton id="detect" size="large" />
  </div>
{/snippet}

{#snippet entry()}
  <div class="flex flex-col gap-1">
    <CommandButton id="review_accept" size="large" />
  </div>
  <div class="flex flex-col gap-0.5">
    <CommandButton id="review_reject" />
    <CommandButton id="review_verify" />
    <CommandButton id="review_ignore" />
  </div>
  <div class="flex flex-col gap-0.5">
    <CommandButton id="review_edit" />
  </div>
{/snippet}

{#snippet move()}
  <div class="flex flex-col gap-0.5">
    <CommandButton id="review_previous" />
    <CommandButton id="review_next" />
  </div>
{/snippet}

{#snippet batch()}
  <div class="flex flex-col gap-0.5">
    <CommandButton id="review_accept_above" />
    <CommandButton id="review_reject_sheet" />
    <CommandButton id="review_discard_rejected" />
  </div>
  <div class="flex flex-col gap-1">
    <label
      class={RIBBON_LABEL_CLASS}
      title={fieldTitle(m.review_threshold_desc(), thresholdReason)}
    >
      {m.review_threshold()}
      <input
        type="number"
        min="0"
        max="100"
        step="1"
        class="{RIBBON_FIELD_CLASS} w-16"
        data-field="review-threshold"
        disabled={thresholdReason !== null}
        value={reviewStore.threshold / 10}
        onchange={(e) => {
          reviewStore.setThreshold(Number(e.currentTarget.value) * 10);
          e.currentTarget.value = String(reviewStore.threshold / 10);
        }}
      />
    </label>
  </div>
{/snippet}

{#snippet show()}
  <div class="flex flex-col gap-1">
    <CommandButton id="review_coverage" size="large" />
  </div>
{/snippet}

<Ribbon
  groups={[
    { id: "detect", label: m.ribbon_group_detect(), content: detect },
    { id: "review", label: m.ribbon_group_review(), content: entry },
    { id: "move", label: m.ribbon_group_move(), content: move },
    { id: "batch", label: m.ribbon_group_batch(), content: batch },
    { id: "show", label: m.ribbon_group_show(), content: show },
  ]}
/>
