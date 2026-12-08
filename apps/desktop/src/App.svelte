<script lang="ts">
  import ReportView from "$lib/report/ReportView.svelte";
  import GeneralToleranceOffer from "$lib/components/GeneralToleranceOffer.svelte";
  import ProjectMessages from "$lib/components/ProjectMessages.svelte";
  import Shortcuts from "$lib/components/Shortcuts.svelte";
  import PropertiesPane from "$lib/components/PropertiesPane.svelte";
  import DeleteCharacteristicsDialog from "$lib/components/DeleteCharacteristicsDialog.svelte";
  import ImageEditor from "$lib/components/ImageEditor.svelte";
  import FirstRunDialog from "$lib/components/FirstRunDialog.svelte";
  import GuidePane from "$lib/components/GuidePane.svelte";
  import SetupPane from "$lib/components/SetupPane.svelte";
  import StartScreen from "$lib/components/StartScreen.svelte";
  import UnsavedChangesDialog from "$lib/components/UnsavedChangesDialog.svelte";
  import Viewport from "$lib/components/Viewport.svelte";
  import MeasureView from "$lib/measure/MeasureView.svelte";
  import RevisionCompare from "$lib/revision/RevisionCompare.svelte";
  import RevisionImportDialog from "$lib/revision/RevisionImportDialog.svelte";
  import ReviewCard from "$lib/review/ReviewCard.svelte";
  import ReviewQueue from "$lib/review/ReviewQueue.svelte";
  import FilePage from "$lib/shell/FilePage.svelte";
  import ImportResultsDialog from "$lib/measure/ImportResultsDialog.svelte";
  import ProjectSettingsDialog from "$lib/shell/ProjectSettingsDialog.svelte";
  import ProfileApplyDialog from "$lib/components/ProfileApplyDialog.svelte";
  import ProfileEditorDialog from "$lib/components/ProfileEditorDialog.svelte";
  import StatusBar from "$lib/shell/StatusBar.svelte";
  import TabBar from "$lib/shell/TabBar.svelte";
  import TitleBar from "$lib/shell/TitleBar.svelte";
  import TablePanel from "$lib/table/TablePanel.svelte";
  import { appInfo } from "$lib/stores/app-info.svelte";
  import { documentStore } from "$lib/stores/document.svelte";
  import { exportStore } from "$lib/stores/export.svelte";
  import { projectStore } from "$lib/stores/project.svelte";
  import { profileStore } from "$lib/stores/profiles.svelte";
  import { revisionStore } from "$lib/stores/revisions.svelte";
  import { setupStore } from "$lib/stores/setup.svelte";
  import { view } from "$lib/stores/view.svelte";
  import { viewport } from "$lib/stores/viewport.svelte";
  import { onMount, untrack } from "svelte";
  import { measureUi } from "$lib/measure/measure-ui.svelte";
  import DetectDialog from "$lib/review/DetectDialog.svelte";
  import { detectionStore } from "$lib/stores/detection.svelte";

  /** A.12: the sheet on screen, which the Detect dialog offers to read alone. */
  const shownForDetect = $derived.by(() => {
    const sheet = projectStore.sheets[documentStore.sheet];
    return sheet ? { id: sheet.id, number: documentStore.sheet + 1 } : undefined;
  });
  import { reportTemplates } from "$lib/report/report-templates.svelte";

  /** The Review area shows the drawing with the review queue and card (A.10). */
  const reviewing = $derived(view.current === "review");

  // The row filters of the Measure tab and the open pane tool belong to the project they were
  // set for. The stores that mirror Rust (tolerance tables, numbering preview) follow the
  // project themselves (MF D.8).
  $effect(() => {
    void projectStore.session;
    measureUi.onlyMissing = false;
    measureUi.onlyFailed = false;
    view.paneTool = null;
    untrack(() => {
      // A.20: the revision filter and the comparison belong to the project they were set for.
      revisionStore.tableFilter = "all";
      void revisionStore.closeComparison();
    });
  });

  // A project opened or created from the File page shows its drawing, so work can start
  // at once (ADR 0007, T3.16). Closing a project stays on the File page, which then offers
  // New and Open.
  $effect(() => {
    void projectStore.session;
    untrack(() => {
      if (projectStore.isOpen && view.tab === "file") {
        view.setTab("home");
      }
    });
  });

  // A profile that lists report templates preselects the report on the Report tab (FR-SET-01).
  // Rust maps the template names; the choice stays the user's afterwards.
  profileStore
    .followReport((kind) => {
      if (kind !== null) {
        exportStore.document = kind;
      }
    })
    .follow();

  // The report template set of the user: the remembered choice, and the template a profile
  // names (A.22, FR-EXP-07).
  reportTemplates.follow();

  onMount(() => {
    void appInfo.load();
    const stops: (() => void)[] = [];
    let unmounted = false;
    void (async () => {
      try {
        // Listen to the project events first, then fetch the state, so nothing is missed.
        stops.push(await projectStore.connect());
        stops.push(await exportStore.connect());
        stops.push(await revisionStore.connect());
        stops.push(await detectionStore.connect());
      } catch {
        return; // Outside Tauri, for example in a plain browser.
      }
      if (unmounted) {
        stops.forEach((stop) => {
          stop();
        });
        return;
      }
      // Development builds only: the dev tools are loaded here and nowhere else at startup,
      // so production bundles hold none of their code (T0.8, MF F8).
      if (import.meta.env.DEV) {
        const { devTools } = await import("$lib/dev/dev-tools.svelte");
        await devTools.startup(projectStore, documentStore, viewport);
      }
    })();
    return () => {
      unmounted = true;
      stops.forEach((stop) => {
        stop();
      });
    };
  });
</script>

<!-- The office-style shell of ADR 0007: title bar, tabs with one ribbon row, the work area and
     the status bar. -->
<div class="flex h-full flex-col">
  <TitleBar />
  <TabBar />
  <ProjectMessages />
  <!-- The work area, and on its right the guided example while it is shown (R.8). It stays
       next to every area but the File page, so its steps on the Measure and Report tabs can be
       followed. -->
  <div class="flex min-h-0 flex-1">
    <div class="flex min-h-0 min-w-0 flex-1 flex-col">
      <!-- The drawing stays mounted while another area is shown, so tiles, zoom and table
       scrolling are kept. Hidden panes stay mounted for the same reason. Without a project the
       start screen covers it (T3.17); the drawing keeps its size underneath. The Review area
       (A.10) shows the same drawing with the review queue below it and the review card on its
       right. -->
      <div
        class="relative flex min-h-0 flex-1"
        style:display={view.current === "drawing" || reviewing ? null : "none"}
      >
        {#if !projectStore.isOpen}
          <div class="absolute inset-0 z-40 flex">
            <StartScreen />
          </div>
        {/if}
        <div class="relative flex min-w-0 flex-1 flex-col" inert={!projectStore.isOpen}>
          <GeneralToleranceOffer
            class="absolute top-14 left-1/2 z-30 w-[min(40rem,calc(100%-2rem))] -translate-x-1/2 shadow-lg"
            confirmation={false}
          />
          <Viewport />
          <div class="contents" style:display={view.showTable && !reviewing ? null : "none"}>
            <TablePanel />
          </div>
          {#if reviewing && projectStore.isOpen}
            <ReviewQueue />
          {/if}
        </div>
        <!-- A.20: the comparison of two drawing revisions covers the drawing while open. -->
        <RevisionCompare />
        <!-- The setup pane of a new project takes the place of the properties pane (decision 23). -->
        <div class="contents" style:display={reviewing ? "none" : null}>
          <SetupPane sheetCount={projectStore.sheets.length} />
        </div>
        <div
          class="contents"
          style:display={view.showSidePanel && !setupStore.visible && !reviewing ? null : "none"}
          inert={!projectStore.isOpen}
        >
          <PropertiesPane />
        </div>
        {#if reviewing && projectStore.isOpen}
          <ReviewCard />
        {/if}
      </div>
      {#if view.current === "measure"}
        <MeasureView />
      {:else if view.current === "export"}
        <ReportView />
      {:else if view.current === "file"}
        <FilePage />
      {/if}
    </div>
    {#if view.current !== "file"}
      <GuidePane />
    {/if}
  </div>
  <StatusBar />
</div>
<Shortcuts />
<UnsavedChangesDialog />
<DeleteCharacteristicsDialog />
<ProjectSettingsDialog />
<ImportResultsDialog />
<ProfileApplyDialog />
<ProfileEditorDialog />
<ImageEditor />
<RevisionImportDialog />
<FirstRunDialog />
<DetectDialog shown={shownForDetect} sheetCount={projectStore.sheets.length} />
