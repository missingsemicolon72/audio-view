import js from "@eslint/js";
import { defineConfig, globalIgnores } from "eslint/config";
import prettier from "eslint-config-prettier";
import globals from "globals";
import tseslint from "typescript-eslint";

export default defineConfig(
  globalIgnores(["dist", "node_modules"]),
  js.configs.recommended,
  tseslint.configs.recommendedTypeChecked,
  {
    languageOptions: {
      globals: globals.browser,
      parserOptions: { projectService: true, tsconfigRootDir: import.meta.dirname },
    },
    // CLAUDE.md section 14: strict TypeScript, no `any`.
    rules: { "@typescript-eslint/no-explicit-any": "error" },
  },
  {
    // Plain JS files (this config) are not in tsconfig, so skip type-aware rules for them.
    files: ["**/*.js"],
    extends: [tseslint.configs.disableTypeChecked],
    languageOptions: { globals: globals.node },
  },
  {
    // Node scripts (the frame harness runner and its tests): untyped JS that runs in Node,
    // but the page it drives is a browser, so `window` stays known inside page.evaluate.
    files: ["scripts/**/*.mjs"],
    extends: [tseslint.configs.disableTypeChecked],
    languageOptions: { globals: { ...globals.node, window: "readonly" } },
  },
  // Must stay last: turns off style rules that would fight Prettier.
  prettier,
);
