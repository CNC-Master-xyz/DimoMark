<script lang="ts">
  /**
   * The balloon style of the open project (FR-BAL-03): shape, size, line width, outline color
   * and leader line of every balloon without a style of its own. Shown in a dialog of the
   * Drawing tab (M3 decision 21, T3.16). Each change is one undoable
   * `set_default_balloon_style` command.
   */
  import BalloonStyleFields from "$lib/components/BalloonStyleFields.svelte";
  import { m } from "$lib/i18n";
  import type { BalloonStyle } from "$lib/ipc/bindings";
  import { projectStore as appProject, type ProjectStore } from "$lib/stores/project.svelte";

  interface Props {
    project?: ProjectStore;
  }

  let { project = appProject }: Props = $props();

  const style = $derived(project.project?.settings.balloon_style ?? null);

  function setStyle(change: Partial<BalloonStyle>): void {
    if (style === null) {
      return;
    }
    // Built when the command runs, so a fast second change keeps the first one (T3.18).
    void project.executeWith((p) => ({
      type: "set_default_balloon_style",
      style: { ...p.settings.balloon_style, ...change },
    }));
  }
</script>

<div class="flex flex-col gap-3 text-sm text-text" data-testid="project-balloon-style">
  {#if style === null}
    <p class="text-text-muted">{m.settings_no_project()}</p>
  {:else}
    <p class="text-xs text-text-muted">{m.settings_balloon_defaults_hint()}</p>
    <BalloonStyleFields {style} onchange={setStyle} />
  {/if}
</div>
