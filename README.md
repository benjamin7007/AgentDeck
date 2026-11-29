<p align="center">
  <img src="assets/workbench-logo.png" alt="" width="112" />
</p>

<h1 align="center">我的 AI 工作台 · My AI Workbench</h1>

<p align="center">Manage agent skills and keep reusable prompts in one desktop app.</p>

[简体中文](README.zh-CN.md)

## What you can do

- **Skill management** — Import skills from local folders, Git repositories, archives, or the marketplace. Deploy them to tools such as Claude Code, Codex, and Cursor from global or project workspaces. Use presets to group skills and the Backup page to restore or sync the skill library.
- **Prompt Library** — Save, edit, tag, search, and favorite prompts. Write variables such as `{{file}}` in the body, fill them in before use, then preview and copy the result. Desktop prompts are stored as Markdown files separately from Git Skill backups.

## Quick start

1. Open **Install Skills** to add a skill. Then choose a target agent in **Global Workspace** or open a project to deploy project-local skills.
2. Open **Prompt Library** from the dashboard or sidebar and select **New prompt**. Try `Review {{file}} and list the most important issues.` Fill in `file`, then select **Copy prompt**.
3. Open **Backup** to set up Git history and sync for your skills.

## Install and develop

See the [project releases](https://github.com/benjamin7007/AgentDeck/releases) for available desktop installers. To build from source, install Node.js 20.19+ or 22.12+, a stable Rust toolchain, and the [Tauri system dependencies](https://v2.tauri.app/start/prerequisites/) for your platform.

```bash
git clone https://github.com/benjamin7007/AgentDeck.git
cd AgentDeck
npm ci
npm run tauri:dev
```

For a browser preview, run `npm run dev` and open `http://127.0.0.1:1420/prompts`. Prompt workflows run in the browser. Skill scanning and deployment use the desktop backend.

Run `npm test` and `npm run lint` for frontend checks, `cargo test --manifest-path src-tauri/Cargo.toml` for backend tests, and `npm run tauri:build` to create a desktop bundle.

## Edit a Skill

Open a managed Skill in the library and switch to **Files**. Select `SKILL.md` or another text file and choose **Edit file**. The Agent’s Skill detail also links to the managed editor. Saving updates the library copy. Symlink deployments see the changes directly, and copied deployments can be updated through the existing sync controls. If a file changed on disk during editing, the workbench keeps the draft so you can copy it or reload the file.

The Skill detail’s **History** tab keeps the latest 100 file edits and restores made in AgentDeck on this device. Open an entry to compare the before and after versions or restore either one. Restoring a version creates a new entry. History is stored in the local database.

## Agent configuration

Select an Agent in Global Workspace to open its **Configuration** dashboard. The dashboard shows locally detected MCP servers, plugins, extensions, and configuration files alongside the existing Skills tab. Select a rule to edit its source file. If it changed elsewhere while you were editing, the app keeps your draft and asks you to reload before saving. The dashboard lists configuration metadata and keeps credentials out of the inventory.

## Prompt library

Write `{{name}}` for a field, `{{audience: engineers}}` for a default, or `{{tone: friendly | formal}}` for a dropdown. Switch between Use, Read, and Split to fill a template or view its Markdown. The editor previews Markdown beside the source.

The desktop app stores prompts as Markdown files in the application data directory. Use **Open Markdown folder** to work with the files directly, and refresh the library after external edits. Create folders from the sidebar filter. Deleting a prompt moves it to Trash, where it can be restored or permanently deleted. Existing desktop prompts are imported automatically. Browser preview stores a separate library in the browser.

Open **Quick access** in the app or press **Ctrl+Shift+Space** on Linux/Windows or **Cmd+Shift+Space** on macOS. Pick a prompt, fill its fields, and paste into the previously focused app. Automatic paste uses X11 on Linux and needs Accessibility permission on macOS. Copy is available when automatic paste cannot run. Clipboard history is opt-in, held in memory, and cleared when disabled or when the app quits.

## Personal context

Use the sidebar to edit a local main context, review agent changes, preview distribution, restore original files and explicitly publish through the existing Skill backup repository. Codex, Claude Code, Gemini CLI and Antigravity are supported. Shared physical files are written once; unmanaged text is preserved. Incoming repository context never replaces the main context automatically. First publication enables protocol v3: upgrade other devices first, because old clients do not automatically become read-only. Two-sided context conflicts pause the shared branch until review. Chat history, automatic memories and project rules are excluded; files must be unlinked UTF-8 text no larger than 256 KiB. Browser mode is preview-only.

## Let your agents manage skills

Claude Code, Codex, Cursor and the rest can install a skill, deploy it to another agent, or report what is where — by driving My AI Workbench rather than writing into an agent's folder behind its back. That is what keeps source metadata, preset membership, update tracking and cross-agent deployment state intact.

The Dashboard offers a one-time setup: pick the agents that should be able to do it, and the app installs the [`manage-skills`](skills/manage-skills/SKILL.md) skill and deploys it to exactly those. Afterwards it is an ordinary library skill — adding or removing an agent is the agent badge row on its own card. No PATH setup is involved: the app publishes a copy of its CLI where agents look for it.

It is also an ordinary published skill, so it can be installed without the app:

```bash
npx skills add xingkongliang/skills-manager
```

## Backup & Multi-Device Sync

The **Backup** page (sidebar) keeps your skill library versioned in a Git repository. One device gets versioned backup with restorable snapshots; several devices connected to the same repository stay in sync with each other automatically. The remote stays a plain Git repository — you can `git clone` it anywhere, no lock-in.

### Connect

- **Sign in with GitHub** (recommended): an 8-digit device-flow sign-in creates a private `skills-manager-backup` repository for you. The token is stored in the OS keychain — never in files or the repo config.
- **Advanced**: paste any Git URL (HTTPS + PAT, SSH, self-hosted) under **Settings → Git Sync Configuration**.
- On a new machine with an empty library, the first launch asks: **start fresh, or restore from a backup?**

### How syncing works

- **Automatic**: local changes are committed and pushed in the background a couple of minutes after you stop editing; updates pushed by your other devices are merged in and pushed back automatically. **Back Up Now** is always available for an immediate run, and every backup in the history shows which device made it.
- **Skill-aware merging**: changes are merged per skill, not per text line — renaming a skill on one machine combines cleanly with editing its content on another.
- **Conflicts never block or overwrite**: if the same skill was edited on two devices at once, everything else syncs normally while that skill keeps your local version and appears under **Needs attention** (also badged on its card in the Library). Pick **keep mine / use remote / keep both** — a safety snapshot is taken before any choice is applied, so every decision is undoable.
- **Snapshots & restore**: manual backups create snapshot versions; open the Backup page history to restore any of them. A restore first saves the current state as its own snapshot.

### What's included

Skills, tags, presets, and per-agent skill toggles are backed up. Secrets (API keys, tokens, proxy settings) and machine-specific wiring never leave the machine. Skills over 100 MB stay local and are excluded from backup automatically (labeled on the Backup page). The SQLite database is not in Git — it stores metadata that is rebuilt from the skill files.

### Disconnecting

The Backup page offers three levels: **disconnect this machine** (other devices and remote data untouched), **revoke the GitHub authorization**, or **delete the remote backup** entirely (routed through GitHub's own type-the-name confirmation).

## Supported Tools

56 agents are supported out of the box, including:

Claude Code · Codex · Cursor · GitHub Copilot · Gemini CLI · GitLab Duo · OpenCode · OpenClaw · Hermes Agent · OpenHands · Cline · Goose · Windsurf · Continue · Grok · Antigravity · Qwen Code · ZCode · Crush · Kilo Code · Roo Code · Amp · Kiro CLI · Droid · TRAE IDE · Warp · Qoder · CodeBuddy · MiniMax Code

**Settings** lists them all, leading with the ones detected on your machine. You can also add custom tools there and manage their skills the same way.

## Tech Stack

| Layer | Tech |
|-------|------|
| Frontend | React 19, TypeScript, Vite, Tailwind CSS |
| Desktop | Tauri 2 |
| Backend | Rust |
| Storage | SQLite (`rusqlite`) |
| i18n | react-i18next |

## CLI

The repository includes an agent-friendly CLI built on the same Rust shared core used by the desktop app. Both the CLI and the desktop app go through the same SQLite database, central library, and sync engine.

```bash
# Look around
npm run cli -- skills list
npm run cli -- skills show db

# Install into the library (does NOT deploy to any agent by itself)
npm run cli -- skills install ./my-skill
npm run cli -- skills install https://github.com/foo/bar/tree/main/skills/baz
npm run cli -- skills install vercel-labs/agent-skills@react-best-practices
npm run cli -- skills install https://www.skills.sh/site/uizze.com/ui-radar # website-synced skill

# Put it into the agents that should have it, then check
npm run cli -- skills deploy react-best-practices --agent claude_code --agent codex
npm run cli -- skills status react-best-practices

# Pull upstream changes, and adopt what an agent already has
npm run cli -- skills check --all
npm run cli -- skills update --all
npm run cli -- skills adopt ~/.claude/skills --dry-run
```

`--help` on any group or subcommand prints the full surface — the groups below
each carry more than these examples show. `--dry-run` is available on selected
commands, including `skills deploy/undeploy/sync/remove/adopt` and
`presets deploy/undeploy/delete`; check each subcommand's help before using it.
`skills remove` requires `--yes` for actual deletion.

Available command groups:
- `repo` — inspect or change the configured base directory
- `agents` (`tools` alias) — list agents, globally enable or disable them, and add custom agents (`add-custom`)
- `skills` — manage the central library and real per-agent deployments (`deploy / undeploy / status`)
- `presets` — create, update, delete, organize, deploy, undeploy, and inspect presets
- `git` — operate on the git-backed `skills/` repository (`clone`, `pull`, `push`, `commit`, `versions`, `restore`)

Extra flags:
- `--skills-root <path>` — operate on a cloned/exported skills repo directly instead of the local app default. The manager's state (DB, presets, cache, logs) lives in `~/.skills-manager/external/<name>-<hash>/`, namespaced by the canonical path of the skills root, so the external checkout itself stays clean.
- `--json` — machine-readable output for scripts/agents. Failures print `{"ok": false, "code": …, "message": …}` on stderr with a non-zero exit. A deployment refused because the target is not ours carries the paths as data (`code: "TARGET_CONFLICT"`, `details.conflicts[].path`) so a caller can name the directory in the way instead of quoting a sentence.

```bash
npm run -s cli -- --skills-root /path/to/my-skills --json skills list
```

### Agents inside WSL

The Windows app cannot create links inside WSL, so it can only copy skills there. If your agents live in WSL, run the Linux CLI inside WSL instead — it keeps its own library there and deploys with real symlinks:

```bash
mkdir -p ~/.local/bin && curl -L -o ~/.local/bin/skills-manager-cli \
  https://github.com/xingkongliang/skills-manager/releases/latest/download/skills-manager-cli-Linux-x64
chmod +x ~/.local/bin/skills-manager-cli
export PATH="$HOME/.local/bin:$PATH"
skills-manager-cli agents add-custom hermes-work --path ~/.hermes/profiles/work/skills
skills-manager-cli skills install ./my-skill
skills-manager-cli skills deploy my-skill --agent hermes-work
```

### Where the binary lives

At startup the app publishes a copy of its own CLI to `~/.skills-manager/bin/skills-manager-cli`, always matching the running app, so agents can find it without anything on your PATH. A `.version` stamp beside it is written only after the copy is verified and removed before each republish, so a copy that failed — a binary held open on Windows, say — is never presented as usable.

Putting the CLI on your *own* PATH, for typing commands yourself, is separate:

```bash
npm run cli:install
# equivalent to:
# cargo install --path src-tauri --bin skills-manager-cli --locked --force
```

This drops the binary at `~/.cargo/bin/skills-manager-cli`. Re-run after pulling updates to refresh it.

Official releases also publish standalone CLI binaries for macOS arm64/x64, Windows x64, and Linux x64. Download the matching `skills-manager-cli-*` asset, make it executable on macOS/Linux, and place it on PATH.

### Concurrent use with the desktop app

The CLI and desktop app share the same SQLite database and repository lock. The app's filesystem watcher normally refreshes after CLI metadata or deployment changes. If the app was suspended while a command ran, trigger one manual refresh.

## Build

```bash
npm run tauri:build
npm run cli:build
```

## Project origins and license

My AI Workbench builds on [skills-manager](https://github.com/xingkongliang/skills-manager). Prompt templates were inspired by [prompt-code](https://github.com/karamage/prompt-code). The project is available under the [MIT License](LICENSE).
