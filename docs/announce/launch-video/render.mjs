// Draws video.html frame by frame in headless Edge and encodes it with ffmpeg. No packages to install: it talks
// to Edge over the DevTools protocol with Node's own WebSocket (Node 22 or newer) and needs ffmpeg on PATH.
//
//   node docs/announce/launch-video/render.mjs                 -> frameculprit-launch-vertical.mp4 next to this file
//   node docs/announce/launch-video/render.mjs --frame 9.5     -> frame-9.5.png, to check one moment
//   node docs/announce/launch-video/render.mjs --out C:\some\file.mp4

import { spawn } from "node:child_process";
import { existsSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const WIDTH = 1080;
const HEIGHT = 1920;
const FPS = 30;
const PORT = 9347;

const here = dirname(fileURLToPath(import.meta.url));
const args = process.argv.slice(2);
const option = (name) => (args.includes(name) ? args[args.indexOf(name) + 1] : undefined);
const single = option("--frame");
const out = resolve(option("--out") ?? join(here, "frameculprit-launch-vertical.mp4"));

const edge = [
  join(process.env["ProgramFiles(x86)"] ?? "", "Microsoft/Edge/Application/msedge.exe"),
  join(process.env.ProgramFiles ?? "", "Microsoft/Edge/Application/msedge.exe"),
].find(existsSync);
if (!edge) throw new Error("Microsoft Edge wasn't found.");

const profile = mkdtempSync(join(tmpdir(), "frameculprit-video-"));
const browser = spawn(
  edge,
  [
    "--headless=new",
    `--remote-debugging-port=${PORT}`,
    `--user-data-dir=${profile}`,
    "--hide-scrollbars",
    "--allow-file-access-from-files",
    "--force-device-scale-factor=1",
    `--window-size=${WIDTH},${HEIGHT}`,
    "about:blank",
  ],
  { stdio: "ignore" },
);

async function pageSocket() {
  for (let attempt = 0; attempt < 100; attempt++) {
    try {
      const pages = await (await fetch(`http://127.0.0.1:${PORT}/json/list`)).json();
      const page = pages.find((p) => p.type === "page");
      if (page) return page.webSocketDebuggerUrl;
    } catch {
      // Edge isn't listening yet.
    }
    await new Promise((r) => setTimeout(r, 100));
  }
  throw new Error("Edge didn't open its debugging port.");
}

const socket = new WebSocket(await pageSocket());
await new Promise((ok, fail) => {
  socket.onopen = ok;
  socket.onerror = fail;
});
let nextId = 0;
const waiting = new Map();
const events = new Map();
socket.onmessage = ({ data }) => {
  const message = JSON.parse(data);
  if (message.id != null) {
    const { ok, fail } = waiting.get(message.id);
    waiting.delete(message.id);
    message.error ? fail(new Error(message.error.message)) : ok(message.result);
  } else {
    events.get(message.method)?.(message.params);
  }
};
const send = (method, params = {}) =>
  new Promise((ok, fail) => {
    const id = ++nextId;
    waiting.set(id, { ok, fail });
    socket.send(JSON.stringify({ id, method, params }));
  });
const evaluate = async (expression) => {
  const { result, exceptionDetails } = await send("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true });
  if (exceptionDetails) throw new Error(exceptionDetails.exception?.description ?? exceptionDetails.text);
  return result.value;
};

let encoder;
try {
  await send("Page.enable");
  await send("Emulation.setDeviceMetricsOverride", { width: WIDTH, height: HEIGHT, deviceScaleFactor: 1, mobile: false });
  const loaded = new Promise((ok) => events.set("Page.loadEventFired", ok));
  await send("Page.navigate", { url: pathToFileURL(join(here, "video.html")).href });
  await loaded;
  await evaluate("window.ready()");
  const duration = await evaluate("window.DURATION");

  // Draws the frame at `t` seconds and waits until the browser has painted it.
  const frame = async (t) => {
    await evaluate(`render(${t}); new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(() => r(true))))`);
    const { data } = await send("Page.captureScreenshot", { format: "png", clip: { x: 0, y: 0, width: WIDTH, height: HEIGHT, scale: 1 } });
    return Buffer.from(data, "base64");
  };

  if (single != null) {
    const file = join(here, `frame-${single}.png`);
    writeFileSync(file, await frame(Number(single)));
    console.log(file);
  } else {
    encoder = spawn(
      "ffmpeg",
      [
        "-y", "-loglevel", "error",
        "-f", "image2pipe", "-framerate", String(FPS), "-c:v", "png", "-i", "-",
        // A silent stereo track: some apps refuse a video with no sound at all.
        "-f", "lavfi", "-i", "anullsrc=r=48000:cl=stereo",
        "-shortest",
        "-c:v", "libx264", "-preset", "slow", "-crf", "16", "-pix_fmt", "yuv420p", "-profile:v", "high",
        "-c:a", "aac", "-b:a", "128k",
        "-movflags", "+faststart",
        out,
      ],
      { stdio: ["pipe", "inherit", "inherit"] },
    );
    const total = Math.round(duration * FPS);
    for (let i = 0; i < total; i++) {
      const png = await frame(i / FPS);
      if (!encoder.stdin.write(png)) await new Promise((r) => encoder.stdin.once("drain", r));
      if (i % 60 === 0) console.log(`${i}/${total}`);
    }
    encoder.stdin.end();
    const code = await new Promise((r) => encoder.on("close", r));
    if (code !== 0) throw new Error(`ffmpeg exited with ${code}`);
    console.log(out);
  }
} finally {
  socket.close();
  browser.kill();
  await new Promise((r) => setTimeout(r, 500));
  try {
    rmSync(profile, { recursive: true, force: true });
  } catch {
    // Edge may still hold a file for a moment; the folder is in the temp folder either way.
  }
}
