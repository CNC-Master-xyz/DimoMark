<script lang="ts">
  /**
   * The import dialog of a new drawing revision (A.20, FR-RVC-01, FR-RVC-03): progress while
   * Rust compares, then the plan: how many characteristics stay, changed, moved, were removed or
   * are new, which old sheet each new sheet is compared with (the user can correct it), and the
   * label of the new revision. "Import" applies the plan as one undo step and saves.
   */
  import AppDialog from "$lib/components/AppDialog.svelte";
  import { commandErrorMessage } from "$lib/errors";
  import { m } from "$lib/i18n";
  import type { AlignmentMethod, PlanCounts } from "$lib/ipc/bindings";
  import { revisionStore as appRevisions, type RevisionStore } from "$lib/stores/revisions.svelte";
  import { view } from "$lib/stores/view.svelte";
  import { buttonClass, fieldClass } from "$lib/ui/fields";

  interface Props {
    /** The revision store; the app's unless a test passes its own. */
    revisions?: RevisionStore;
  }

  let { revisions = appRevisions }: Props = $props();

  const uid = $props.id();
  const current = $derived(revisions.import);
  const ready = $derived(current.state === "ready" ? current : null);

  /** The summary lines: count and label, in the order the plan works. */
  function summary(counts: PlanCounts): { key: keyof PlanCounts; label: string; count: number }[] {
    const rows: { key: keyof PlanCounts; label: string; count: number }[] = [
      { key: "unchanged", label: m.revision_count_unchanged(), count: counts.unchanged },
      { key: "changed", label: m.revision_count_changed(), count: counts.changed },
      { key: "moved", label: m.revision_count_moved(), count: counts.moved },
      {
        key: "position_only",
        label: m.revision_count_position_only(),
        count: counts.position_only,
      },
      { key: "removed", label: m.revision_count_removed(), count: counts.removed },
      { key: "new", label: m.revision_count_new(), count: counts.new },
      { key: "uncovered", label: m.revision_count_uncovered(), count: counts.uncovered },
      {
        key: "discarded_proposals",
        label: m.revision_count_discarded(),
        count: counts.discarded_proposals,
      },
    ];
    return rows.filter((r) => r.count > 0 || r.key === "unchanged");
  }

  function methodLabel(method: AlignmentMethod): string {
    switch (method) {
      case "identity":
        return m.revision_align_identity();
      case "text_runs":
        return m.revision_align_text();
      case "sheet_size":
        return m.revision_align_size();
    }
  }

  const NONE = "none";
</script>

<AppDialog
  open={current.state !== "closed"}
  onClose={() => void revisions.close()}
  title={m.revision_import_title()}
  description={ready ? m.revision_import_lead({ file: ready.view.file_name }) : undefined}
  closeLabel={m.revision_cancel()}
  width="wide"
  testid="revision-import"
>
  {#if current.state === "running"}
    <div class="flex flex-col gap-2" data-testid="revision-progress">
      <span class="text-sm">{m.revision_import_running()}</span>
      <progress class="w-full" max="1" value={current.fraction}></progress>
    </div>
  {:else if current.state === "failed"}
    <p class="text-sm text-danger" role="alert">
      <span aria-hidden="true">✕</span>
      {commandErrorMessage(current.error)}
    </p>
  {:else if ready}
    {@const plan = ready.view.plan}
    <label class="flex flex-col gap-1 text-sm" for="{uid}-label">
      <span class="text-text-muted">{m.field_revision_label()}</span>
      <input
        id="{uid}-label"
        type="text"
        class={fieldClass("w-full")}
        autocomplete="off"
        placeholder={m.revision_label_placeholder()}
        bind:value={revisions.label}
      />
    </label>

    <section aria-labelledby="{uid}-summary" class="flex flex-col gap-1">
      <h3 id="{uid}-summary" class="text-sm font-semibold">{m.revision_summary()}</h3>
      <dl
        class="grid grid-cols-[minmax(0,1fr)_auto] gap-x-4 gap-y-1 text-sm"
        data-testid="revision-summary"
      >
        {#each summary(plan.counts) as row (row.key)}
          <dt data-count={row.key}>{row.label}</dt>
          <dd class="text-right font-mono">{row.count}</dd>
        {/each}
      </dl>
      {#if plan.counts.changed + plan.counts.moved + plan.counts.position_only + plan.counts.new > 0}
        <p class="text-xs text-text-muted">{m.revision_summary_review()}</p>
      {/if}
    </section>

    <section aria-labelledby="{uid}-pairs" class="flex flex-col gap-1">
      <h3 id="{uid}-pairs" class="text-sm font-semibold">{m.revision_pairs()}</h3>
      <table class="w-full text-sm" data-testid="revision-pairs">
        <thead class="text-left text-xs text-text-muted">
          <tr>
            <th class="py-1 font-normal">{m.revision_pair_new()}</th>
            <th class="py-1 font-normal">{m.revision_pair_old()}</th>
            <th class="py-1 font-normal">{m.revision_pair_match()}</th>
          </tr>
        </thead>
        <tbody>
          {#each plan.pairs as pair, index (pair.new_sheet)}
            <tr class="border-t border-border">
              <td class="py-1">{m.revision_sheet({ number: String(index + 1) })}</td>
              <td class="py-1">
                <select
                  class={fieldClass("min-w-32")}
                  aria-label={m.revision_pair_select({ number: String(index + 1) })}
                  disabled={ready.busy}
                  value={pair.old_index === null ? NONE : String(pair.old_index)}
                  onchange={(e) => {
                    const value = e.currentTarget.value;
                    void revisions.pair(index, value === NONE ? null : Number(value));
                  }}
                >
                  {#each { length: ready.view.old_sheet_count }, old (old)}
                    <option
                      value={String(old)}
                      disabled={plan.pairs.some(
                        (p, other) => other !== index && p.old_index === old,
                      )}>{m.revision_sheet({ number: String(old + 1) })}</option
                    >
                  {/each}
                  <option value={NONE}>{m.revision_pair_none()}</option>
                </select>
              </td>
              <td class="py-1 text-xs text-text-muted">
                {#if pair.old_index !== null}
                  {m.revision_pair_similarity({
                    percent: String(Math.round(pair.text_similarity / 10)),
                  })}
                  · {methodLabel(pair.alignment.method)}
                  {#if !pair.size_match}
                    · <span class="text-warning">{m.revision_pair_size_differs()}</span>
                  {/if}
                {:else}
                  {m.revision_pair_unpaired()}
                {/if}
              </td>
            </tr>
          {/each}
        </tbody>
      </table>
    </section>

    {#if revisions.error}
      <p class="text-sm text-danger" role="alert">
        <span aria-hidden="true">✕</span>
        {commandErrorMessage(revisions.error)}
      </p>
    {/if}
    <p class="text-xs text-text-muted">{m.revision_import_saves()}</p>
  {/if}

  {#snippet actions()}
    {#if ready}
      <button
        type="button"
        class={buttonClass.primary}
        data-action="import"
        disabled={ready.busy}
        onclick={async () => {
          // The comparison opens over the drawing, also when the import started on File > Info.
          if (await revisions.apply()) {
            view.set("drawing");
          }
        }}
      >
        {m.revision_import_apply()}
      </button>
    {/if}
  {/snippet}
</AppDialog>
