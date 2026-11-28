# Repository Guidelines

## Project Structure & Module Organization

AgentDeck is a React and TypeScript desktop app backed by Tauri and Rust. Route-level screens live in `src/views/`, shared UI in `src/components/`, and frontend utilities and the Tauri bridge in `src/lib/`. Rust command handlers live in `src-tauri/src/commands/`, shared backend logic in `src-tauri/src/core/`, and the CLI in `src-tauri/src/bin/`. Images and icons live under `assets/`, `public/`, `src/assets/`, and `src-tauri/icons/`.

## Build, Test, and Development Commands

- `npm ci` installs dependencies from the lockfile.
- `npm run dev` starts Vite for frontend development. Use `npm run tauri:dev` for desktop flows that invoke Rust commands.
- `npm run build` type-checks TypeScript and bundles the frontend. `npm run tauri:build` builds desktop bundles.
- `npm run lint` runs ESLint and checks UI style and translations.
- `npm test` runs Vitest. Use `npm test -- src/lib/skillRows.test.ts` to run one file.

## Coding Style & Naming Conventions

Use two spaces in TypeScript and TSX, PascalCase for component filenames, and camelCase for hooks and utilities. Run `cargo fmt --manifest-path src-tauri/Cargo.toml` for Rust changes. Use theme tokens such as `bg-surface` and `text-primary`. Add UI strings to both `src/i18n/en.json` and `src/i18n/zh.json` with matching keys and placeholders.

## Testing Guidelines

Place Vitest tests beside their source as `*.test.ts` or `*.test.tsx`. Run `cargo test --manifest-path src-tauri/Cargo.toml` for backend changes. Check desktop behavior on the affected platforms when changing filesystem paths, symlinks, or clipboard integration.

## Commit & Pull Request Guidelines

Follow the history’s `type(scope): summary` pattern, such as `fix(sync): handle existing skill deployments`. In pull requests, explain the behavior change, include verification commands and their results, link relevant issues, and attach screenshots for visible changes.
