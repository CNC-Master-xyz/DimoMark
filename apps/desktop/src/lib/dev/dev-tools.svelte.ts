/**
 * Developer tools of `tauri dev` (T0.8): dummy balloons and the pan frame time check.
 * Only active when Vite runs in development mode; production builds never show them.
 */

import { commands, type DevStartup } from "$lib/ipc/bindings";
import type { DocumentStore } from "$lib/stores/document.svelte";
import type { ProjectStore } from "$lib/stores/project.svelte";
import type { ViewportStore } from "$lib/stores/viewport.svelte";
import { ACTUAL_SIZE_SCALE, centerOn, type Point } from "$lib/viewport/view-math";
import { runPanCheck, runScrollCheck, type FrameStats } from "./pan-check";
import { runUiScript } from "./ui-script";

/** Resolves after two animation frames, when effects and layout of a change have run. */
function afterLayout(): Promise<void> {
  return new Promise((resolve) => {
    requestAnimationFrame(() => {
      requestAnimationFrame(() => {
        resolve();
      });
    });
  });
}

export const DEV_TOOLS_ENABLED = import.meta.env.DEV;

/**
 * `VITE_DIMO_DEV_TABLE_CHECK=1` in the environment of `pnpm tauri dev`: after the dev startup,
 * scroll the characteristic table and report the frame times (T1.7). Read by Vite, so no Rust
 * change is needed.
 */
const TABLE_CHECK = DEV_TOOLS_ENABLED && import.meta.env.VITE_DIMO_DEV_TABLE_CHECK === "1";

/** Longest wait for the first tiles of an opened drawing before a UI script starts. */
const FIRST_TILES_WAIT_MS = 20000;

/**
 * Resolves once a tile of the drawing is shown, or after `ms`. Right after a build the first
 * render is slow (PDFium start, empty tile cache, a loaded machine), MF F8.
 */
async function firstTiles(ms: number): Promise<void> {
  for (let waited = 0; waited < ms; waited += 50) {
    if (document.querySelector("img.tile.loaded") !== null) {
      return;
    }
    await new Promise((resolve) => setTimeout(resolve, 50));
  }
}

/** Balloon count of NFR-PERF-02. */
export const DEFAULT_BALLOON_COUNT = 500;

export class DevToolsStore {
  balloons = $state(false);
  count = $state(DEFAULT_BALLOON_COUNT);
  /** Fixed balloon anchors from `DIMO_DEV_ANCHORS`; empty for random positions. */
  anchors = $state<Point[]>([]);
  running = $state(false);
  result = $state<FrameStats | null>(null);
  /** Result of the last table scroll check. */
  tableResult = $state<FrameStats | null>(null);
  /** Scroll element of the characteristic table, set by the table while it is shown. */
  tableScroller: HTMLElement | null = null;
  /**
   * Times in ms from a cell commit in the measurement grid to the first frame with Rust's new
   * verdicts (T3.5 large project check), in order; the UI script report prints their mean.
   */
  commitTimes: number[] = [];

  /** Number of dummy balloons on each sheet: one per anchor when anchors are set. */
  get shownCount(): number {
    if (!this.balloons) {
      return 0;
    }
    return this.anchors.length > 0 ? Math.min(this.count, this.anchors.length) : this.count;
  }

  /**
   * Applies the startup settings from the `DIMO_DEV_*` environment variables of the Rust
   * process: open a drawing or project (and run the dev script), show balloons, run the pan
   * check.
   */
  async startup(
    projects: ProjectStore,
    documents: DocumentStore,
    viewport: ViewportStore,
  ): Promise<void> {
    let startup: DevStartup;
    try {
      const result = await commands.devStartup();
      if (result.status === "error") {
        projects.report(result.error);
        return;
      }
      startup = result.data;
    } catch {
      return; // Outside Tauri, for example in a plain browser.
    }
    if (startup.balloons > 0) {
      this.count = startup.balloons;
      this.balloons = true;
    }
    this.anchors = startup.anchors.map((p) => ({ x: p.x ?? 0, y: p.y ?? 0 }));
    const opened = startup.project?.snapshot ?? null;
    if (startup.project) {
      // The events of the open and the script may still be on their way; this is the result.
      projects.load(startup.project);
      documents.setSheet(startup.sheet);
    }
    const view = startup.view;
    if (view && opened) {
      // Wait until the viewport has fitted the new sheet, then replace the fit.
      await afterLayout();
      viewport.set(
        centerOn(
          { x: view.center.x ?? 0, y: view.center.y ?? 0 },
          ((view.percent ?? 100) / 100) * ACTUAL_SIZE_SCALE,
          viewport.size,
          viewport.rotation,
        ),
      );
    }
    if (startup.pan_check && opened) {
      // Let the first tiles arrive before measuring.
      await new Promise((resolve) => setTimeout(resolve, 2000));
      await this.measurePan(viewport);
    }
    if (TABLE_CHECK && opened) {
      await new Promise((resolve) => setTimeout(resolve, 2000));
      await this.measureTableScroll();
    }
    if (startup.ui_script !== null) {
      // Let the first tiles arrive, so captures show the drawing. Without `DIMO_DEV_OPEN` the
      // script runs on whatever project the app restored (crash recovery check). The line
      // before the wait shows whether the page was hidden when a run stalls; debug runs with a
      // UI script turn off background throttling, see `keep_scripted_window_running` (dev.rs).
      await commands
        .devLog(`script queued, page ${document.visibilityState}`)
        .catch(() => undefined);
      if (opened) {
        await firstTiles(FIRST_TILES_WAIT_MS);
      }
      await new Promise((resolve) => setTimeout(resolve, 2000));
      await runUiScript(startup.ui_script);
    }
  }

  /**
   * Scrolls the characteristic table top to bottom and back and reports the frame times to the
   * `tauri dev` terminal (the report says "0 balloons"; the viewport size is the table's).
   */
  async measureTableScroll(): Promise<void> {
    const element = this.tableScroller;
    if (this.running || element === null) {
      return;
    }
    this.running = true;
    this.tableResult = null;
    try {
      const stats = await runScrollCheck(element);
      this.tableResult = stats;
      await commands
        .devReportFrameTimes({
          balloons: 0,
          frames: stats.frames,
          mean_ms: stats.meanMs,
          p95_ms: stats.p95Ms,
          max_ms: stats.maxMs,
          device_pixel_ratio: window.devicePixelRatio,
          viewport: [element.clientWidth, element.clientHeight],
        })
        .catch(() => undefined);
    } finally {
      this.running = false;
    }
  }

  /** Runs the scripted pan and reports the frame times to the `tauri dev` terminal. */
  async measurePan(viewport: ViewportStore): Promise<void> {
    if (this.running) {
      return;
    }
    this.running = true;
    this.result = null;
    const start = viewport.view;
    try {
      const stats = await runPanCheck((dx, dy) => {
        viewport.view = { ...start, tx: start.tx + dx, ty: start.ty + dy };
      });
      this.result = stats;
      await commands
        .devReportFrameTimes({
          balloons: this.shownCount,
          frames: stats.frames,
          mean_ms: stats.meanMs,
          p95_ms: stats.p95Ms,
          max_ms: stats.maxMs,
          device_pixel_ratio: window.devicePixelRatio,
          viewport: [viewport.size.width, viewport.size.height],
        })
        .catch(() => undefined);
    } finally {
      viewport.view = start;
      this.running = false;
    }
  }
}

export const devTools = new DevToolsStore();
