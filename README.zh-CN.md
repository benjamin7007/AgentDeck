<p align="center">
  <img src="assets/workbench-logo.png" alt="" width="112" />
</p>

<h1 align="center">我的 AI 工作台</h1>

<p align="center">在一个桌面应用里管理 Agent 的 Skills，收藏和复用常用 Prompt。</p>

[English](README.md)

## 主要功能

- **Skill 管理**：从本地目录、Git 仓库、压缩包或市场导入 Skill，部署到 Claude Code、Codex、Cursor 等工具。支持全局和项目工作区、Preset 以及技能库备份。
- **Prompt 收藏**：新建、编辑、打标签、搜索和标星。在正文中写 `{{文件}}` 这样的变量，填值后可以预览并一键复制。桌面 Prompt 单独保存为 Markdown 文件，Prompt 不进入 Git 备份。

## 快速上手

1. 打开「安装技能」导入 Skill，再进入「全局工作区」或项目工作区，选择要部署的 Agent。
2. 从首页或侧栏打开「Prompt 收藏」，点击「新建 Prompt」。在正文中输入 `请审查 {{文件}}，列出最重要的问题。`，填写文件名后点击「复制 Prompt」。
3. 如需为技能库保留历史版本或在多台设备间同步，打开「备份」配置 Git。

## 安装与开发

已提供的桌面安装包见[项目发行页](https://github.com/benjamin7007/AgentDeck/releases)。从源码运行需要 Node.js 20.19+ 或 22.12+、稳定版 Rust，以及对应平台的 [Tauri 系统依赖](https://v2.tauri.app/start/prerequisites/)。

```bash
git clone https://github.com/benjamin7007/AgentDeck.git
cd AgentDeck
npm ci
npm run tauri:dev
```

浏览器预览可用 `npm run dev`，然后访问 `http://127.0.0.1:1420/prompts`。浏览器支持 Prompt 收藏操作，技能扫描和部署依赖桌面后端。

前端检查运行 `npm test` 和 `npm run lint`，后端测试运行 `cargo test --manifest-path src-tauri/Cargo.toml`，桌面打包运行 `npm run tauri:build`。

## 编辑 Skill

在技能库中打开已托管的 Skill，进入「文件」，选择 `SKILL.md` 或其他文本文件后点击「编辑文件」。也可以从 Agent 的技能详情进入同一个编辑器。保存会更新技能库版本。符号链接部署会直接看到修改，复制部署可通过现有同步操作更新。如果文件在编辑期间已被外部修改，工作台会保留草稿，方便复制或重新读取。

Skill 详情的「历史」显示本机最近 100 次通过工作台保存或恢复的文件改动。点开记录可对比改动前后内容，恢复任一版本也会生成一条记录。记录存放在本机数据库。

## Agent 配置看板

在全局工作区点开一个 Agent，即可查看「配置看板」。可查看本机识别到的 MCP 服务、插件、扩展和配置文件，原有的技能管理仍在「技能」页。选择规则即可编辑并保存到原文件。如果文件在编辑期间被外部修改，应用会保留草稿并提示重新读取。看板只展示配置摘要，凭据不会显示在清单中。

## Prompt 文件库

`{{名称}}` 创建输入框，`{{读者: 工程师}}` 设置默认值，`{{语气: 友好 | 正式}}` 创建下拉菜单。收藏页提供「使用」「阅读」「分屏」视图，编辑时也可以边写边看 Markdown 预览。

桌面版把 Prompt 保存为应用数据目录中的 Markdown 文件。点「打开 Markdown 文件夹」可直接查看和编辑文件，外部修改后刷新收藏页。可在文件夹筛选器旁新建文件夹。删除会先进入回收站，可恢复或永久删除。已有桌面收藏会自动迁移，浏览器预览使用浏览器内独立的收藏库。

从应用里打开「快捷调用」，或按 **Ctrl+Shift+Space**（Linux、Windows）或 **Cmd+Shift+Space**（macOS）。选中 Prompt 并填写变量后，可粘贴到此前获得焦点的应用。Linux 自动粘贴需要 X11，macOS 需要辅助功能权限。无法自动粘贴时可以复制。剪贴板历史默认关闭，启用后仅在内存中保存，关闭功能或退出应用即清除。

## 让你的 Agent 来管理 Skills

Claude Code、Codex、Cursor 等可以替你装一个 Skill、把它部署到另一个 Agent、或者报告哪个 Agent 有什么——做法是驱动 我的 AI 工作台，而不是绕过它直接往 Agent 目录里写。这正是来源元数据、Preset 归属、更新追踪和跨 Agent 部署状态得以保全的原因。

Dashboard 上有一个一次性入口：勾选哪些 Agent 可以这么做，应用就把 [`manage-skills`](skills/manage-skills/SKILL.md) 装进技能库并只部署给这些 Agent。之后它就是一个普通的库内 Skill——增减 Agent 走它自己卡片上的 Agent 图标行。全程不需要配置 PATH：应用会把自己那份 CLI 发布到 Agent 会去找的位置。

它同时也是一个正常发布的 Skill，不装应用也能直接装：

```bash
npx skills add xingkongliang/skills-manager
```

## 全局背景

从侧栏打开「全局背景」，维护 Codex、Claude Code、Gemini CLI 和 Antigravity 共用的个人背景与协作偏好。

1. 编辑或从已有全局文件载入草稿，点击「保存主档」。主档只保存在本机，不会立即写入智能体文件或 Git。
2. 选择目标，点击「预览分发」。检查完整文件，可编辑专属内容；更新预览并确认后才写入。Gemini 与 Antigravity 共用的文件只写一次，托管区块之外的文字会保留。
3. 智能体修改文件后，打开页面、重新聚焦应用或点击「检查本地改动」。在待审核列表查看完整差异，编辑最终主档并确认合并，或忽略这一版本。合并后仍需单独预览分发。

「主档历史」可恢复旧主档，也可预览恢复分发前的完整原文件。目标可解除关联并保留原文件，或预览移除托管区块；仓库背景也有单独的移除确认。保存、审核、恢复和写入均检查版本；来源变化时会拒绝过期操作并保留界面草稿。

远程背景与 Skill 共用现有备份仓库和分支。先连接备份，再点击「预览远程发布」检查正文与实际远端，确认后提交并同步。主档、草稿、提案、SQLite 和原文件备份留在本机；只有确认发布的 `personal-context/PROFILE.md` 及校验元数据进入仓库。远端背景更新需审核后才进入本地主档，不自动分发。

首次发布启用协议 v3，请先升级其他仍操作同一备份的设备。已安装的旧客户端不会自动只读。双方均修改仓库背景时，整个分支同步会暂停。审核到本地主档后，另行预览并确认最终正文的远程发布，才能继续；普通智能体待审改动不阻断 Skill 备份。

本功能不收集聊天、自动记忆或项目规则。链接文件会被拒绝，文件须为不超过 256 KiB 的 UTF-8 文本。工具通常需要新会话或重新加载才使用修改后的全局文件。浏览器仅供界面预览，文件读写依赖桌面后端。

## 备份与多设备同步

侧边栏的 **备份** 页把技能库托管在一个 Git 仓库里：单台设备是带版本历史、可恢复快照的备份；多台设备连接同一仓库时会自动保持一致。远端始终是纯 Git 仓库——随时可以 `git clone` 走，没有锁定。

### 连接

- **使用 GitHub 登录**（推荐）：输入 8 位码完成授权，应用会自动创建私有仓库 `skills-manager-backup`。令牌只存在系统钥匙串里，绝不落入文件或仓库配置。
- **高级方式**：在 **设置 → Git 同步配置** 粘贴任意 Git 地址（HTTPS + PAT、SSH、自建服务均可）。
- 新机器上技能库为空时，首次启动会询问：**全新开始，还是从备份恢复？**

### 同步如何工作

- **全自动**：本地改动停止编辑约两分钟后自动提交并上传；其他设备推送的更新会自动合并进来并推送回去。随时可点 **立即备份**，备份历史会显示每一条来自哪台设备。
- **按技能合并**：同步以技能为单位而非文本行——一台设备改名、另一台改内容，会自动正确组合。
- **冲突不阻塞、不覆盖**：同一技能在两台设备被同时修改时，其余技能照常同步，该技能保留本机版本并进入 **需要处理** 列表（技能卡上也有徽章）。三选一：**保留本机 / 使用远端 / 两个都保留**——应用任一选择前都会先建安全快照，每个决定都可撤销。
- **快照与恢复**：手动备份会创建快照版本，在备份页历史中可恢复任意一个；恢复前会先把当前状态存为新快照。

### 备份包含什么

技能文件、标签、Preset 及每个 Agent 的技能开关会被备份；启用全局背景后，还包括你确认发布的背景版本。机密信息（API Key、令牌、代理配置）和本机接线永不上传。超过 100 MB 的技能自动留在本机、不进备份（备份页会标注）。SQLite 数据库不进 Git——其中的元数据可从技能文件重建。

### 断开连接

备份页提供三档：**断开本机**（其他设备与远端数据不受影响）、**撤销 GitHub 授权**、以及 **删除远端备份**（经 GitHub 原生的输入仓库名确认流程）。

## 支持的工具

开箱支持 56 个 Agent，包括：

Claude Code · Codex · Cursor · GitHub Copilot · Gemini CLI · GitLab Duo · OpenCode · OpenClaw · Hermes Agent · OpenHands · Cline · Goose · Windsurf · Continue · Grok · Antigravity · Qwen Code · ZCode · Crush · Kilo Code · Roo Code · Amp · Kiro CLI · Droid · TRAE IDE · Warp · Qoder · CodeBuddy · MiniMax Code

**设置**页会列出全部，并优先展示在你机器上检测到的那些。你也可以在那里添加自定义工具，以相同方式管理其 Skills。

## 技术栈

| 层 | 技术 |
|----|------|
| 前端 | React 19、TypeScript、Vite、Tailwind CSS |
| 桌面 | Tauri 2 |
| 后端 | Rust |
| 存储 | SQLite（`rusqlite`） |
| 国际化 | react-i18next |

## CLI

仓库包含一个面向 agent 的 CLI，和桌面应用共用同一套 Rust core——同一个 SQLite 数据库、同一个中央技能库、同一套同步引擎。

```bash
# 看一眼现状
npm run cli -- skills list
npm run cli -- skills show db

# 装进技能库（默认不会自动部署到任何 Agent）
npm run cli -- skills install ./my-skill
npm run cli -- skills install https://github.com/foo/bar/tree/main/skills/baz
npm run cli -- skills install vercel-labs/agent-skills@react-best-practices

# 部署给该有它的 Agent，然后核对
npm run cli -- skills deploy react-best-practices --agent claude_code --agent codex
npm run cli -- skills status react-best-practices

# 拉上游更新；把 Agent 里已有的技能纳管进来
npm run cli -- skills check --all
npm run cli -- skills update --all
npm run cli -- skills adopt ~/.claude/skills --dry-run
```

任何命令组或子命令加 `--help` 都会打印完整用法——下面几个组能做的远不止上面这些例子。部分命令支持 `--dry-run`，包括 `skills deploy/undeploy/sync/remove/adopt` 和 `presets deploy/undeploy/delete`；使用前请查看对应子命令的帮助。实际执行 `skills remove` 还需要 `--yes`。

可用命令分组：
- `repo`：查看或修改当前 base directory
- `agents`（兼容别名 `tools`）：列出 Agent、全局启用或禁用 Agent，以及添加自定义 Agent（`add-custom`）
- `skills`：管理中央库、标签，以及 skill 在各 Agent 中的真实部署
- `presets`：创建、修改、删除、整理、部署或撤下 Preset
- `git`：操作 git 管理的 `skills/` 仓库（`clone`、`pull`、`push`、`commit`、`versions`、`restore`）

额外参数：
- `--skills-root <path>`：直接针对某个已 clone / 已导出的 skills repo 操作，而不是本机 app 默认目录。manager 的状态（DB、scenarios、cache、logs）会落在 `~/.skills-manager/external/<name>-<hash>/`，按 skills root 的规范化路径分目录隔离，外部仓库本身保持干净。
- `--json`：给脚本 / agent 使用的机器可读输出。失败时在 stderr 打印 `{"ok": false, "code": …, "message": …}` 并以非零码退出。因目标不属于我们而被拒绝的部署会把路径作为数据带出来（`code: "TARGET_CONFLICT"`、`details.conflicts[].path`），调用方可以直接指出是哪个目录挡路，而不是转述一句话。

```bash
npm run -s cli -- --skills-root /path/to/my-skills --json skills list
```

### Agent 在 WSL 里

Windows 版应用无法在 WSL 里建链接，只能复制。如果你的 agent 都装在 WSL 里，请在 WSL 内直接使用 Linux 版 CLI：它在 WSL 里维护自己的技能库，并用真正的软链接部署：

```bash
mkdir -p ~/.local/bin && curl -L -o ~/.local/bin/skills-manager-cli \
  https://github.com/xingkongliang/skills-manager/releases/latest/download/skills-manager-cli-Linux-x64
chmod +x ~/.local/bin/skills-manager-cli
export PATH="$HOME/.local/bin:$PATH"
skills-manager-cli agents add-custom hermes-work --path ~/.hermes/profiles/work/skills
skills-manager-cli skills install ./my-skill
skills-manager-cli skills deploy my-skill --agent hermes-work
```

### 二进制放在哪

应用启动时会把自己那份 CLI 复制到 `~/.skills-manager/bin/skills-manager-cli`，版本永远与正在运行的应用一致，Agent 不需要你改 PATH 就能找到它。旁边的 `.version` 标记只在副本校验通过后才写、每次重新发布前先删——所以一次失败的复制（比如 Windows 上二进制正被占用）绝不会被当成可用的。

把 CLI 放到**你自己**的 PATH 上手敲命令，是另一件事：

```bash
npm run cli:install
# 等价于：
# cargo install --path src-tauri --bin skills-manager-cli --locked --force
```

二进制会装到 `~/.cargo/bin/skills-manager-cli`。代码更新后再跑一次即可刷新。

正式 Release 也会提供 macOS arm64/x64、Windows x64、Linux x64 的独立 CLI 文件。下载对应的 `skills-manager-cli-*`，在 macOS/Linux 添加可执行权限后放入 PATH 即可。

### 与桌面应用并发使用

CLI 和桌面应用共享同一个 SQLite 数据库及仓库锁。CLI 修改 metadata 或 Agent 部署后，桌面应用通常会通过文件监听自动刷新；如果应用当时处于休眠状态，手动刷新一次即可。

## 构建

```bash
npm run tauri:build
npm run cli:build
```

## 项目来源与许可证

本项目基于 [skills-manager](https://github.com/xingkongliang/skills-manager) 开发，Prompt 模板交互参考了 [prompt-code](https://github.com/karamage/prompt-code)。项目采用 [MIT 许可证](LICENSE)。
