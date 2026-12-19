// FrameCulprit website. No build step, no trackers. The only request it makes is to GitHub's public API, for the
// latest version (download buttons) and the release notes (changelog page).

const REPO = "rocketman6196-create/frameculprit";
const RELEASES = `https://github.com/${REPO}/releases`;
const INSTALLER = "FrameCulprit-setup.exe";

const api = (path) =>
  fetch(`https://api.github.com/repos/${REPO}${path}`, { headers: { Accept: "application/vnd.github+json" } });

/** The latest release, cached for this browser session: GitHub allows 60 unauthenticated requests an hour. */
async function latestRelease() {
  const key = "hw-latest-2";
  try {
    const cached = sessionStorage.getItem(key);
    if (cached) return JSON.parse(cached);
  } catch {}
  const res = await api("/releases/latest");
  let info;
  if (res.status === 404) {
    info = { none: true };
  } else if (!res.ok) {
    throw new Error(`GitHub ${res.status}`);
  } else {
    const r = await res.json();
    const asset = r.assets.find((a) => a.name === INSTALLER);
    const digest = asset && typeof asset.digest === "string" && /^sha256:[0-9a-f]{64}$/.test(asset.digest) ? asset.digest.slice(7) : null;
    info = { version: r.tag_name.replace(/^v/, ""), sizeMb: asset ? asset.size / 1048576 : null, date: r.published_at, sha256: digest };
  }
  try {
    sessionStorage.setItem(key, JSON.stringify(info));
  } catch {}
  return info;
}

const longDate = (iso) => new Date(iso).toLocaleDateString(undefined, { year: "numeric", month: "long", day: "numeric" });

async function updateDownloadButtons() {
  const labels = document.querySelectorAll("[data-download-label]");
  if (!labels.length) return;
  let info;
  try {
    info = await latestRelease();
  } catch {
    return; // Keep the plain "Download for Windows" link, which still works.
  }
  if (info.none) {
    // GitHub reports no latest release (between a release being removed and the next one, say): point at the
    // releases page instead of a download that would fail.
    for (const a of document.querySelectorAll("[data-download]")) a.href = RELEASES;
    for (const l of labels) l.textContent = "Download from GitHub";
    for (const n of document.querySelectorAll("[data-download-note]"))
      n.textContent = "Every version is on the releases page on GitHub.";
    return;
  }
  const size = info.sizeMb ? ` · ${info.sizeMb.toFixed(1)} MB` : "";
  for (const l of labels) {
    l.textContent = "Download for Windows ";
    const sub = document.createElement("span");
    sub.className = "sub";
    sub.textContent = `v${info.version}${size}`;
    l.append(sub);
  }
  if (info.date) {
    for (const el of document.querySelectorAll("[data-release-date]")) el.textContent = `Version ${info.version}, ${longDate(info.date)}`;
    for (const el of document.querySelectorAll("[data-release-row]")) el.hidden = false;
  }
  if (info.sha256) {
    for (const el of document.querySelectorAll("[data-hash]")) el.textContent = info.sha256;
    for (const el of document.querySelectorAll("[data-hash-row]")) el.hidden = false;
  }
}

// ---------- Hero: the frame-time trace ----------
// An illustration, not a measurement: a frame-time line that runs flat, hitches, and gets a cause for each hitch,
// the way the app's graph does. It stops while it's off screen or the tab is hidden, and stands still for
// visitors who ask for reduced motion.

const CAUSES = ["OneDrive.exe woke up", "Possible shader compile", "Disk I/O · steam.exe", "CPU spike", "Chrome.exe woke up", "Network burst"];
const SVG = "http://www.w3.org/2000/svg";
const svgEl = (name, cls) => {
  const el = document.createElementNS(SVG, name);
  if (cls) el.setAttribute("class", cls);
  return el;
};

function startTrace(host) {
  const STEP = 3; // pixels between samples
  const TICK = 40; // ms between samples
  const svg = svgEl("svg");
  const fill = svgEl("path", "trace-fill");
  const line = svgEl("path", "trace-line");
  const marks = svgEl("g");
  svg.append(fill, line, marks);
  host.prepend(svg);

  let width = 0;
  let height = 0;
  let samples = [];
  /** Hitches on screen: where (sample index), how long the frame took, and the label drawn for it. */
  let hitches = [];
  let phase = Math.random() * 100;
  let untilHitch = 0;
  let causeAt = Math.floor(Math.random() * CAUSES.length);

  // Samples between hitches. A label at the right edge is pushed left to stay on screen, so full labels need
  // about 400 px between hitches to never touch; the short labels on a phone need much less.
  const gap = () => (width < 520 ? 60 : 135);
  const baseline = () => 4.3 + Math.sin(phase / 60) * 0.35 + (Math.random() - 0.5) * 0.3;
  // 0 ms sits on the bottom edge; anything from 16 ms up reaches the top, as on the app's graph.
  const y = (ms) => height - 1 - (Math.min(ms, 16) / 16) * (height - 44);

  function addHitch(index) {
    const ms = 18 + Math.round(Math.random() * 28);
    samples[index] = ms;
    if (index + 1 < samples.length) samples[index + 1] = 7 + Math.random() * 3;
    const group = svgEl("g", "trace-label");
    const stem = svgEl("line", "trace-mark");
    const box = svgEl("rect");
    const text = svgEl("text");
    text.textContent = width < 520 ? `${ms} ms` : `${ms} ms · ${CAUSES[causeAt++ % CAUSES.length]}`;
    group.append(stem, box, text);
    marks.append(group);
    const textWidth = text.getComputedTextLength();
    box.setAttribute("width", String(textWidth + 20));
    box.setAttribute("height", "24");
    box.setAttribute("rx", "6");
    box.setAttribute("y", "2");
    text.setAttribute("y", "18");
    stem.setAttribute("y1", "26");
    stem.setAttribute("y2", String(height - 1));
    hitches.push({ index, group, box, text, stem, w: textWidth + 20 });
  }

  function draw() {
    let d = "";
    for (let i = 0; i < samples.length; i++) d += `${i ? "L" : "M"}${i * STEP} ${y(samples[i]).toFixed(1)}`;
    line.setAttribute("d", d);
    fill.setAttribute("d", `${d}L${(samples.length - 1) * STEP} ${height}L0 ${height}Z`);
    for (const h of hitches) {
      const x = h.index * STEP;
      const left = Math.max(8, Math.min(width - h.w - 8, x - h.w / 2));
      h.stem.setAttribute("x1", String(x));
      h.stem.setAttribute("x2", String(x));
      h.box.setAttribute("x", String(left));
      h.text.setAttribute("x", String(left + 10));
    }
  }

  function step() {
    phase++;
    samples.shift();
    samples.push(baseline());
    for (const h of hitches) h.index--;
    while (hitches.length && hitches[0].index < 0) hitches.shift().group.remove();
    if (--untilHitch <= 0) {
      addHitch(samples.length - 2);
      untilHitch = gap() + Math.floor(Math.random() * 70);
    }
    draw();
  }

  function layout() {
    const w = host.clientWidth;
    const h = host.clientHeight;
    if (!w || !h || (w === width && h === height)) return;
    width = w;
    height = h;
    svg.setAttribute("viewBox", `0 0 ${w} ${h}`);
    for (const hitch of hitches) hitch.group.remove();
    hitches = [];
    phase = Math.random() * 100;
    const count = Math.ceil(w / STEP) + 2;
    samples = Array.from({ length: count }, () => (phase++, baseline()));
    // Start with a few hitches already on screen, the same distance apart as the ones that follow.
    const first = Math.round(gap() * 0.45);
    for (let i = count - first; i > count * 0.2; i -= gap() + Math.floor(Math.random() * 30)) addHitch(i);
    untilHitch = gap() - first + Math.floor(Math.random() * 60);
    hitches.sort((a, b) => a.index - b.index);
    draw();
  }

  layout();
  new ResizeObserver(layout).observe(host);
  if (matchMedia("(prefers-reduced-motion: reduce)").matches) return;

  let visible = true;
  let last = 0;
  new IntersectionObserver(([entry]) => (visible = entry.isIntersecting)).observe(host);
  const frame = (now) => {
    if (visible && !document.hidden && now - last >= TICK) {
      last = now;
      step();
    }
    requestAnimationFrame(frame);
  };
  requestAnimationFrame(frame);
}

// ---------- Changelog page ----------

const escapeHtml = (s) => s.replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]);

/** Enough Markdown for release notes: headings, lists, bold, italics, code, links and rules. Escapes everything. */
function markdown(md) {
  const inline = (s) =>
    escapeHtml(s)
      .replace(/`([^`]+)`/g, "<code>$1</code>")
      .replace(/\*\*([^*]+)\*\*/g, "<strong>$1</strong>")
      .replace(/(^|[\s(])\*([^*]+)\*/g, "$1<em>$2</em>")
      .replace(/\[([^\]]+)\]\((https:\/\/[^)\s]+)\)/g, '<a href="$2">$1</a>');
  const out = [];
  let list = null;
  let para = [];
  const flushPara = () => {
    if (para.length) out.push(`<p>${inline(para.join(" "))}</p>`);
    para = [];
  };
  const flushList = () => {
    if (list) out.push(`<ul>${list.map((i) => `<li>${inline(i)}</li>`).join("")}</ul>`);
    list = null;
  };
  for (const raw of md.replace(/\r/g, "").split("\n")) {
    const line = raw.trimEnd();
    const item = line.match(/^\s*[-*] (.*)$/);
    if (item) {
      flushPara();
      (list ??= []).push(item[1]);
    } else if (list && /^\s{2,}\S/.test(line)) {
      list[list.length - 1] += " " + line.trim();
    } else if (/^#{1,6} /.test(line)) {
      flushPara();
      flushList();
      out.push(`<h3>${inline(line.replace(/^#+ /, ""))}</h3>`);
    } else if (/^-{3,}$/.test(line)) {
      flushPara();
      flushList();
      out.push("<hr>");
    } else if (!line.trim()) {
      flushPara();
      flushList();
    } else {
      flushList();
      para.push(line.trim());
    }
  }
  flushPara();
  flushList();
  return out.join("\n");
}

async function renderChangelog() {
  const host = document.querySelector("[data-changelog]");
  if (!host) return;
  try {
    const res = await api("/releases?per_page=30");
    if (!res.ok) throw new Error(`GitHub ${res.status}`);
    const releases = (await res.json()).filter((r) => !r.draft);
    if (!releases.length) {
      host.innerHTML = `<p>No releases yet. The first one will appear here and on <a href="${RELEASES}">GitHub</a>.</p>`;
      return;
    }
    host.innerHTML = releases
      .map(
        (r) => `<article class="release">
          <h2>${escapeHtml(r.name || r.tag_name)}${r.prerelease ? ' <span class="muted">(pre-release)</span>' : ""}</h2>
          <p class="date">${longDate(r.published_at)} · <a href="${escapeHtml(r.html_url)}">Downloads</a></p>
          <div class="body">${markdown(r.body || "")}</div>
        </article>`,
      )
      .join("");
  } catch {
    host.innerHTML = `<p>Couldn't load the release notes. They're all on <a href="${RELEASES}">GitHub</a>.</p>`;
  }
}

// A link to an answer in the FAQ (#smartscreen) opens it.
function openLinkedAnswer() {
  const target = location.hash.length > 1 ? document.getElementById(location.hash.slice(1)) : null;
  if (target instanceof HTMLDetailsElement) target.open = true;
}
addEventListener("hashchange", openLinkedAnswer);
openLinkedAnswer();

updateDownloadButtons();
renderChangelog();
// The labels are measured to size their boxes, so the trace waits for its font (or two seconds, whichever is first).
const traceFont = document.fonts?.load ? document.fonts.load('500 12px "JetBrains Mono"') : Promise.resolve();
Promise.race([traceFont, new Promise((done) => setTimeout(done, 2000))])
  .catch(() => {})
  .then(() => {
    for (const host of document.querySelectorAll("[data-trace]")) startTrace(host);
  });
