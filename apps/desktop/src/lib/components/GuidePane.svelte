<script lang="ts">
  import { m } from "$lib/i18n";
  import { icons } from "$lib/icons";
  import type { GuideStep } from "$lib/ipc/bindings";
  import { guideStore, type GuideStore } from "$lib/stores/guide.svelte";
  import { buttonClass } from "$lib/ui/fields";

  /**
   * The guided example (R.8, NFR-UX-02), in the style of the setup pane: a pane on the right
   * with six steps on the demo drawing. Rust says which steps are done (`guide_progress`); a
   * done step shows a check mark and the word, never color alone (NFR-UX-05). Skip closes the
   * pane; Help and the File page open it again.
   */
  interface Props {
    guide?: GuideStore;
  }

  let { guide = guideStore }: Props = $props();

  const TEXT: Record<GuideStep, { title: () => string; text: () => string }> = {
    open_demo: { title: () => m.guide_open_demo_title(), text: () => m.guide_open_demo_text() },
    place_balloon: {
      title: () => m.guide_place_balloon_title(),
      text: () => m.guide_place_balloon_text(),
    },
    box_select: { title: () => m.guide_box_select_title(), text: () => m.guide_box_select_text() },
    tolerance: { title: () => m.guide_tolerance_title(), text: () => m.guide_tolerance_text() },
    measure: { title: () => m.guide_measure_title(), text: () => m.guide_measure_text() },
    report: { title: () => m.guide_report_title(), text: () => m.guide_report_text() },
  };

  const steps = $derived(guide.progress?.steps ?? []);
  const complete = $derived(guide.progress?.complete === true);
</script>

{#if guide.visible}
  <aside
    class="flex min-h-0 w-[20rem] shrink-0 flex-col border-l border-border bg-surface text-sm text-text"
    aria-labelledby="guide-title"
    data-testid="guide-pane"
  >
    <div class="min-h-0 flex-1 overflow-y-auto">
      <div class="border-b border-border px-4 pt-4 pb-3">
        <h2 id="guide-title" class="mb-1 font-heading text-lg font-semibold">{m.guide_title()}</h2>
        <p class="text-[13px] leading-normal text-text-muted">{m.guide_lead()}</p>
        {#if guide.progress && !guide.progress.on_demo}
          <p class="mt-1 text-[13px] leading-normal text-text-muted" data-testid="guide-other">
            {m.guide_other_drawing()}
          </p>
        {/if}
      </div>
      <ol>
        {#each steps as state, index (state.step)}
          {@const text = TEXT[state.step]}
          <li
            class="flex items-start gap-2.5 border-b border-border px-4 py-3"
            data-step={state.step}
            data-done={state.done}
          >
            {#if state.done}
              <span
                class="flex size-6 shrink-0 items-center justify-center rounded-full border-2 border-success text-success"
                aria-hidden="true"
              >
                <icons.stepDone size={15} strokeWidth={2.5} />
              </span>
            {:else}
              <span
                class="flex size-6 shrink-0 items-center justify-center rounded-full border-2 border-accent-strong font-heading text-xs font-bold text-accent-strong"
                aria-hidden="true">{index + 1}</span
              >
            {/if}
            <div class="flex min-w-0 flex-col gap-1">
              <h3 class="font-semibold">
                {text.title()}
                <span class="sr-only">
                  ({state.done ? m.guide_step_done() : m.guide_step_open()})
                </span>
              </h3>
              <p class="text-xs leading-snug text-text-muted">{text.text()}</p>
              {#if state.step === "open_demo" && !state.done}
                <button
                  type="button"
                  class="{buttonClass.primary} mt-1 self-start disabled:opacity-45"
                  disabled={guide.busy}
                  data-action="guide_open_demo"
                  onclick={() => void guide.openDemo()}
                >
                  {m.cmd_open_demo()}
                </button>
              {/if}
            </div>
          </li>
        {/each}
      </ol>
      {#if complete}
        <p class="px-4 py-3 text-[13px] leading-normal" role="status" data-testid="guide-complete">
          {m.guide_complete()}
        </p>
      {/if}
    </div>
    <div class="flex justify-end gap-2 border-t border-border px-4 py-3.5">
      <button
        type="button"
        class="min-h-10 rounded-lg border border-border-strong bg-surface px-4 text-text hover:bg-hover"
        data-action="guide_close"
        onclick={() => void guide.close()}
      >
        {complete ? m.close() : m.setup_skip()}
      </button>
    </div>
  </aside>
{/if}
