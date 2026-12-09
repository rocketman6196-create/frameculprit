import type { GameView } from "../bindings/GameView";
import { EXPLAIN } from "../lib/explain";
import { sessionClock } from "../lib/format";
import { useStore } from "../lib/store";
import { hint } from "../ui/hint";

/** In every page's header: the game FrameCulprit is watching, how long for, and the profile that applies to it. */
export function GameChip({ game, nowMs, profile }: { game: GameView | null; nowMs: number | null; profile: string | null }) {
  const openProfile = useStore((s) => s.setProfileFor);

  return (
    <div className="game-chip">
      <span className={`dot ${game ? "live" : ""}`} aria-hidden="true" />
      {/* Polite: a screen reader hears a game being detected, without the clock that ticks beside it. */}
      <div className="game-chip-text">
        <div className="name" aria-live="polite" {...(game ? hint(EXPLAIN.gameSource) : {})}>
          {game ? game.name : "No game running"}
        </div>
        <div className="meta">
          {game ? (
            <>
              {game.source === "heuristic" ? "Auto-detected" : "Detected"} ·{" "}
              <span className="mono">{sessionClock((nowMs ?? game.detectedAtMs) - game.detectedAtMs)}</span>
            </>
          ) : (
            "Watching for games"
          )}
        </div>
      </div>
      <button type="button" className="btn small" onClick={() => openProfile(game?.exe.toLowerCase() ?? "*")}>
        Profile: {profile ?? "None"}
      </button>
    </div>
  );
}
