import js from "@eslint/js";
import tseslint from "typescript-eslint";
import reactHooks from "eslint-plugin-react-hooks";
import i18next from "eslint-plugin-i18next";
import globals from "globals";

export default tseslint.config(
  { ignores: ["dist", "target", "src-tauri", "src/shared/ipc/bindings"] },
  js.configs.recommended,
  ...tseslint.configs.recommended,
  {
    files: ["src/**/*.{ts,tsx}"],
    languageOptions: { globals: globals.browser },
    plugins: { "react-hooks": reactHooks, i18next },
    rules: {
      ...reactHooks.configs.recommended.rules,
      // RF-UI-03: no user-facing literal text in components.
      "i18next/no-literal-string": ["error", { mode: "jsx-only", "jsx-attributes": { include: ["title", "aria-label", "placeholder", "alt"] } }],
    },
  },
  { files: ["src/**/*.test.{ts,tsx}", "src/test/**"], rules: { "i18next/no-literal-string": "off" } },
  // Node scripts (E2E): Node globals; `cond ? ok() : fail()` is the check style.
  { files: ["e2e/**/*.mjs", "scripts/**/*.mjs"], languageOptions: { globals: globals.node }, rules: { "@typescript-eslint/no-unused-expressions": "off" } },
);
