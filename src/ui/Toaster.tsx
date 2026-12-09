import { useEffect, useState } from "react";
import { createPortal } from "react-dom";
import { TOAST_MS, dismissToast, useToasts, type Toast } from "../lib/toast";
import { CloseIcon } from "./icons";

const KIND_LABEL: Record<Toast["kind"], string> = { error: "Problem", warn: "Notice", info: "Note", success: "Done" };

function ToastItem({ toast }: { toast: Toast }) {
  // Reading a message (pointer over it, or keyboard focus inside it) holds it on screen.
  const [held, setHeld] = useState(false);

  useEffect(() => {
    if (toast.sticky || held) return;
    const timer = window.setTimeout(() => dismissToast(toast.id), TOAST_MS[toast.kind]);
    return () => window.clearTimeout(timer);
  }, [toast.id, toast.kind, toast.sticky, held]);

  return (
    <li
      className={`toast ${toast.kind}`}
      // Problems interrupt a screen reader; the rest wait their turn.
      role={toast.kind === "error" ? "alert" : "status"}
      onMouseEnter={() => setHeld(true)}
      onMouseLeave={() => setHeld(false)}
      onFocus={() => setHeld(true)}
      onBlur={() => setHeld(false)}
    >
      <span className="toast-kind">{KIND_LABEL[toast.kind]}</span>
      <span className="toast-text">
        {toast.text}
        {toast.count > 1 && <span className="toast-count"> ×{toast.count}</span>}
      </span>
      <button type="button" className="toast-close" aria-label="Dismiss" onClick={() => dismissToast(toast.id)}>
        <CloseIcon />
      </button>
    </li>
  );
}

/** Short messages in the corner: what failed, what was saved. Each carries a text label, never colour alone. */
export function Toaster() {
  const toasts = useToasts((s) => s.toasts);
  // At the document root: an open dialog makes the rest of the window inert, and a message must stay in reach.
  return createPortal(
    <ol className="toaster" aria-label="Messages">
      {toasts.map((t) => (
        <ToastItem key={`${t.kind}:${t.text}`} toast={t} />
      ))}
    </ol>,
    document.body,
  );
}
