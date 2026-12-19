import { useState } from "react";
import type { ClipSettings as Clips } from "../bindings/ClipSettings";
import { pickClipsFolder, revealClips } from "../lib/backend";
import { reported } from "../lib/errors";
import { smootherRate } from "../lib/recordings";
import { HotkeyButton } from "../ui/HotkeyButton";
import { Segmented, ToggleRow } from "../ui/controls";
import { NumberField } from "../ui/fields";
import { Section } from "../ui/states";

const LENGTHS = [15, 30, 60, 120];
/** The frame rates offered as buttons; any whole number in the range can be typed. Matches `clips::FPS_PRESETS`. */
const FPS_PRESETS = [30, 60, 120, 144, 240];
const MIN_FPS = 15;
const MAX_FPS = 240;

/** The Recording page's settings: the hotkeys, instant replay, frame rate, quality, audio and where files go. */
export function ClipSettings({
  clips,
  hotkeyMessage,
  screenHz = null,
  onChange,
}: {
  clips: Clips;
  hotkeyMessage: string | null;
  screenHz?: number | null;
  onChange: (c: Clips) => void;
}) {
  const set = (patch: Partial<Clips>) => onChange({ ...clips, ...patch });
  const [picking, setPicking] = useState(false);
  const smoother = smootherRate(clips.fps, screenHz);

  // Windows' own folder dialog: a typed path could be mistyped, and only a folder that exists can be picked.
  const choose = () => {
    setPicking(true);
    pickClipsFolder()
      .then((folder) => folder != null && set({ folder }))
      .catch(reported)
      .finally(() => setPicking(false));
  };

  return (
    <>
      <Section
        title="Recording"
        about="While a game runs, the hotkey starts a recording of its window and stops it again. The Record button at the top of every page does the same."
      >
        <div className="field">
          <div className="field-label">Start and stop recording</div>
          <HotkeyButton value={clips.recordHotkey} label="Recording hotkey" onChange={(recordHotkey) => set({ recordHotkey })} />
        </div>
        {hotkeyMessage && (
          <p className="c-warn" role="alert">
            {hotkeyMessage}
          </p>
        )}
      </Section>

      <Section
        title="Frame rate"
        about="How many frames a second go into recordings and replay clips. Pick one or type any whole number from 15 to 240."
      >
        <div className="fps-choice">
          <Segmented
            label="Frame rate"
            value={String(clips.fps)}
            onChange={(v) => set({ fps: Number(v) })}
            options={FPS_PRESETS.map((f) => ({ value: String(f), label: String(f) }))}
          />
          <label className="threshold">
            <span>Custom</span>
            <NumberField aria-label="Frames per second" min={MIN_FPS} max={MAX_FPS} value={clips.fps} onCommit={(fps) => fps != null && set({ fps })} />
            <span className="muted">FPS</span>
          </label>
        </div>
        {smoother != null && (
          <p className="link-row">
            <span className="c-warn">
              At {clips.fps} FPS, video looks choppier than the game: your screen shows {screenHz} pictures a second.
            </span>
            <button type="button" className="btn small" onClick={() => set({ fps: smoother })}>
              Use {smoother} FPS
            </button>
          </p>
        )}
        <p className="muted">
          The file plays at the rate you choose, but it can't hold more new pictures a second than your screen shows
          or the game makes: on a 60 Hz screen a 144 FPS file gets 60 new frames a second and repeats them to fill
          the rest. While you record, the strip at the top shows how many new frames the file is getting. Higher
          rates make larger files and keep the graphics card's encoder busier.
        </p>
      </Section>

      <Section title="Quality" about="H.264 MP4 at the game's resolution. Best uses about twice the space of Small.">
        <Segmented
          label="Clip quality"
          value={clips.quality}
          onChange={(quality) => set({ quality })}
          options={[
            { value: "low", label: "Small" },
            { value: "medium", label: "Balanced" },
            { value: "high", label: "Best" },
          ]}
        />
        <ToggleRow title="Include what you hear" checked={clips.audio} onChange={(audio) => set({ audio })}>
          Game and system sound from your default speakers or headset. Microphone isn't recorded.
        </ToggleRow>
      </Section>

      <Section title="Instant replay">
        <ToggleRow title="Keep the last moments ready" checked={clips.replay} onChange={(replay) => set({ replay })}>
          While a game runs, {clips.saveHotkey} saves the last moments as a video. It records the game's window with your
          graphics card's video encoder, so it costs little, but some. Off by default.
        </ToggleRow>
        <div className="field">
          <div className="field-label">Replay length</div>
          <Segmented
            label="Replay length"
            value={String(clips.replayS)}
            onChange={(v) => set({ replayS: Number(v) })}
            options={LENGTHS.map((s) => ({ value: String(s), label: s < 60 ? `${s} s` : `${s / 60} min` }))}
          />
        </div>
        <div className="field">
          <div className="field-label">Save the replay</div>
          <HotkeyButton value={clips.saveHotkey} label="Save replay hotkey" onChange={(saveHotkey) => set({ saveHotkey })} />
        </div>
      </Section>

      <Section
        title="Where clips go"
        about="Recording stops when the drive has less than 2 GB free. Only the game's window is recorded, never other apps or the FrameCulprit overlay."
      >
        <p className="clip-path">{clips.folder ?? "Videos\\FrameCulprit (the default)"}</p>
        <div className="button-row">
          <button type="button" className="btn small" disabled={picking} onClick={choose}>
            {picking ? "Choosing…" : "Choose folder…"}
          </button>
          {clips.folder != null && (
            <button type="button" className="btn small" onClick={() => set({ folder: null })}>
              Use the default
            </button>
          )}
          <button type="button" className="btn small" onClick={() => revealClips().catch(reported)}>
            Open clips folder
          </button>
        </div>
      </Section>
    </>
  );
}
