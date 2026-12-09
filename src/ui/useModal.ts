import { useEffect, useRef, type RefObject } from "react";

const FOCUSABLE = [
  "a[href]",
  "button:not([disabled])",
  "input:not([disabled])",
  "select:not([disabled])",
  "textarea:not([disabled])",
  '[tabindex]:not([tabindex="-1"])',
].join(",");

/** Open dialogs and panels, bottom first. Only the top one answers Tab and Escape. */
const stack: HTMLElement[] = [];

function syncBackground() {
  // Everything behind a dialog is out of reach of the keyboard and of screen readers, not just dimmed.
  const root = document.getElementById("root");
  if (root) root.inert = stack.length > 0;
}

function focusablesIn(root: HTMLElement): HTMLElement[] {
  return [...root.querySelectorAll<HTMLElement>(FOCUSABLE)].filter((el) => el.getClientRects().length > 0);
}

type Options = {
  /** Escape was pressed while this is the top dialog. Leave out for a dialog that can't be dismissed. */
  onEscape?: () => void;
  /** What gets focus when it opens. Without this the dialog itself does, so a screen reader reads its title. */
  initial?: RefObject<HTMLElement | null>;
};

/**
 * Makes an element behave as a modal: focus moves into it and stays there (Tab cycles inside), Escape goes to the
 * top dialog only, and when it closes focus returns to whatever had it before.
 */
export function useModal(ref: RefObject<HTMLElement | null>, { onEscape, initial }: Options = {}) {
  // The dashboard re-renders every second; keep the latest callback without re-running the effect.
  const escape = useRef(onEscape);
  escape.current = onEscape;

  useEffect(() => {
    const root = ref.current;
    if (!root) return;
    const before = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    stack.push(root);
    syncBackground();
    (initial?.current ?? root).focus();

    const onKey = (e: KeyboardEvent) => {
      if (stack[stack.length - 1] !== root) return;
      if (e.key === "Escape") {
        if (escape.current) {
          e.stopPropagation();
          escape.current();
        }
        return;
      }
      if (e.key !== "Tab") return;
      const items = focusablesIn(root);
      const active = document.activeElement;
      if (items.length === 0) {
        e.preventDefault();
        root.focus();
      } else if (!root.contains(active)) {
        e.preventDefault();
        items[0].focus();
      } else if (e.shiftKey && (active === items[0] || active === root)) {
        e.preventDefault();
        items[items.length - 1].focus();
      } else if (!e.shiftKey && active === items[items.length - 1]) {
        e.preventDefault();
        items[0].focus();
      }
    };
    document.addEventListener("keydown", onKey);

    return () => {
      document.removeEventListener("keydown", onKey);
      const at = stack.lastIndexOf(root);
      if (at >= 0) stack.splice(at, 1);
      syncBackground();
      if (before?.isConnected) before.focus();
    };
    // Runs once per opening: the element and its initial focus don't change while it is open.
  }, []);
}
