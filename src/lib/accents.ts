// The accent colours on offer. The list itself is the backend's (it refuses any other colour), so the window
// reads the same file instead of keeping a copy that could drift.
import list from "../../src-tauri/crates/core/data/accents.json";

export type Accent = { name: string; value: string };

export const ACCENTS: Accent[] = list;

const first = ACCENTS[0];
if (!first) throw new Error("accents.json lists no colours.");
/** The first colour is the default, and the one the stylesheet starts with. */
export const DEFAULT_ACCENT = first.value;
