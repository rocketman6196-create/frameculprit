/** A backend command that failed. `shown` says whether the user has already been told (by a toast). */
export class BackendError extends Error {
  readonly command: string;
  readonly shown: boolean;

  constructor(command: string, message: string, shown: boolean) {
    super(message);
    this.name = "BackendError";
    this.command = command;
    this.shown = shown;
  }

  /** Just the message, so `String(error)` reads the way the backend wrote it. */
  override toString(): string {
    return this.message;
  }
}

/** The readable part of anything that was thrown. The backend rejects with plain strings written for the user. */
export function errorText(e: unknown): string {
  if (typeof e === "string") return e.trim() || "Something went wrong.";
  if (e instanceof Error) return e.message.trim() || e.name;
  if (e && typeof e === "object" && "message" in e && typeof e.message === "string") return e.message;
  try {
    return JSON.stringify(e) ?? "Something went wrong.";
  } catch {
    return "Something went wrong.";
  }
}

/**
 * For a click handler that has nothing more to do when its command fails: `call()` in `backend.ts` has already
 * shown the message and written it to the log, so the rejection ends here instead of reaching the console.
 */
export function reported(): void {}

const WINDOW_MS = 60_000;
const MAX_PER_WINDOW = 20;

/** Lets at most `MAX_PER_WINDOW` messages through per minute, so a failing 1 Hz loop can't flood the log file. */
export function rateLimiter(now: () => number = Date.now) {
  let started = 0;
  let count = 0;
  return (): boolean => {
    const t = now();
    if (t - started >= WINDOW_MS) {
      started = t;
      count = 0;
    }
    count += 1;
    return count <= MAX_PER_WINDOW;
  };
}
