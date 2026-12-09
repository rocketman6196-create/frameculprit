import { logUiError } from "./backend";
import { BackendError, errorText } from "./errors";
import { toast } from "./toast";

/** Browser noise that isn't a fault: the observer simply delivers on the next frame. */
const HARMLESS = /ResizeObserver loop/i;

/**
 * Nothing that goes wrong in the window may pass unseen: an error outside React's drawing (an event handler, a
 * timer) or a rejected promise nobody handled is logged and shown.
 */
export function installGlobalErrorHandlers(): void {
  window.addEventListener("error", (e) => {
    if (HARMLESS.test(e.message)) return;
    const where = e.filename ? ` (${e.filename.split("/").pop()}:${e.lineno})` : "";
    logUiError(`uncaught: ${e.message}${where}`);
    toast.error("Something in this window went wrong. If a button stopped working, restart FrameCulprit; the log has the details.");
  });

  window.addEventListener("unhandledrejection", (e) => {
    const reason: unknown = e.reason;
    // A failed command was logged where it failed, and shown unless its caller said it would show it.
    if (reason instanceof BackendError) {
      if (!reason.shown) toast.error(reason.message);
      return;
    }
    const text = errorText(reason);
    logUiError(`unhandled: ${reason instanceof Error && reason.stack ? reason.stack : text}`);
    toast.error(text);
  });
}
