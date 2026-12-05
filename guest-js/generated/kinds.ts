// AUTO-GENERATED from src/error.rs (`Error::KINDS`) and src/codegen/limits.rs by `pnpm codegen`. Do not edit.

/** The stable `"<Kind>: "` prefix of a plugin error (`Error::kind()` in Rust). */
export type WidgetErrorKind = "Unsupported" | "Invalid" | "UnknownControl" | "ControlShapeChanged" | "Error";

export const WIDGET_ERROR_KINDS: readonly WidgetErrorKind[] = ["Unsupported", "Invalid", "UnknownControl", "ControlShapeChanged", "Error"];

/** A desktop source fetch status (`sourceError`, `refreshWidgetSource`): an event value, not an error. */
export type SourceStatus = "started" | "not-due" | "throttled" | "no-source" | "secret-missing" | "secret-host-not-allowed" | "fetch-failed";
