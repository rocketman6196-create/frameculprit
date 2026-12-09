import { useEffect, useLayoutEffect, useRef, useState, type FocusEvent, type MouseEvent } from "react";
import { useStore } from "../lib/store";

/**
 * Props that attach an explanation to any element: a tooltip on hover, and on focus where the element can take
 * focus anyway (a button). It doesn't make the element a tab stop: a card full of numbers would otherwise put a
 * dozen stops between you and the next button. A screen reader gets the same text as the element's description.
 */
export function hint(text: string) {
  const show = (e: MouseEvent<HTMLElement> | FocusEvent<HTMLElement>) =>
    useStore.getState().setTooltip({ text, rect: e.currentTarget.getBoundingClientRect() });
  const hide = () => useStore.getState().setTooltip(null);
  return {
    "data-hint": "",
    "aria-description": text,
    onMouseEnter: show,
    onMouseLeave: hide,
    onFocus: show,
    onBlur: hide,
  };
}

const MARGIN = 8;

export function TooltipLayer() {
  const tooltip = useStore((s) => s.tooltip);
  const ref = useRef<HTMLDivElement>(null);
  const [pos, setPos] = useState<{ left: number; top: number } | null>(null);

  useLayoutEffect(() => {
    if (!tooltip || !ref.current) {
      setPos(null);
      return;
    }
    const tip = ref.current.getBoundingClientRect();
    const { rect } = tooltip;
    // Prefer below the element, flip above if it would leave the window; clamp horizontally.
    let top = rect.bottom + MARGIN;
    if (top + tip.height > window.innerHeight - MARGIN) top = rect.top - tip.height - MARGIN;
    let left = rect.left + rect.width / 2 - tip.width / 2;
    left = Math.max(MARGIN, Math.min(left, window.innerWidth - tip.width - MARGIN));
    setPos({ left, top });
  }, [tooltip]);

  // A tooltip points at where its element was; once the page scrolls or Escape is pressed it's in the way.
  useEffect(() => {
    if (!tooltip) return;
    const hide = () => useStore.getState().setTooltip(null);
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && hide();
    window.addEventListener("scroll", hide, true);
    window.addEventListener("keydown", onKey);
    return () => {
      window.removeEventListener("scroll", hide, true);
      window.removeEventListener("keydown", onKey);
    };
  }, [tooltip]);

  if (!tooltip) return null;
  return (
    // Hidden from screen readers: the element carries the same text as its description.
    <div ref={ref} className="tooltip" aria-hidden="true" style={pos ? { left: pos.left, top: pos.top } : { left: -9999, top: -9999 }}>
      {tooltip.text}
    </div>
  );
}
