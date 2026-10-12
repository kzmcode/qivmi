// Helpers around generated bindings.
import type { CmdError, Result } from "../bindings";

export class ApiError extends Error {
  kind: string;
  constructor(e: CmdError) {
    super(e.message);
    this.kind = e.kind;
  }
}

/** Unwrap a tauri-specta Result, throwing ApiError on error. */
export async function unwrap<T>(p: Promise<Result<T, CmdError>>): Promise<T> {
  const r = await p;
  if (r.status === "error") throw new ApiError(r.error);
  return r.data;
}

export { commands, events } from "../bindings";
export type * from "../bindings";
