import { useEffect, useRef } from "react";
import { Banner } from "../features/Banner";
import { ClipStrip } from "../features/ClipStrip";
import { KeepDialog } from "../features/KeepDialog";
import { ProfilePanel } from "../features/ProfilePanel";
import { ReportDialog } from "../features/ReportDialog";
import { SessionStrip } from "../features/SessionStrip";
import { UpdateBanner } from "../features/UpdateBanner";
import { pageForShortcut, pageInfo } from "../lib/nav";
import { useSettings, useStore } from "../lib/store";
import { BackgroundPage } from "../pages/BackgroundPage";
import { CheckPage } from "../pages/CheckPage";
import { HistoryPage } from "../pages/HistoryPage";
import { LivePage } from "../pages/LivePage";
import { RecordingPage } from "../pages/RecordingPage";
import { SettingsPage } from "../pages/SettingsPage";
import { TuningPage } from "../pages/TuningPage";
import { ErrorBoundary } from "../ui/ErrorBoundary";
import { TooltipLayer } from "../ui/hint";
import { GameChip } from "./GameChip";
import { NavRail } from "./NavRail";
import { RecordButton } from "./RecordButton";

/** The window once it has started: the menu on the left, and the chosen page with its header on the right. */
export function Shell() {
  const page = useStore((s) => s.page);
  const snapshot = useStore((s) => s.snapshot);
  const accent = useSettings().accent;
  const info = pageInfo(page);
  const heading = useRef<HTMLHeadingElement>(null);
  const scroller = useRef<HTMLElement>(null);
  const first = useRef(true);

  useEffect(() => {
    document.documentElement.style.setProperty("--accent", accent);
  }, [accent]);

  // Ctrl+1 to Ctrl+7 open the pages, from anywhere that isn't a dialog.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const to = pageForShortcut(e);
      if (!to || document.getElementById("root")?.inert) return;
      e.preventDefault();
      useStore.getState().go(to);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  // A new page starts at its top. Focus follows too, unless it is on the menu: after a click there the next Tab
  // should carry on from the menu, but after a shortcut or a link inside a page it would otherwise be lost.
  useEffect(() => {
    if (first.current) {
      first.current = false;
      return;
    }
    scroller.current?.scrollTo({ top: 0 });
    if (!document.activeElement?.closest(".rail")) heading.current?.focus();
  }, [page]);

  return (
    <div className="shell">
      <NavRail footprint={snapshot?.footprint ?? null} />

      <div className="main">
        <header className="page-head">
          <div className="page-title">
            <h1 ref={heading} tabIndex={-1}>
              {info.title}
            </h1>
            <p>{info.about}</p>
          </div>
          <div className="head-actions">
            <RecordButton clips={snapshot?.clips ?? null} gameRunning={snapshot?.game != null} />
            <GameChip game={snapshot?.game ?? null} nowMs={snapshot?.tMs ?? null} profile={snapshot?.session.profile ?? null} />
          </div>
        </header>

        <main ref={scroller} className="page-scroll">
          {/* What needs attention wherever you are: an update, a missing permission, the run that just ended. */}
          <div className="notices">
            {snapshot && <UpdateBanner update={snapshot.update} gameRunning={snapshot.game != null} />}
            {snapshot && <Banner env={snapshot.env} />}
            <SessionStrip session={snapshot?.session ?? null} gameRunning={snapshot?.game != null} />
            {snapshot && <ClipStrip clips={snapshot.clips} nowMs={snapshot.tMs} gameRunning={snapshot.game != null} />}
          </div>

          <ErrorBoundary what="This page" resetKey={page}>
            {/* Keyed so each page plays its entrance (styles: page-in). */}
            <div key={page} className={`page page-${page}`}>
              {page === "live" && <LivePage />}
              {page === "background" && <BackgroundPage />}
              {page === "history" && <HistoryPage />}
              {page === "tuning" && <TuningPage />}
              {page === "check" && <CheckPage />}
              {page === "recording" && <RecordingPage />}
              {page === "settings" && <SettingsPage />}
            </div>
          </ErrorBoundary>
        </main>
      </div>

      <ErrorBoundary what="This panel">
        <ProfilePanel gameExe={snapshot?.game?.exe.toLowerCase() ?? null} gameName={snapshot?.game?.name ?? null} />
        <ReportDialog />
      </ErrorBoundary>
      {/* Outside the boundary above: a tuning change must stay revertible whatever else breaks. */}
      <KeepDialog tuning={snapshot?.tuning ?? null} />
      <TooltipLayer />
    </div>
  );
}
