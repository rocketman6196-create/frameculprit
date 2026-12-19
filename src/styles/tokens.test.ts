import { describe, expect, it } from "vitest";
import accents from "../../src-tauri/crates/core/data/accents.json";
import { PALETTE } from "../lib/palette";

// The stylesheets are read from disk: Vitest hands CSS imports to tests as empty strings. The app has no Node type
// definitions (they would change timer types everywhere), so the little of node:fs used here is typed by hand.
type Fs = {
  readFileSync(path: URL, encoding: "utf8"): string;
  readdirSync(path: URL, options: { recursive: true }): string[];
};
const fsModule = "node:fs";
const fs = (await import(/* @vite-ignore */ fsModule)) as Fs;

const here = new URL("./", import.meta.url);
const files = [
  ...fs.readdirSync(here, { recursive: true }).filter((f) => f.endsWith(".css")).map((f) => new URL(f.replaceAll("\\", "/"), here)),
  new URL("../overlay/overlay.css", here),
];
/** Every stylesheet of the window and the overlay, as text. */
const sheets = files.map((url) => ({ file: url.pathname, css: fs.readFileSync(url, "utf8") }));
const tokensCss = fs.readFileSync(new URL("tokens.css", here), "utf8");

const declared = new Set(sheets.flatMap(({ css }) => [...css.matchAll(/(--[\w-]+)\s*:/g)].map((m) => m[1])));

/** The value tokens.css gives a variable, when it is a plain hex colour. */
function hex(name: string): string {
  const m = new RegExp(`${name}:\\s*(#[0-9a-fA-F]{6});`).exec(tokensCss);
  if (!m?.[1]) throw new Error(`${name} isn't a hex colour in tokens.css`);
  return m[1].toLowerCase();
}

/** WCAG 2 contrast ratio between two #rrggbb colours. */
function contrast(a: string, b: string): number {
  const lum = (c: string) => {
    const [r, g, bl] = [1, 3, 5].map((i) => {
      const v = parseInt(c.slice(i, i + 2), 16) / 255;
      return v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4;
    });
    return 0.2126 * r! + 0.7152 * g! + 0.0722 * bl!;
  };
  const [hi, lo] = [lum(a), lum(b)].sort((x, y) => y - x);
  return (hi! + 0.05) / (lo! + 0.05);
}

describe("design tokens", () => {
  it("defines every variable the stylesheets use", () => {
    const missing = sheets.flatMap(({ file, css }) =>
      [...css.matchAll(/var\((--[\w-]+)/g)]
        .map((m) => m[1]!)
        .filter((v) => !declared.has(v))
        .map((v) => `${v} in ${file}`),
    );
    expect(missing).toEqual([]);
  });

  it("keeps the share card's colours equal to the window's", () => {
    for (const [name, value] of Object.entries(PALETTE)) {
      expect(value, name).toBe(hex(`--${name}`));
    }
  });

  it("keeps text readable on every surface (WCAG AA, 4.5:1)", () => {
    for (const fg of ["--text", "--text-2", "--muted"]) {
      for (const bg of ["--bg", "--surface", "--surface-2", "--surface-3"]) {
        expect(contrast(hex(fg), hex(bg)), `${fg} on ${bg}`).toBeGreaterThanOrEqual(4.5);
      }
    }
  });

  it("keeps status colours readable on cards", () => {
    for (const fg of ["--accent", "--warn", "--hot"]) {
      expect(contrast(hex(fg), hex("--surface-2")), fg).toBeGreaterThanOrEqual(4.5);
    }
  });

  it("keeps text on every accent the user can pick readable", () => {
    for (const a of accents) {
      expect(contrast(hex("--on-accent"), a.value.toLowerCase()), a.name).toBeGreaterThanOrEqual(4.5);
      expect(contrast(a.value.toLowerCase(), hex("--surface-2")), `${a.name} on a card`).toBeGreaterThanOrEqual(4.5);
    }
  });
});
