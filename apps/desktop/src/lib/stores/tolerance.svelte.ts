/**
 * Tolerance settings, explanations, re-interpretation and history (T2.8, FR-TOL-07, FR-TOL-08,
 * FR-CHR-10). Rust owns every rule (ADR 0001): it lists the tables and their classes, checks
 * imported tables, builds explanations in the UI language, re-interprets characteristics and
 * sets the shorter leg of an angle (T2.9a, `set_shorter_leg`). After the general tolerance
 * changed, Rust lists the characteristics it would update and updates them on request (T3.13,
 * M3 decision 22). This store only asks and sends commands; settings change with the undoable
 * `update_tolerance_settings`, `add_decimal_rule` and `remove_decimal_rule` commands, each
 * carrying only what changed (MF F4).
 */

import {
  commands,
  type CharId,
  type Command,
  type CommandError,
  type DecimalPlaceRule,
  type GeneralOffer,
  type Language,
  type HistoryEntry,
  type LegOutcome,
  type LegSet,
  type Patch,
  type Project,
  type ProjectPatched,
  type Reinterpreted,
  type SettingsUpdated,
  type TableImport,
  type TableImportReason,
  type Unit,
  type ToleranceField,
  type ToleranceSettings,
  type ToleranceTableInfo,
} from "$lib/ipc/bindings";
import { untrack } from "svelte";
import { Followed } from "./follow.svelte";
import { projectStore } from "./project.svelte";
import { callCommand, type Result } from "$lib/ipc/result";

/** The tolerance commands. The generated `commands` in the app, fakes in tests. */
export interface ToleranceApi {
  toleranceTables(): Promise<Result<ToleranceTableInfo[]>>;
  explainCharacteristic(id: CharId, language: Language): Promise<Result<string | null>>;
  characteristicHistory(id: CharId): Promise<Result<HistoryEntry[]>>;
  reinterpretCharacteristics(ids: CharId[]): Promise<Result<Reinterpreted>>;
  importToleranceTable(): Promise<Result<TableImport>>;
  setShorterLeg(id: CharId, leg: string | null): Promise<Result<LegSet>>;
  shorterLegUnit(id: CharId): Promise<Result<Unit>>;
  updateToleranceSettings(values: ToleranceField[]): Promise<Result<SettingsUpdated>>;
  applyGeneralTolerance(): Promise<Result<Reinterpreted>>;
}

/** What the store needs of the project: its state, the command path and patch results. */
export interface ToleranceProject {
  readonly project: Project | null;
  /** Session of the open project; another project raises it. */
  readonly session: number;
  /** Revision of the open project; every applied patch raises it. */
  readonly revision: number;
  execute(command: Command): Promise<Patch | undefined>;
  /** Runs an edit whose command Rust builds, in turn with the other edits. */
  editWith<T>(
    send: () => Promise<Result<T>>,
    patchedOf: (answer: T) => ProjectPatched | null,
  ): Promise<T | undefined>;
  /** The same, the refusal coming back in the result for this store to show. */
  attemptWith<T>(
    send: () => Promise<Result<T>>,
    patchedOf: (answer: T) => ProjectPatched | null,
  ): Promise<Result<T>>;
}

/** A refused table file: the reason, the line if known, and Rust's diagnostic message. */
export interface ImportRefusal {
  reason: TableImportReason;
  line: number | null;
  message: string;
}

export class ToleranceStore {
  /** Shipped and custom tables the settings can name, from Rust. */
  tables = $state.raw<readonly ToleranceTableInfo[]>([]);
  /** Why the last table import was refused, `null` after a good one. */
  importRefusal = $state.raw<ImportRefusal | null>(null);
  /** The table imported last, for a confirmation line. */
  imported = $state<string | null>(null);
  /** True if `imported` was in the project already, byte for byte: nothing changed. */
  importUnchanged = $state(false);
  /** Counts of the last re-interpretation, for a status line. */
  lastReinterpretation = $state.raw<Reinterpreted | null>(null);
  error = $state.raw<CommandError | null>(null);
  busy = $state(false);
  /** The characteristic whose typed shorter leg Rust refused last, and why (T2.9a). */
  legError = $state.raw<{ id: CharId; error: CommandError } | null>(null);
  /** What the last shorter leg did with the limits of that characteristic (T2.9a). */
  legOutcome = $state.raw<{ id: CharId; outcome: LegOutcome } | null>(null);
  /**
   * How many characteristics Rust would give the new general tolerance, offered after the
   * general tolerance changed (M3 decision 22), and whether the general tolerance was removed
   * (the update then takes the previous one away); `null` when there is no offer. The offer
   * holds only for the project revision it was counted on: undo, redo or any other change
   * withdraws it, so the number shown is always the number Update changes.
   */
  get generalOffer(): { count: number; removing: boolean } | null {
    const offer = this.#offer;
    return offer !== null && offer.revision === this.#project.revision ? offer : null;
  }
  #offer = $state.raw<{ count: number; removing: boolean; revision: number } | null>(null);
  /** How many characteristics the last accepted offer updated, for a confirmation line. */
  generalUpdated = $state<number | null>(null);

  readonly #api: ToleranceApi;
  readonly #project: ToleranceProject;
  /**
   * The table list follows the project (MF D.8): another project, or tolerance settings that
   * changed (an import, an undo), make it stale. Not every patch does.
   */
  readonly #tableList: Followed<true, Result<ToleranceTableInfo[]>>;
  /**
   * The tolerance settings object of the project. A patch that leaves the settings alone keeps
   * this object, so only a real change of the settings (or a project that opens or closes)
   * reaches what follows it.
   */
  readonly #followedSettings = $derived(this.settings);

  constructor(api: ToleranceApi = commands, project: ToleranceProject = projectStore) {
    this.#api = api;
    this.#project = project;
    this.#tableList = new Followed({
      key: () => {
        void project.session;
        void this.#followedSettings;
        return untrack(() => project.project) === null ? null : true;
      },
      load: () => callCommand(() => api.toleranceTables()),
      deliver: (result) => {
        if (result === null) {
          this.tables = [];
        } else if (result.status === "ok") {
          this.tables = result.data;
        } else {
          this.error = result.error;
        }
      },
    });
  }

  /**
   * Keeps the store in step with the project for as long as the app runs: the table list
   * (see above), and an offer to update characteristics (M3 decision 22) is withdrawn when
   * another project opens, until {@link stopFollowing}. The store of the app window follows
   * from the start; a store a test builds follows only if the test asks.
   */
  follow(): void {
    this.#stop ??= $effect.root(() => {
      this.#tableList.follow();
      $effect(() => {
        void this.#project.session;
        untrack(() => {
          this.declineGeneralUpdate();
        });
      });
    });
  }

  /** Ends {@link follow}. */
  stopFollowing(): void {
    this.#stop?.();
    this.#stop = null;
  }

  #stop: (() => void) | null = null;

  /** The tolerance settings of the open project. */
  get settings(): ToleranceSettings | null {
    return this.#project.project?.settings.tolerance ?? null;
  }

  /** Tables usable as general tolerance: general and custom tables (M2 decision 2). */
  get generalTables(): ToleranceTableInfo[] {
    return this.tables.filter((t) => t.usage !== "fit");
  }

  /** Tables usable as drawing rule: custom tables of the project. */
  get customTables(): ToleranceTableInfo[] {
    return this.tables.filter((t) => t.usage === "custom");
  }

  /**
   * Asks Rust for the tables now; older answers are dropped. A following store does this
   * itself; this is for the moment right after an import and for tests.
   */
  refreshTables(): Promise<void> {
    return this.#tableList.refresh();
  }

  /**
   * Sets single tolerance settings as one undo step (`update_tolerance_settings`); the command
   * carries only these fields, so a fast second edit keeps the first one (T3.18, MF F4). Limits
   * of characteristics do not change. Rust says in its answer whether the general tolerance
   * changed and how many characteristics would follow it, which is offered (M3 decision 22,
   * MF D.6); other edits withdraw an open offer.
   */
  async setSettings(values: ToleranceField[]): Promise<boolean> {
    if (this.settings === null) {
      return false;
    }
    this.#offer = null;
    this.generalUpdated = null;
    const answer = await this.#project.editWith(
      () => this.#api.updateToleranceSettings(values),
      (updated) => updated.patched,
    );
    if (answer === undefined) {
      return false;
    }
    const offer = answer.general_offer;
    this.#offer = offer === null ? null : { ...offer, revision: this.#project.revision };
    return true;
  }

  /** Adds a decimal place rule (`add_decimal_rule`); Rust refuses a second rule for its places. */
  addDecimalRule(rule: DecimalPlaceRule): Promise<boolean> {
    return this.#send({ type: "add_decimal_rule", rule });
  }

  /** Removes the decimal place rule for `places` (`remove_decimal_rule`). */
  removeDecimalRule(places: number): Promise<boolean> {
    return this.#send({ type: "remove_decimal_rule", places });
  }

  /** Changes the tolerance of the rule for `rule.places`: remove and add as one undo step. */
  replaceDecimalRule(rule: DecimalPlaceRule): Promise<boolean> {
    return this.#send({
      type: "batch",
      commands: [
        { type: "remove_decimal_rule", places: rule.places },
        { type: "add_decimal_rule", rule },
      ],
    });
  }

  /** Sends a decimal rule command; it withdraws an open offer of decision 22. */
  async #send(command: Command): Promise<boolean> {
    if (this.settings === null) {
      return false;
    }
    this.#offer = null;
    this.generalUpdated = null;
    return (await this.#project.execute(command)) !== undefined;
  }

  /**
   * Offers the update after a command other than `update_tolerance_settings` changed the
   * general tolerance (a profile was applied, A.13); `null` withdraws the offer. Call it after
   * the patch is applied, so the offer holds for the revision it was counted on.
   */
  offerGeneral(offer: GeneralOffer | null): void {
    this.generalUpdated = null;
    this.#offer = offer === null ? null : { ...offer, revision: this.#project.revision };
  }

  /** Not now: the offer goes away, nothing changes. */
  declineGeneralUpdate(): void {
    this.#offer = null;
  }

  /**
   * Update: Rust gives the characteristics without tolerance or with a general tolerance the
   * current general tolerance, one undo step; limits entered by hand stay.
   */
  async applyGeneralUpdate(): Promise<Reinterpreted | null> {
    if (this.busy) {
      return null;
    }
    this.busy = true;
    try {
      const result = await this.#project.attemptWith(
        () => this.#api.applyGeneralTolerance(),
        (answer) => answer.patched,
      );
      if (result.status === "error") {
        this.error = result.error;
        return null;
      }
      this.error = null;
      this.#offer = null;
      this.generalUpdated = result.data.reinterpreted;
      return result.data;
    } finally {
      this.busy = false;
    }
  }

  /** Lets the user pick a custom table file; Rust reads, checks and stores it. */
  async importTable(): Promise<void> {
    if (this.busy) {
      return;
    }
    this.busy = true;
    try {
      // The command opens a file dialog, so it is asked outside the edit queue: other edits
      // must not wait for the user to pick a file. Only its patch takes its turn in the queue.
      const answer = await callCommand(() => this.#api.importToleranceTable());
      const result = await this.#project.attemptWith(
        () => Promise.resolve(answer),
        (outcome) => (outcome.result === "imported" ? outcome.patched : null),
      );
      if (result.status === "error") {
        this.error = result.error;
        return;
      }
      this.error = null;
      const outcome = result.data;
      switch (outcome.result) {
        case "cancelled":
          break;
        case "unchanged":
          this.importRefusal = null;
          this.imported = `${outcome.table.id} v${String(outcome.table.version)}`;
          this.importUnchanged = true;
          break;
        case "invalid":
          this.imported = null;
          this.importUnchanged = false;
          this.importRefusal = {
            reason: outcome.reason,
            line: outcome.line,
            message: outcome.message,
          };
          break;
        case "imported":
          this.importRefusal = null;
          this.imported = `${outcome.table.id} v${String(outcome.table.version)}`;
          this.importUnchanged = false;
          await this.refreshTables();
          break;
      }
    } finally {
      this.busy = false;
    }
  }

  /** Reads `ids` again with the current settings, one undo step. Manual limits stay. */
  async reinterpret(ids: Iterable<CharId>): Promise<Reinterpreted | null> {
    const list = [...ids];
    if (list.length === 0 || this.busy) {
      return null;
    }
    this.busy = true;
    try {
      const result = await this.#project.attemptWith(
        () => this.#api.reinterpretCharacteristics(list),
        (answer) => answer.patched,
      );
      if (result.status === "error") {
        this.error = result.error;
        return null;
      }
      this.error = null;
      this.lastReinterpretation = result.data;
      return result.data;
    } finally {
      this.busy = false;
    }
  }

  /**
   * Sets the shorter leg of an angle as typed in the sheet unit (T2.9a); empty text removes it.
   * Rust parses it, reads the requirement text again with it (limits entered by hand stay) and
   * stores both as one undo step. Returns false if Rust refused the leg.
   */
  async setShorterLeg(id: CharId, text: string): Promise<boolean> {
    const leg = text.trim() === "" ? null : text;
    const result = await this.#project.attemptWith(
      () => this.#api.setShorterLeg(id, leg),
      (answer) => answer.patched,
    );
    if (result.status === "error") {
      this.legError = { id, error: result.error };
      this.legOutcome = null;
      return false;
    }
    this.legError = null;
    this.legOutcome = { id, outcome: result.data.outcome };
    return true;
  }

  /** The explanation of a characteristic's limits in `language`, `null` without a rule. */
  async explanation(id: CharId, language: Language): Promise<Result<string | null>> {
    return callCommand(() => this.#api.explainCharacteristic(id, language));
  }

  /** The change history of a characteristic, oldest first (FR-CHR-10). */
  async history(id: CharId): Promise<Result<HistoryEntry[]>> {
    return callCommand(() => this.#api.characteristicHistory(id));
  }

  /**
   * The unit Rust reads a newly typed shorter leg of `id` in: the unit of the characteristic's
   * sheet (T2.9a, D-20). Which sheet that is, is Rust's rule (MF F8).
   */
  async legUnit(id: CharId): Promise<Result<Unit>> {
    return callCommand(() => this.#api.shorterLegUnit(id));
  }

  dismiss(): void {
    this.error = null;
    this.importRefusal = null;
    this.imported = null;
    this.importUnchanged = false;
    this.lastReinterpretation = null;
    this.legError = null;
    this.legOutcome = null;
    this.#offer = null;
    this.generalUpdated = null;
  }
}

/** Tolerance state of the app window. It follows the project from the start (MF D.8). */
export const toleranceStore = new ToleranceStore();
toleranceStore.follow();
