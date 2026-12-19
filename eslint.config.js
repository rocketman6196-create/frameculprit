// Lints the dashboard and overlay (src/). `pnpm lint` runs it; CI fails on any error.
import js from "@eslint/js";
import reactHooks from "eslint-plugin-react-hooks";
import globals from "globals";
import tseslint from "typescript-eslint";

export default tseslint.config(
  {
    // Generated (src/bindings by ts-rs), built, or not part of the web app.
    ignores: ["dist/", "src/bindings/", "src-tauri/", "website/", "gamebar-widget/", "sensors/", "scripts/", "docs/"],
  },
  js.configs.recommended,
  tseslint.configs.recommended,
  reactHooks.configs.flat.recommended,
  {
    rules: {
      // These three are written for the React Compiler, which the app doesn't use. They flag patterns used on
      // purpose here: resetting a detail view when the verdict changes, a ref read for a chip's position, and the
      // update banner's "checked 5 min ago" reading the clock. Rules of hooks and exhaustive deps stay on.
      "react-hooks/set-state-in-effect": "off",
      "react-hooks/refs": "off",
      "react-hooks/purity": "off",
    },
  },
  {
    files: ["**/*.{ts,tsx}"],
    languageOptions: { globals: globals.browser },
    rules: {
      // tsc already reports unused locals and parameters (tsconfig.json); `_name` marks one kept on purpose.
      "@typescript-eslint/no-unused-vars": ["error", { argsIgnorePattern: "^_", varsIgnorePattern: "^_" }],
    },
  },
);
