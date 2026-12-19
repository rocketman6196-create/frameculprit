/**
 * The fixed colours of tokens.css, for places that can't read CSS variables (the share card is drawn on a canvas).
 * Keys are the token names without the leading dashes, so tokens.test.ts can check each one against tokens.css.
 */
export const PALETTE = {
  bg: "#0b0c0e",
  surface: "#131518",
  "surface-2": "#1b1e22",
  border: "#2a2e35",
  text: "#eef0f2",
  "text-2": "#c8cdd3",
  muted: "#9ba3ad",
} as const;
