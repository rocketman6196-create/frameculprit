import { create } from "zustand";

export type ToastKind = "error" | "warn" | "info" | "success";

export type Toast = {
  id: number;
  kind: ToastKind;
  text: string;
  /** How many times the same message arrived while it was showing. */
  count: number;
  /** Stays until dismissed. For things the user has to know, like settings that couldn't be read. */
  sticky: boolean;
};

export const MAX_TOASTS = 4;

/** How long each kind stays on screen. Problems stay long enough to read twice. */
export const TOAST_MS: Record<ToastKind, number> = { error: 9000, warn: 9000, info: 6000, success: 3500 };

/**
 * Adds a message to the stack. A repeat of one already showing counts up instead of stacking, and when the stack
 * is full the oldest message that isn't sticky makes room.
 */
export function addToast(list: Toast[], next: Omit<Toast, "count">): Toast[] {
  const same = list.find((t) => t.kind === next.kind && t.text === next.text);
  if (same) {
    // A new id restarts its timer.
    return list.map((t) => (t === same ? { ...t, id: next.id, count: t.count + 1, sticky: t.sticky || next.sticky } : t));
  }
  const all = [...list, { ...next, count: 1 }];
  while (all.length > MAX_TOASTS) {
    const drop = all.findIndex((t, i) => !t.sticky && i < all.length - 1);
    all.splice(drop >= 0 ? drop : 0, 1);
  }
  return all;
}

type ToastState = { toasts: Toast[] };

export const useToasts = create<ToastState>(() => ({ toasts: [] }));

let nextId = 1;

function show(kind: ToastKind, text: string, sticky = false) {
  const clean = text.trim();
  if (!clean) return;
  useToasts.setState((s) => ({ toasts: addToast(s.toasts, { id: nextId++, kind, text: clean, sticky }) }));
}

export const toast = {
  error: (text: string) => show("error", text),
  warn: (text: string, opts: { sticky?: boolean } = {}) => show("warn", text, opts.sticky),
  info: (text: string) => show("info", text),
  success: (text: string) => show("success", text),
};

export function dismissToast(id: number) {
  useToasts.setState((s) => ({ toasts: s.toasts.filter((t) => t.id !== id) }));
}
