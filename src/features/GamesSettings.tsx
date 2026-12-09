import { useState } from "react";
import type { CustomGame } from "../bindings/CustomGame";
import { ChipListEditor } from "../ui/controls";
import { CloseIcon } from "../ui/icons";
import { Section } from "../ui/states";

/** Settings → Games: the user's own games, and the apps FrameCulprit never offers to close. */
export function GamesSettings({
  games,
  protectedApps,
  onGamesChange,
  onProtectedChange,
}: {
  games: CustomGame[];
  protectedApps: string[];
  onGamesChange: (g: CustomGame[]) => void;
  onProtectedChange: (a: string[]) => void;
}) {
  const [exe, setExe] = useState("");
  const [name, setName] = useState("");
  // The backend adds ".exe" when it's left off, so compare the way it will store the name.
  const wanted = exe.trim().toLowerCase().replace(/\.exe$/, "");
  const duplicate = wanted !== "" && games.some((g) => g.exe.toLowerCase().replace(/\.exe$/, "") === wanted);

  const add = () => {
    const e = exe.trim();
    if (!e || duplicate) return;
    onGamesChange([...games, { exe: e, name: name.trim() }]);
    setExe("");
    setName("");
  };

  return (
    <>
      <Section
        title="Your games"
        about="FrameCulprit knows popular games and spots others that run full screen with a busy GPU. Add a game here if it's missed: use the process name from Task Manager's Details tab."
      >
        {games.length > 0 ? (
          <ul className="game-list">
            {games.map((g) => (
              <li key={g.exe.toLowerCase()}>
                <span>
                  <b>{g.name}</b> <span className="mono muted">{g.exe}</span>
                </span>
                <button type="button" className="icon-btn small" aria-label={`Remove ${g.name}`} onClick={() => onGamesChange(games.filter((x) => x.exe !== g.exe))}>
                  <CloseIcon />
                </button>
              </li>
            ))}
          </ul>
        ) : (
          <p className="muted">You haven't added any games. Most are found without this.</p>
        )}

        <form
          className="add-form two"
          onSubmit={(e) => {
            e.preventDefault();
            add();
          }}
        >
          <input className="input" placeholder="Process, e.g. MyGame.exe" aria-label="Game process name" value={exe} spellCheck={false} onChange={(e) => setExe(e.target.value)} />
          <input className="input" placeholder="Name (optional)" aria-label="Game display name" value={name} onChange={(e) => setName(e.target.value)} />
          <button type="submit" className="btn small" disabled={!exe.trim() || duplicate}>
            Add
          </button>
        </form>
        {duplicate && (
          <p className="c-warn" role="status">
            That game is already on your list.
          </p>
        )}
      </Section>

      <Section
        title="Protected apps"
        about="FrameCulprit never offers to close these. Windows itself, services your game needs to stay in a match and, while you play, game launchers are always protected and don't need to be listed."
      >
        <ChipListEditor
          items={protectedApps}
          onChange={onProtectedChange}
          label="Process name to protect"
          placeholder="Process, e.g. Spotify.exe"
          addLabel="Protect"
          removeLabel={(a) => `Stop protecting ${a}`}
          emptyText="No apps are protected beyond the ones FrameCulprit always leaves alone."
        />
      </Section>
    </>
  );
}
