/**
 * The result shape of the generated command functions (`typedError` in `bindings.ts`), for
 * stores that take the commands as an interface so tests can pass fakes (MF F8). The generated
 * file does not export it, so it is declared once here.
 */

import { asCommandError } from "$lib/errors";
import type { CommandError } from "./bindings";

export type Result<T, E = CommandError> = { status: "ok"; data: T } | { status: "error"; error: E };

/**
 * Calls a command and gives every failure the shape of a refusal: an error Rust answered, a
 * failed argument conversion and a thrown error (no Tauri, a broken channel) all come back as
 * `{ status: "error" }` with a `CommandError`. The one place stores wrap a command call.
 */
export async function callCommand<T>(action: () => Promise<Result<T>>): Promise<Result<T>> {
  try {
    const result = await action();
    return result.status === "ok"
      ? result
      : { status: "error", error: asCommandError(result.error) };
  } catch (e) {
    return { status: "error", error: asCommandError(e) };
  }
}
