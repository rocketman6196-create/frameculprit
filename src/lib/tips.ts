// "Show settings to change": hand-written tips for Valorant, CS2 and Apex, and generic advice for every other
// game. Each tip names the menu entry as the game labels it; games do rename settings in patches.
import type { VerdictKind } from "../bindings/VerdictKind";

export type Tip = { setting: string; change: string; why: string };
export type TipSet = { title: string; where: string | null; tips: Tip[]; generic: boolean };

type GameTips = { name: string; where: string; tips: Partial<Record<VerdictKind, Tip[]>> };

const capTip = (where: string, how: string): ((cap: number | null) => Tip) => (cap) => ({
  setting: where,
  change: cap ? `${how} ${cap}` : `${how} a little below your usual FPS`,
  why: "A steady cap evens out frame times when the CPU is the limit.",
});

const valorantCap = capTip("General → Limit FPS Always", "On, Max FPS Always");
const cs2Cap = capTip("Console: fps_max", "fps_max");
const apexCap = capTip("Launch option: +fps_max", "+fps_max");

const VALORANT: GameTips = {
  name: "VALORANT",
  where: "Settings → Video → Graphics Quality",
  tips: {
    gpuBound: [
      { setting: "Anti-Aliasing", change: "FXAA or None", why: "MSAA 4x is the most expensive option in the menu." },
      { setting: "Material Quality", change: "Low", why: "Cheaper shading on every surface." },
      { setting: "Detail Quality", change: "Low", why: "Draws less background detail." },
      { setting: "Improve Clarity, Bloom, Distortion", change: "Off", why: "Post effects that cost GPU time each frame." },
      { setting: "Cast Shadows", change: "Off", why: "Removes first-person shadows." },
    ],
    cpuBound: [
      { setting: "Multithreaded Rendering", change: "On", why: "Spreads draw-call work over more cores: the biggest CPU win." },
      { setting: "Detail Quality", change: "Low", why: "Fewer objects for the CPU to prepare each frame." },
      { setting: "NVIDIA Reflex Low Latency", change: "On", why: "Keeps input latency low whichever part sets your FPS." },
    ],
    vramFull: [{ setting: "Texture Quality", change: "Medium or Low", why: "Textures are most of the video memory a game uses." }],
  },
};

const CS2: GameTips = {
  name: "Counter-Strike 2",
  where: "Settings → Video → Advanced Video",
  tips: {
    gpuBound: [
      { setting: "Multisampling Anti-Aliasing Mode", change: "2x MSAA or None", why: "MSAA 4x and 8x cost the GPU the most." },
      { setting: "FidelityFX Super Resolution", change: "Quality", why: "Renders at a lower resolution and upscales." },
      { setting: "Global Shadow Quality", change: "Low", why: "Shadows are one of the heaviest GPU loads." },
      { setting: "Ambient Occlusion", change: "Disabled", why: "Removes a full-screen shading pass." },
      { setting: "High Dynamic Range", change: "Performance", why: "Cheaper lighting with little visible loss." },
    ],
    cpuBound: [
      { setting: "Dynamic Shadows", change: "Sun Only", why: "Fewer shadow-casting lights for the CPU to set up in busy fights." },
      { setting: "Particle Detail", change: "Low", why: "Smokes, molotovs and sparks are simulated on the CPU." },
      { setting: "NVIDIA Reflex Low Latency", change: "Enabled", why: "Keeps input latency low whichever part sets your FPS." },
    ],
    vramFull: [{ setting: "Model / Texture Detail", change: "Medium or Low", why: "Textures are most of the video memory a game uses." }],
  },
};

const APEX: GameTips = {
  name: "Apex Legends",
  where: "Settings → Video",
  tips: {
    gpuBound: [
      { setting: "Adaptive Resolution FPS Target", change: "Your target FPS", why: "Drops resolution only in the moments the GPU falls behind." },
      { setting: "Anti-aliasing", change: "None or TSAA", why: "TSAA is cheap; None is cheaper but shimmers." },
      { setting: "Ambient Occlusion Quality", change: "Disabled", why: "Removes a full-screen shading pass." },
      { setting: "Sun Shadow Coverage, Sun Shadow Detail", change: "Low", why: "Shadows are one of the heaviest GPU loads." },
      { setting: "Volumetric Lighting", change: "Disabled", why: "Light shafts and fog cost a lot for little gameplay value." },
    ],
    cpuBound: [
      { setting: "Ragdolls", change: "Low", why: "Fewer physics bodies to simulate." },
      { setting: "Effects Detail", change: "Low", why: "Less particle work in fights." },
      { setting: "Dynamic Spot Shadows", change: "Disabled", why: "Fewer shadow-casting lights to set up each frame." },
      { setting: "Impact Marks", change: "Disabled", why: "Bullet decals add per-frame work." },
    ],
    vramFull: [
      { setting: "Texture Streaming Budget", change: "One step lower", why: "Sets how much VRAM textures may use; match it to your card." },
    ],
  },
};

const GAMES: Record<string, GameTips> = {
  "valorant-win64-shipping.exe": VALORANT,
  "cs2.exe": CS2,
  "r5apex.exe": APEX,
  "r5apex_dx12.exe": APEX,
};

const GENERIC: Partial<Record<VerdictKind, Tip[]>> = {
  gpuBound: [
    { setting: "Upscaling (DLSS, FSR or XeSS)", change: "Quality", why: "Renders fewer pixels and upscales, often the biggest FPS gain." },
    { setting: "Resolution scale", change: "Below 100%", why: "If there's no upscaler, this does the same job." },
    { setting: "Shadows", change: "Medium or Low", why: "Shadows are one of the heaviest GPU loads." },
    { setting: "Ray tracing, ambient occlusion", change: "Off", why: "Expensive lighting passes." },
  ],
  cpuBound: [
    { setting: "View distance, crowd or NPC density", change: "Lower", why: "Fewer objects for the CPU to simulate and prepare." },
    { setting: "Physics, simulation quality", change: "Lower", why: "Physics runs on the CPU." },
  ],
  vramFull: [
    { setting: "Texture quality", change: "One step lower", why: "Textures are most of the video memory a game uses." },
    { setting: "Ray tracing", change: "Off", why: "Ray tracing needs extra VRAM for its data structures." },
  ],
  ramPressure: [
    { setting: "Texture quality", change: "One step lower", why: "Lowers the game's RAM use as well as its VRAM." },
  ],
  unclear: [
    { setting: "In-game FPS limit", change: "Check it", why: "A limit you forgot about looks just like this." },
    { setting: "V-Sync", change: "Off, or cap 3 FPS under your refresh rate", why: "V-Sync can hold FPS below what the PC can do." },
  ],
  throttling: [
    { setting: "In-game FPS limit", change: "Cap a little below your usual FPS", why: "Less work per second means less heat." },
  ],
};

/** Tips for the detected game and verdict. Known games fall back to generic tips for verdicts they don't cover. */
export function tipsFor(exe: string | null | undefined, kind: VerdictKind | null, suggestedCap: number | null): TipSet | null {
  if (!kind || kind === "capped") return null;
  const game = exe ? GAMES[exe.toLowerCase()] : undefined;
  const own = game?.tips[kind];
  if (game && own) {
    const cap =
      kind === "cpuBound"
        ? [game === VALORANT ? valorantCap(suggestedCap) : game === CS2 ? cs2Cap(suggestedCap) : apexCap(suggestedCap)]
        : [];
    return { title: `Settings to change in ${game.name}`, where: game.where, tips: [...own, ...cap], generic: false };
  }
  const tips = GENERIC[kind];
  if (!tips) return null;
  return { title: "Settings to try", where: "In the game's graphics settings", tips, generic: true };
}

/** Pulls the suggested cap out of the engine's suggestion ("Cap FPS at about 225 …"). */
export function capFromSuggestion(suggestion: string | null): number | null {
  const m = suggestion?.match(/Cap FPS at about (\d+)/);
  return m ? Number(m[1]) : null;
}
