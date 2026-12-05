<script lang="ts">
  /**
   * The editor of one profile of the library (FR-SET-01, FR-SET-02): name, numbering, balloon
   * style, tolerance defaults, classification markers and report templates. The fields are the
   * ones of the project dialogs (`NumberingFields`, `BalloonStyleFields`, `DecimalRulesFields`),
   * shown for a profile in the library instead of the open project. Nothing is stored until
   * Save; Rust checks the profile and the name (`save_profile`) and the refusal is shown here.
   * The general tolerance is chosen from the designations Rust lists for this build.
   */
  import { commandErrorMessage, errorDetail } from "$lib/errors";
  import { buttonClass, fieldClass } from "$lib/ui/fields";
  import AppDialog from "$lib/components/AppDialog.svelte";
  import BalloonStyleFields from "$lib/components/BalloonStyleFields.svelte";
  import DecimalRulesFields from "$lib/components/DecimalRulesFields.svelte";
  import ErrorDetails from "$lib/components/ErrorDetails.svelte";
  import NumberingFields from "$lib/components/NumberingFields.svelte";
  import { m } from "$lib/i18n";
  import type { CommandError, Profile } from "$lib/ipc/bindings";
  import { templateLabel } from "$lib/profile-labels";
  import { profileStore as appProfiles, type ProfileStore } from "$lib/stores/profiles.svelte";
  import { untrack } from "svelte";

  interface Props {
    /** The profile store; the app's by default, a fake in tests. */
    profiles?: ProfileStore;
  }

  let { profiles = appProfiles }: Props = $props();

  const editing = $derived(profiles.editing);
  const choices = $derived(profiles.choices);

  /** The copy being edited; filled again each time the dialog opens. */
  let draft = $state<Profile | null>(null);
  let error = $state<CommandError | null>(null);
  let newMarker = $state("");
  let shown: unknown = null;

  $effect(() => {
    const current = editing;
    if (current !== shown) {
      shown = current;
      untrack(() => {
        draft = current === null ? null : structuredClone(current.profile);
        error = null;
        newMarker = "";
        if (current !== null && choices === null) {
          void profiles.load();
        }
      });
    }
  });

  /** The general tolerance choices, plus the stored text when this build does not list it. */
  const generalOptions = $derived.by(() => {
    const listed = choices?.general ?? [];
    const stored = draft?.tolerance.default_general ?? "";
    const known = stored === "" || listed.some((o) => o.text === stored);
    return { listed, unknown: known ? null : stored };
  });
  const generalDraft = $derived(
    generalOptions.listed.find((o) => o.text === draft?.tolerance.default_general)?.draft ?? false,
  );

  function toggleTemplate(name: string, on: boolean): void {
    if (draft === null || choices === null) {
      return;
    }
    // Menu order of this build, then names of other installations, which stay as they are.
    const current = draft.export.templates;
    const kept = current.filter((t) => !choices.templates.includes(t));
    const chosen = choices.templates.filter((t) => (t === name ? on : current.includes(t)));
    draft.export.templates = [...chosen, ...kept];
  }

  function addMarker(): void {
    const marker = newMarker.trim();
    if (draft === null || marker === "" || draft.classification.critical_markers.includes(marker)) {
      return;
    }
    draft.classification.critical_markers = [...draft.classification.critical_markers, marker];
    newMarker = "";
  }

  async function save(): Promise<void> {
    if (draft === null || editing === null) {
      return;
    }
    const profile = $state.snapshot(draft);
    profile.profile.name = profile.profile.name.trim();
    // The store keeps the refusal; show it in the dialog, where the input was made.
    const saved = await profiles.save(editing.id, profile);
    if (saved === undefined) {
      error = profiles.error;
      return;
    }
    profiles.closeEditor();
  }

  const inputClass = fieldClass("w-full");
  const sectionClass = "flex flex-col gap-2 border-t border-border pt-3";
  const headingClass = "font-heading text-sm font-semibold";
  const NONE = "";
</script>

<AppDialog
  open={editing !== null}
  onClose={() => {
    profiles.closeEditor();
  }}
  title={editing?.id === null ? m.profile_editor_new() : m.profile_editor_edit()}
  description={m.profile_editor_hint()}
  closeLabel={m.profile_cancel()}
  width="wide"
  testid="profile-editor"
>
  {#if draft !== null}
    <div class="flex flex-col gap-3 text-sm text-text">
      <label class="flex flex-col gap-1 text-text-muted">
        {m.profile_name()}
        <input
          class={inputClass}
          type="text"
          autocomplete="off"
          data-field="profile-name"
          value={draft.profile.name}
          oninput={(e) => {
            if (draft !== null) {
              draft.profile.name = e.currentTarget.value;
            }
          }}
        />
      </label>

      <section class={sectionClass} aria-labelledby="pe-numbering">
        <h3 id="pe-numbering" class={headingClass}>{m.profile_section_numbering()}</h3>
        <NumberingFields
          values={{ ...draft.numbering }}
          withStrategy
          withLock
          onchange={(change) => {
            if (draft !== null) {
              draft.numbering = { ...draft.numbering, ...change };
            }
          }}
        />
      </section>

      <section class={sectionClass} aria-labelledby="pe-balloon">
        <h3 id="pe-balloon" class={headingClass}>{m.profile_section_balloon()}</h3>
        <BalloonStyleFields
          style={{
            shape: draft.balloon.shape,
            size_mm: draft.balloon.size_mm,
            outline_color: draft.balloon.color,
            leader: draft.balloon.leader,
          }}
          outline={false}
          onchange={(change) => {
            if (draft === null) {
              return;
            }
            const { outline_color, shape, size_mm, leader } = change;
            draft.balloon = {
              shape: shape ?? draft.balloon.shape,
              size_mm: size_mm ?? draft.balloon.size_mm,
              color: outline_color ?? draft.balloon.color,
              leader: leader ?? draft.balloon.leader,
            };
          }}
        />
      </section>

      <section class={sectionClass} aria-labelledby="pe-tolerance">
        <h3 id="pe-tolerance" class={headingClass}>{m.profile_section_tolerance()}</h3>
        <label class="flex flex-wrap items-center gap-2">
          <span class="w-32">{m.tolerance_general()}</span>
          <select
            class={fieldClass()}
            data-field="profile-general"
            value={draft.tolerance.default_general}
            onchange={(e) => {
              if (draft !== null) {
                draft.tolerance.default_general = e.currentTarget.value;
              }
            }}
          >
            <option value={NONE}>{m.tolerance_none()}</option>
            {#each generalOptions.listed as option (option.text)}
              <option value={option.text}>{option.text}</option>
            {/each}
            {#if generalOptions.unknown !== null}
              <option value={generalOptions.unknown}
                >{m.profile_general_unavailable({ text: generalOptions.unknown })}</option
              >
            {/if}
          </select>
          {#if generalDraft}
            <span
              class="rounded-full border border-dashed border-warning px-2 text-[11px] font-semibold text-warning"
              title={m.badge_draft_title()}>{m.badge_draft()}</span
            >
          {/if}
        </label>
        <h4 class="text-xs font-semibold text-text-muted">{m.tolerance_decimal_rules()}</h4>
        <DecimalRulesFields
          rules={draft.tolerance.decimal_rules.map((r) => ({ places: r.places, tolerance: r.tol }))}
          onadd={(rule) => {
            if (
              draft === null ||
              draft.tolerance.decimal_rules.some((r) => r.places === rule.places)
            ) {
              return false;
            }
            draft.tolerance.decimal_rules = [
              ...draft.tolerance.decimal_rules,
              { places: rule.places, tol: rule.tolerance },
            ].sort((a, b) => a.places - b.places);
            return true;
          }}
          onset={(rule) => {
            if (draft !== null) {
              draft.tolerance.decimal_rules = draft.tolerance.decimal_rules.map((r) =>
                r.places === rule.places ? { places: r.places, tol: rule.tolerance } : r,
              );
            }
          }}
          onremove={(places) => {
            if (draft !== null) {
              draft.tolerance.decimal_rules = draft.tolerance.decimal_rules.filter(
                (r) => r.places !== places,
              );
            }
          }}
        />
      </section>

      <section class={sectionClass} aria-labelledby="pe-classification">
        <h3 id="pe-classification" class={headingClass}>{m.profile_section_classification()}</h3>
        <p class="text-xs text-text-muted">{m.profile_markers_hint()}</p>
        <ul class="flex flex-wrap gap-1.5" data-testid="profile-markers">
          {#each draft.classification.critical_markers as marker (marker)}
            <li
              class="flex items-center gap-1 rounded-full border border-border-strong px-2 py-0.5 font-mono"
            >
              {marker}
              <button
                type="button"
                class="rounded px-1 text-text-muted hover:bg-hover"
                aria-label={m.profile_marker_remove({ marker })}
                onclick={() => {
                  if (draft !== null) {
                    draft.classification.critical_markers =
                      draft.classification.critical_markers.filter((x) => x !== marker);
                  }
                }}>✕</button
              >
            </li>
          {/each}
        </ul>
        <form
          class="flex flex-wrap items-center gap-2"
          onsubmit={(e) => {
            e.preventDefault();
            addMarker();
          }}
        >
          <input
            class={fieldClass("w-32 font-mono")}
            type="text"
            maxlength="32"
            autocomplete="off"
            aria-label={m.profile_marker_new()}
            data-field="profile-marker"
            bind:value={newMarker}
          />
          <button type="submit" class={buttonClass.secondary} data-action="add-marker"
            >{m.profile_marker_add()}</button
          >
        </form>
      </section>

      <section class={sectionClass} aria-labelledby="pe-templates">
        <h3 id="pe-templates" class={headingClass}>{m.profile_section_templates()}</h3>
        <p class="text-xs text-text-muted">{m.profile_templates_hint()}</p>
        {#each choices?.templates ?? [] as name (name)}
          <label class="flex items-center gap-2">
            <input
              type="checkbox"
              data-template={name}
              checked={draft.export.templates.includes(name)}
              onchange={(e) => {
                toggleTemplate(name, e.currentTarget.checked);
              }}
            />
            {templateLabel(name)}
          </label>
        {/each}
      </section>

      {#if error !== null}
        <div role="alert" class="text-danger" data-testid="profile-editor-error">
          <p><span aria-hidden="true">⚠</span> {commandErrorMessage(error)}</p>
          <ErrorDetails detail={errorDetail(error)} />
        </div>
      {/if}
    </div>
  {/if}
  {#snippet actions()}
    <button
      type="button"
      class={buttonClass.primary}
      data-action="save-profile"
      disabled={draft === null || profiles.busy}
      onclick={() => void save()}>{m.profile_save()}</button
    >
  {/snippet}
</AppDialog>
