import js from '@eslint/js';
import prettier from 'eslint-config-prettier';
import reactHooks from 'eslint-plugin-react-hooks';
import reactRefresh from 'eslint-plugin-react-refresh';
import { defineConfig, globalIgnores } from 'eslint/config';
import globals from 'globals';
import tseslint from 'typescript-eslint';

const forbidImports = (folders, message) => ({
  'no-restricted-imports': ['error', { patterns: [{ regex: `/(${folders})/`, message }] }],
});

export default defineConfig([
  globalIgnores(['dist', 'src-tauri', 'coverage']),
  {
    files: ['**/*.{ts,tsx}'],
    extends: [
      js.configs.recommended,
      tseslint.configs.recommended,
      reactHooks.configs.flat.recommended,
      reactRefresh.configs.vite,
    ],
    languageOptions: {
      ecmaVersion: 2022,
      globals: globals.browser,
    },
  },
  // 引用方向：页面、外壳 → 功能 → 公共部分。写反了说明放错了地方，挪过去，不要在这里开例外
  {
    files: ['src/{api,components,hooks,lib,skin,theme}/**'],
    rules: forbidImports('features|layouts|pages', '公共部分不能引用功能、外壳和页面'),
  },
  {
    files: ['src/features/**'],
    rules: forbidImports('layouts|pages', '功能不能引用外壳和页面'),
  },
  prettier,
]);
