import { useLayoutEffect, useRef, useState, type ReactNode } from "react";
import type { Footprint } from "../bindings/Footprint";
import { EXPLAIN } from "../lib/explain";
import { PAGES, shortcutFor, type Page } from "../lib/nav";
import { useStore } from "../lib/store";
import { hint } from "../ui/hint";
import { CheckIcon, GearIcon, HistoryIcon, LayersIcon, LiveIcon, Logo, RecordIcon, ShieldIcon, SlidersIcon } from "../ui/icons";

const ICON: Record<Page, ReactNode> = {
  live: <LiveIcon />,
  background: <LayersIcon />,
  history: <HistoryIcon />,
  tuning: <SlidersIcon />,
  check: <CheckIcon />,
  recording: <RecordIcon />,
  settings: <GearIcon />,
};

/** The menu down the left side. Below 1100 px it folds to icons; each item keeps its name for a screen reader. */
export function NavRail({ footprint }: { footprint: Footprint | null }) {
  const page = useStore((s) => s.page);
  const go = useStore((s) => s.go);
  const problems = useStore((s) => s.setup?.problems ?? 0);
  const tuned = useStore((s) => s.snapshot?.tuning.custom ?? false);
  const recording = useStore((s) => s.snapshot?.clips.recording ?? false);
  const marker = useMarker(page);

  const item = (p: (typeof PAGES)[number]) => {
    // What the badge says, in words: colour and a number alone don't reach everyone.
    const note =
      p.id === "check" && problems > 0
        ? `${problems} to fix`
        : p.id === "tuning" && tuned
          ? "custom settings applied"
          : p.id === "recording" && recording
            ? "recording now"
            : null;
    return (
      <li key={p.id} className={p.id === "settings" ? "rail-last" : undefined}>
        <button
          type="button"
          className="rail-item"
          aria-current={page === p.id ? "page" : undefined}
          aria-label={note ? `${p.label}: ${note}` : p.label}
          aria-keyshortcuts={shortcutFor(p.id).replace("Ctrl", "Control")}
          onClick={() => go(p.id)}
          {...hint(`${p.about} (${shortcutFor(p.id)})`)}
        >
          {ICON[p.id]}
          <span className="rail-label">{p.label}</span>
          {p.id === "check" && problems > 0 && <span className="rail-badge">{problems}</span>}
          {p.id === "tuning" && tuned && <span className="rail-badge dot" />}
          {p.id === "recording" && recording && <span className="rail-badge dot rec" />}
        </button>
      </li>
    );
  };

  return (
    <nav className="rail" aria-label="Pages">
      <div className="rail-brand">
        <Logo />
        <span className="rail-label">FrameCulprit</span>
      </div>

      <ul ref={marker.list} className={marker.at ? "rail-list measured" : "rail-list"}>
        {marker.at && (
          <li
            className="rail-indicator"
            aria-hidden="true"
            style={{ transform: `translateY(${marker.at.top}px)`, height: marker.at.height }}
          />
        )}
        {PAGES.map(item)}
      </ul>

      <div className="rail-foot">
        <span {...hint(EXPLAIN.footprint)}>
          <span className="rail-label">FrameCulprit: </span>
          <span className="mono">{footprint ? footprint.cpuPct.toFixed(1) : "—"}%</span>
          <span className="rail-label"> CPU · </span>
          <span className="mono rail-label">{footprint ? Math.round(footprint.ramMb) : "—"} MB</span>
        </span>
        <span className="rail-safe" {...hint(EXPLAIN.safe)}>
          <ShieldIcon />
          <span className="rail-label">Reads sensors only</span>
        </span>
      </div>
    </nav>
  );
}

/**
 * Where the current page's item sits in the menu, so one marker can slide between items. Measured again when the
 * menu changes size (the window folds it to icons, or Settings moves down). Null until measured: in a test DOM
 * nothing has a size, and the items then mark themselves.
 */
function useMarker(page: Page) {
  const list = useRef<HTMLUListElement>(null);
  const [at, setAt] = useState<{ top: number; height: number } | null>(null);

  useLayoutEffect(() => {
    const ul = list.current;
    if (!ul) return;
    const measure = () => {
      const current = ul.querySelector<HTMLElement>('.rail-item[aria-current="page"]');
      const height = current?.offsetHeight ?? 0;
      const next = current && height > 0 ? { top: current.offsetTop, height } : null;
      setAt((prev) => (prev?.top === next?.top && prev?.height === next?.height ? prev : next));
    };
    measure();
    if (typeof ResizeObserver === "undefined") return;
    const watch = new ResizeObserver(measure);
    watch.observe(ul);
    return () => watch.disconnect();
  }, [page]);

  return { list, at };
}
