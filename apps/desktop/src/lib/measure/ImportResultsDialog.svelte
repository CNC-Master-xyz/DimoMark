<script lang="ts">
  /**
   * The dialog of "Import results" (FR-MEA-04, A.4): the file as Rust read it, how it is laid
   * out (suggested from the header row, or a saved mapping), what to do with cells that hold a
   * result already, and the preview Rust computes for every change. Nothing is decided here:
   * the matching, the number reading and the conflicts are Rust's (rule 2). The project changes
   * only with the Import button, as one undo step.
   */
  import AppDialog from "$lib/components/AppDialog.svelte";
  import ErrorDetails from "$lib/components/ErrorDetails.svelte";
  import { commandErrorMessage, errorDetail } from "$lib/errors";
  import { m, resultFileText } from "$lib/i18n";
  import type {
    DecimalSign,
    ImportIssueReason,
    ImportLayout,
    MappingProblem,
    ResultValue,
  } from "$lib/ipc/bindings";
  import { measureUi } from "./measure-ui.svelte";
  import { projectStore } from "$lib/stores/project.svelte";
  import { resultImport, type ResultImportStore } from "$lib/stores/result-import.svelte";
  import { buttonClass, fieldClass } from "$lib/ui/fields";
  import { columnChoices, columnLabel } from "./import-columns";

  /** The store of the app; a test passes its own. */
  let { store = resultImport }: { store?: ResultImportStore } = $props();

  const select = fieldClass("min-w-40");
  const label = "flex flex-col gap-0.5 text-xs text-text-muted";
  /** Issues and conflicts shown; Rust lists more, the dialog shows the first few. */
  const SHOWN = 8;

  const mapping = $derived(store.mapping);
  const file = $derived(store.file);
  const preview = $derived(store.preview);
  const columns = $derived(file?.columns ?? 0);
  const rowsLayout = $derived(mapping?.layout === "characteristic_rows");
  /** A QIF document describes itself: no mapping to choose (FR-MEA-05). */
  const qif = $derived(file?.kind === "qif");

  // A closed project leaves nothing to import into.
  $effect(() => {
    if (!projectStore.isOpen && store.open) {
      void store.close();
    }
  });

  const PROBLEMS: Record<MappingProblem, () => string> = {
    empty_file: m.import_problem_empty_file,
    no_header_row: m.import_problem_no_header_row,
    header_row_out_of_range: m.import_problem_header_row_out_of_range,
    column_out_of_range: m.import_problem_column_out_of_range,
    same_column: m.import_problem_same_column,
    no_part_columns: m.import_problem_no_part_columns,
    too_many_parts: m.import_problem_too_many_parts,
  };

  const ISSUES: Record<ImportIssueReason, () => string> = {
    unknown_characteristic: m.import_issue_unknown_characteristic,
    not_measured: m.import_issue_not_measured,
    empty_number: m.import_issue_empty_number,
    empty_serial: m.import_issue_empty_serial,
    not_a_number: m.import_issue_not_a_number,
    not_an_attribute: m.import_issue_not_an_attribute,
    duplicate_cell: m.import_issue_duplicate_cell,
    duplicate_serial: m.import_issue_duplicate_serial,
  };

  function delimiterWord(delimiter: string | null): string {
    switch (delimiter) {
      case ";":
        return m.import_delimiter_semicolon();
      case "\t":
        return m.import_delimiter_tab();
      default:
        return m.import_delimiter_comma();
    }
  }

  function fileLine(): string {
    if (file === null) {
      return "";
    }
    const counts = { name: file.name, rows: String(file.rows), columns: String(file.columns) };
    if (file.kind === "qif") {
      return m.import_file_qif({ name: file.name, count: String(Math.max(0, file.rows - 1)) });
    }
    return file.kind === "spreadsheet"
      ? m.import_file_sheet(counts)
      : m.import_file_text({ ...counts, delimiter: delimiterWord(file.delimiter) });
  }

  function valueText(value: ResultValue): string {
    if (value.type === "variable") {
      return value.value;
    }
    return value.value === "ok" ? m.result_ok() : m.result_not_ok();
  }

  function setLayout(layout: ImportLayout): void {
    void store.setMapping({ layout });
  }

  function setColumn(
    field: "characteristic_column" | "first_value_column" | "serial_column" | "value_column",
    event: Event,
  ): void {
    void store.setMapping({ [field]: Number((event.currentTarget as HTMLSelectElement).value) });
  }

  function setLast(event: Event): void {
    const value = (event.currentTarget as HTMLSelectElement).value;
    void store.setMapping({ last_value_column: value === "" ? null : Number(value) });
  }

  function setHeaderRow(event: Event): void {
    const text = (event.currentTarget as HTMLInputElement).value.trim();
    const row = Number(text);
    void store.setMapping({ header_row: text === "" || !(row >= 1) ? null : Math.floor(row) });
  }

  /** Imports and tells the grid what was written. */
  async function importNow(): Promise<void> {
    if ((await store.apply()) && store.done !== null) {
      measureUi.notify(
        m.import_done({
          results: String(store.done.results),
          file: store.done.fileName,
          parts: String(store.done.newParts),
        }),
      );
    }
  }

  let profileName = $state("");

  async function saveProfile(): Promise<void> {
    if (await store.saveProfile(profileName)) {
      profileName = "";
    }
  }

  const issueRows = $derived(preview?.issues.slice(0, SHOWN) ?? []);
  const conflictRows = $derived(preview?.conflict_cells.slice(0, SHOWN) ?? []);
</script>

{#snippet columnSelect(
  text: string,
  field: "characteristic_column" | "first_value_column" | "serial_column" | "value_column",
  current: number,
)}
  <label class={label}>
    {text}
    <select class={select} value={current} onchange={(e) => setColumn(field, e)}>
      {#each columnChoices(columns, current) as c (c)}
        <option value={c}>{columnLabel(c)}</option>
      {/each}
    </select>
  </label>
{/snippet}

<AppDialog
  open={store.open}
  onClose={() => void store.close()}
  title={m.import_title()}
  description={store.refusal === null ? m.import_description() : undefined}
  closeLabel={m.import_close()}
  width="import"
  testid="import-results-dialog"
>
  {#if store.refusal !== null}
    <p class="text-sm text-danger" role="alert">
      <span aria-hidden="true">⚠</span>
      {m.import_refused({ message: resultFileText(store.refusal.reason) })}
    </p>
    <ErrorDetails detail={store.refusal.message} />
  {:else if file !== null && mapping !== null}
    <div class="flex flex-col gap-3 text-sm">
      <section class="flex flex-col gap-1" aria-label={m.import_excerpt()}>
        <p class="text-text-muted" data-testid="import-file">{fileLine()}</p>
        <div class="max-h-40 overflow-auto rounded-md border border-border">
          <table class="w-full border-collapse text-xs" data-testid="import-excerpt">
            <thead class="sticky top-0 bg-surface-muted text-text-muted">
              <tr>
                <th class="px-2 py-0.5 text-right font-normal">#</th>
                {#each [...(file.excerpt[0] ?? []).keys()] as c (c)}
                  <th class="px-2 py-0.5 text-left font-normal">{columnLabel(c)}</th>
                {/each}
              </tr>
            </thead>
            <tbody>
              {#each file.excerpt as row, r (r)}
                <tr class={mapping.header_row === r + 1 ? "bg-hover font-semibold" : ""}>
                  <td class="px-2 py-0.5 text-right text-text-muted">{r + 1}</td>
                  {#each row as cell, c (c)}
                    <td class="max-w-40 truncate px-2 py-0.5 whitespace-nowrap">{cell}</td>
                  {/each}
                </tr>
              {/each}
            </tbody>
          </table>
        </div>
      </section>

      {#if qif}
        <section class="flex flex-col gap-2" aria-label={m.import_mapping()}>
          <p class="text-text-muted" data-testid="import-qif-hint">{m.import_qif_hint()}</p>
          <fieldset class="flex flex-col gap-1">
            <legend class="text-xs text-text-muted">{m.import_policy()}</legend>
            <label class="flex items-center gap-2">
              <input
                type="radio"
                name="import-policy"
                checked={store.policy === "skip"}
                onchange={() => void store.setPolicy("skip")}
              />
              {m.import_policy_skip()}
            </label>
            <label class="flex items-center gap-2">
              <input
                type="radio"
                name="import-policy"
                checked={store.policy === "replace"}
                onchange={() => void store.setPolicy("replace")}
              />
              {m.import_policy_replace()}
            </label>
          </fieldset>
        </section>
      {:else}
        <section class="flex flex-col gap-2" aria-label={m.import_mapping()}>
          <h3 class="font-semibold">{m.import_mapping()}</h3>
          <div class="flex flex-wrap items-end gap-2">
            <label class={label}>
              {m.import_profile()}
              <select
                class={select}
                value={store.profile}
                onchange={(e) => void store.chooseProfile(e.currentTarget.value)}
              >
                <option value="">{m.import_profile_suggested()}</option>
                {#each store.profiles as profile (profile.name)}
                  <option value={profile.name}>{profile.name}</option>
                {/each}
              </select>
            </label>
            {#if store.profile !== ""}
              <button
                type="button"
                class={buttonClass.secondary}
                onclick={() => void store.deleteProfile(store.profile)}
              >
                {m.import_profile_delete()}
              </button>
            {/if}
            <label class={label}>
              {m.import_profile_name()}
              <input
                class={fieldClass("w-44")}
                type="text"
                autocomplete="off"
                spellcheck="false"
                bind:value={profileName}
              />
            </label>
            <button
              type="button"
              class={buttonClass.secondary}
              disabled={profileName.trim() === ""}
              onclick={() => void saveProfile()}
            >
              {m.import_profile_save()}
            </button>
          </div>
          <p class="text-xs text-text-muted">{m.import_profile_hint()}</p>

          <fieldset class="flex flex-col gap-1">
            <legend class="text-xs text-text-muted">{m.import_layout()}</legend>
            <label class="flex items-center gap-2">
              <input
                type="radio"
                name="import-layout"
                checked={rowsLayout}
                onchange={() => setLayout("characteristic_rows")}
              />
              {m.import_layout_rows()}
            </label>
            <label class="flex items-center gap-2">
              <input
                type="radio"
                name="import-layout"
                checked={!rowsLayout}
                onchange={() => setLayout("measurement_rows")}
              />
              {m.import_layout_measurements()}
            </label>
          </fieldset>

          <div class="flex flex-wrap items-end gap-2">
            <label class={label} title={m.import_header_row_hint()}>
              {m.import_header_row()}
              <input
                class={fieldClass("w-20")}
                type="number"
                min="1"
                value={mapping.header_row ?? ""}
                onchange={setHeaderRow}
              />
            </label>
            {@render columnSelect(
              m.import_column_number(),
              "characteristic_column",
              mapping.characteristic_column,
            )}
            {#if rowsLayout}
              {@render columnSelect(
                m.import_column_first(),
                "first_value_column",
                mapping.first_value_column,
              )}
              <label class={label}>
                {m.import_column_last()}
                <select class={select} value={mapping.last_value_column ?? ""} onchange={setLast}>
                  <option value="">{m.import_column_last_end()}</option>
                  {#each columnChoices(columns, mapping.last_value_column) as c (c)}
                    <option value={c}>{columnLabel(c)}</option>
                  {/each}
                </select>
              </label>
            {:else}
              {@render columnSelect(
                m.import_column_serial(),
                "serial_column",
                mapping.serial_column,
              )}
              {@render columnSelect(m.import_column_value(), "value_column", mapping.value_column)}
            {/if}
            <label class={label}>
              {m.import_decimal()}
              <select
                class={select}
                value={mapping.decimal}
                onchange={(e) =>
                  void store.setMapping({ decimal: e.currentTarget.value as DecimalSign })}
              >
                <option value="auto">{m.import_decimal_auto()}</option>
                <option value="point">{m.import_decimal_point()}</option>
                <option value="comma">{m.import_decimal_comma()}</option>
              </select>
            </label>
          </div>

          <fieldset class="flex flex-col gap-1">
            <legend class="text-xs text-text-muted">{m.import_policy()}</legend>
            <label class="flex items-center gap-2">
              <input
                type="radio"
                name="import-policy"
                checked={store.policy === "skip"}
                onchange={() => void store.setPolicy("skip")}
              />
              {m.import_policy_skip()}
            </label>
            <label class="flex items-center gap-2">
              <input
                type="radio"
                name="import-policy"
                checked={store.policy === "replace"}
                onchange={() => void store.setPolicy("replace")}
              />
              {m.import_policy_replace()}
            </label>
          </fieldset>
        </section>
      {/if}

      <section
        class="flex flex-col gap-1"
        aria-label={m.import_preview()}
        data-testid="import-preview"
      >
        <h3 class="font-semibold">{m.import_preview()}</h3>
        {#if preview === null}
          <p class="text-text-muted">…</p>
        {:else if preview.problem !== null}
          <p class="text-danger" role="alert" data-testid="import-problem">
            <span aria-hidden="true">⚠</span>
            {PROBLEMS[preview.problem]()}
          </p>
        {:else}
          <p data-testid="import-counts">
            {m.import_counts({
              matched: String(preview.matched_rows),
              unmatched: String(preview.unmatched_rows),
              invalid: String(preview.invalid_values),
            })}
          </p>
          <p data-testid="import-conflicts">
            {m.import_conflicts({
              conflicts: String(preview.conflicts),
              unchanged: String(preview.unchanged),
            })}
          </p>
          <p class="font-semibold" data-testid="import-will">
            {preview.results === 0
              ? m.import_nothing()
              : m.import_will({
                  results: String(preview.results),
                  parts: String(preview.new_parts.length),
                })}
          </p>
          {#if preview.new_parts.length > 0}
            <p class="text-xs text-text-muted">
              {m.import_new_parts({
                serials:
                  preview.new_parts.slice(0, SHOWN).join(", ") +
                  (preview.new_parts.length > SHOWN ? " …" : ""),
              })}
            </p>
          {/if}
          {#if conflictRows.length > 0}
            <h4 class="mt-1 text-xs font-semibold text-text-muted">{m.import_conflict_list()}</h4>
            <ul class="text-xs" data-testid="import-conflict-list">
              {#each conflictRows as c, i (i)}
                <li>
                  {m.import_conflict_line({
                    serial: c.serial,
                    number: c.number,
                    row: String(c.row),
                    incoming: valueText(c.incoming),
                    current: valueText(c.current),
                  })}
                </li>
              {/each}
            </ul>
            {#if preview.conflicts > conflictRows.length}
              <p class="text-xs text-text-muted">
                {m.import_issues_more({ count: String(preview.conflicts - conflictRows.length) })}
              </p>
            {/if}
          {/if}
          {#if issueRows.length > 0}
            <h4 class="mt-1 text-xs font-semibold text-text-muted">{m.import_issues()}</h4>
            <ul class="text-xs" data-testid="import-issue-list">
              {#each issueRows as issue, i (i)}
                <li>
                  {m.import_issue_line({
                    row: String(issue.row),
                    column: issue.column === null ? "-" : columnLabel(issue.column),
                    text: issue.text,
                    reason: ISSUES[issue.reason](),
                  })}
                </li>
              {/each}
            </ul>
            {#if preview.issues_total > issueRows.length}
              <p class="text-xs text-text-muted">
                {m.import_issues_more({ count: String(preview.issues_total - issueRows.length) })}
              </p>
            {/if}
          {/if}
        {/if}
        {#if store.error}
          <p class="text-danger" role="alert">
            <span aria-hidden="true">⚠</span>
            {commandErrorMessage(store.error)}
          </p>
          <ErrorDetails detail={errorDetail(store.error)} />
        {/if}
      </section>
    </div>
  {/if}
  {#snippet actions()}
    {#if file !== null}
      <button
        type="button"
        class={buttonClass.primary}
        disabled={!store.canImport}
        data-action="import_results_apply"
        onclick={() => void importNow()}
      >
        {m.import_button()}
      </button>
    {/if}
  {/snippet}
</AppDialog>
