import { useEffect, useState } from "react";
import type { GameView } from "../bindings/GameView";
import type { Verdict } from "../bindings/Verdict";
import { EXPLAIN } from "../lib/explain";
import { capFromSuggestion, tipsFor } from "../lib/tips";
import { confidenceLine, verdictPill } from "../lib/verdict";
import { hint } from "../ui/hint";
import { Card, CardHead } from "../ui/primitives";

type View = "verdict" | "why" | "tips";

/** Row 2: what's limiting the frame rate. "Why?" and "Show settings to change" open over the verdict inside
 * the card, so opening them never resizes the row. */
export function BottleneckCard({ verdict, game }: { verdict: Verdict | null; game: GameView | null }) {
  const [view, setView] = useState<View>("verdict");
  const kind = verdict?.kind ?? null;

  // A different verdict (or game) closes whatever detail was open, since it described the old one.
  useEffect(() => setView("verdict"), [kind, game?.pid]);

  const v = verdict;
  const pill = v ? verdictPill(v) : { cls: "idle", label: "Waiting" };
  const tips = tipsFor(game?.exe, kind, capFromSuggestion(v?.suggestion ?? null));

  return (
    <Card className="verdict-card">
      <CardHead
        label="Bottleneck check"
        sub={<span {...hint(EXPLAIN.confidence)}>{(v && confidenceLine(v)) ?? "Rolling 10-second window"}</span>}
        right={<span className={`pill ${pill.cls}`}>{pill.label}</span>}
      />

      <div className="verdict-body" aria-live="polite">
        {!v || v.state === "noGame" ? (
          <Idle headline="No game running" text={v?.explanation ?? "Start a game and FrameCulprit works out what limits your frame rate."} />
        ) : v.state === "collecting" ? (
          <Collecting verdict={v} />
        ) : (
          <>
            <div className="verdict-main" inert={view !== "verdict"}>
              <Main verdict={v} canTip={tips != null} onWhy={() => setView("why")} onTips={() => setView("tips")} />
            </div>
            {view === "why" && (
              <div className="verdict-overlay">
                <Why verdict={v} onBack={() => setView("verdict")} />
              </div>
            )}
            {view === "tips" && tips && (
              <div className="verdict-overlay">
                <Tips tips={tips} onBack={() => setView("verdict")} />
              </div>
            )}
          </>
        )}
      </div>
    </Card>
  );
}

function Idle({ headline, text }: { headline: string; text: string }) {
  return (
    <>
      <div className="verdict-headline muted">{headline}</div>
      <p className="verdict-text">{text}</p>
    </>
  );
}

function Collecting({ verdict }: { verdict: Verdict }) {
  const needed = 5;
  const pct = Math.min(1, verdict.seconds / needed);
  return (
    <>
      <div className="verdict-headline muted">{verdict.headline}</div>
      <p className="verdict-text">{verdict.explanation}</p>
      <div className="verdict-progress" role="progressbar" aria-valuemin={0} aria-valuemax={needed} aria-valuenow={verdict.seconds}>
        <i style={{ transform: `scaleX(${pct})` }} />
      </div>
    </>
  );
}

function Main({
  verdict: v,
  canTip,
  onWhy,
  onTips,
}: {
  verdict: Verdict;
  canTip: boolean;
  onWhy: () => void;
  onTips: () => void;
}) {
  const tone = v.status === "hot" ? "c-hot" : v.status === "warm" ? "c-warn" : "";
  return (
    <>
      <div className={`verdict-headline ${tone}`}>{v.headline}</div>
      <p className="verdict-text">{v.explanation}</p>
      {v.suggestion && (
        <div className="verdict-try">
          <span className="tile-label">Try</span>
          <span>{v.suggestion}</span>
        </div>
      )}
      {v.also.length > 0 && (
        <ul className="verdict-also">
          {v.also.map((a) => (
            <li key={a}>{a}</li>
          ))}
        </ul>
      )}
      <div className="verdict-actions">
        {canTip && (
          <button type="button" className="btn primary" onClick={onTips}>
            Show settings to change
          </button>
        )}
        <button type="button" className="btn" onClick={onWhy}>
          Why?
        </button>
      </div>
    </>
  );
}

function Back({ title, onBack }: { title: string; onBack: () => void }) {
  return (
    <div className="verdict-subhead">
      <button type="button" className="btn small" onClick={onBack} aria-label="Back to the verdict">
        ← Back
      </button>
      <span className="label">{title}</span>
    </div>
  );
}

function Why({ verdict: v, onBack }: { verdict: Verdict; onBack: () => void }) {
  return (
    <>
      <Back title={`Why “${v.headline}”`} onBack={onBack} />
      <table className="evidence">
        <thead>
          <tr>
            <th scope="col">Check</th>
            <th scope="col">Measured</th>
            <th scope="col">Rule</th>
          </tr>
        </thead>
        <tbody>
          {v.evidence.map((e) => (
            <tr key={e.label} className={e.met ? "met" : ""}>
              <td>
                <span className="mark" aria-label={e.met ? "Met" : "Not met"}>
                  {e.met ? "✓" : "–"}
                </span>
                {e.label}
              </td>
              <td className="mono">{e.value}</td>
              <td>{e.rule}</td>
            </tr>
          ))}
        </tbody>
      </table>
      <p className="verdict-fine">{EXPLAIN.engine}</p>
    </>
  );
}

function Tips({ tips, onBack }: { tips: NonNullable<ReturnType<typeof tipsFor>>; onBack: () => void }) {
  return (
    <>
      <Back title={tips.title} onBack={onBack} />
      {tips.where && <div className="verdict-fine">{tips.where}</div>}
      <ul className="tips">
        {tips.tips.map((t) => (
          <li key={t.setting}>
            <div className="tip-row">
              <span className="tip-setting">{t.setting}</span>
              <span className="tip-change">{t.change}</span>
            </div>
            <div className="tip-why">{t.why}</div>
          </li>
        ))}
      </ul>
      {tips.generic ? (
        <p className="verdict-fine">FrameCulprit has hand-written tips for VALORANT, CS2 and Apex; for other games these are the usual names.</p>
      ) : (
        <p className="verdict-fine">Menu names can change when the game updates.</p>
      )}
    </>
  );
}
