/**
 * Keys of the review queue and card (A.10, FR-REV-04). The review area is a focus scope
 * (`shortcuts.ts`): while the queue or the card has the focus the window runs only `app` keys,
 * and the area passes its own key presses here. Each key runs the command of the registry that
 * names its action, so key, ribbon button and tooltip share one disabled state (T3.15).
 */

import { commandForShortcut, runCommand } from "$lib/commands.svelte";
import { isMacPlatform, matchShortcut, type KeyInput } from "$lib/shortcuts";

/** Text fields keep every key; buttons and links keep Enter, Space and Delete. */
function keepsKey(target: EventTarget | null, key: string): boolean {
  if (!(target instanceof HTMLElement)) {
    return false;
  }
  if (target.isContentEditable || target.closest("input, select, textarea") !== null) {
    return true;
  }
  return (
    (key === "Enter" || key === " " || key === "Delete") &&
    target.closest("button, a, summary") !== null
  );
}

/**
 * Runs the review shortcut of a key press in the queue, the card or on the drawing of the
 * Review tab. Returns whether the key is a review key, also when its command is disabled (Enter
 * without an entry, Delete on a rejected one): the caller then prevents the default, so the key
 * never falls through to the drawing shortcut it shares (Delete removing selected balloons).
 */
export function runReviewKey(
  event: KeyInput & { target: EventTarget | null; isComposing?: boolean },
  mac: boolean = isMacPlatform(),
): boolean {
  if (event.isComposing === true || keepsKey(event.target, event.key)) {
    return false;
  }
  const shortcut = matchShortcut(event, mac, "review");
  const id = shortcut === null ? undefined : commandForShortcut(shortcut.action);
  if (id === undefined) {
    return false;
  }
  runCommand(id);
  return true;
}
