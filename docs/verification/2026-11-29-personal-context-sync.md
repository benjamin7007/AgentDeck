# 全局背景同步：实施与验证

2026-11-29，分支 `codex/personal-context-sync`，应用与内置 CLI 版本 1.46.0。

已实现本地主档编辑、已有全局文件导入、智能体改动审核、完整文件分发预览、逐目标结果、主档历史及原文件恢复。首批适配 Codex、Claude Code、Gemini CLI、Antigravity，共用物理文件只写一次；托管区块之外的原文和未编辑行换行保留。

背景与 Skill 共用备份仓库。主档、草稿、待审记录、SQLite 和原文件备份位于 Git 工作树外。只有独立确认发布的正文和校验元数据进入仓库；本机采纳远端资料不会授权上传。仓库冲突的最终正文和实际上传目的地另行预览确认。首次启用前的未审核正文也不能随普通备份、CLI、推送或快照标签上传。

分发和发布都检查版本。支持解除关联并保留文件、预览移除托管区块、单独确认移除 Git 中的背景对象。移除仓库对象保留本地主档和 Git 历史，能力声明仍为 v3。旧客户端不会因 v3 自动只读，其他设备必须先升级。

## 验证结果

| 检查 | 实际结果 |
|---|---|
| `npm test` | 188 通过，26 个测试文件 |
| `npm run lint` | ESLint、界面规范、中英文键检查通过 |
| `npm run build` | TypeScript 与 Vite 构建通过；保留已有大包和 Browserslist 提示 |
| `cargo test --release --lib personal_context` | 43 个背景模块测试通过 |
| 审查回归组 `cargo test --release --lib review_` | 20 通过，覆盖本机锁、权限边界和恢复 |
| 后端全量回归，排除下述 5 个已知基线失败 | 库 766 通过、7 忽略、5 排除；CLI 24 通过 |
| `cargo test --release --doc` | 单独运行通过；当前无文档测试用例 |
| Windows 文件 IO 模块 | 使用 `x86_64-pc-windows-msvc` 交叉类型检查通过，未执行 Windows 原生运行测试 |
| `npm run tauri:build -- --bundles app` | macOS arm64 应用与内置 CLI 构建通过 |
| 本机安装 | `/Applications/My AI Workbench.app`，Info.plist 与 CLI 均为 1.46.0；ad hoc 签名严格校验通过，进程已启动；启动日志确认前端 root 渲染和 CLI 桥更新完成 |
| 界面检查 | 浏览器实际核对中文页面、只读桥接和跨路由草稿保留；原生自动化无法取得窗口，未将原生界面点击标为通过 |

Git 测试使用临时工作树与本机 bare remote，覆盖快进、双方冲突、单独确认共享合并后保留 Skill 修改、未审核提交与标签拦截、上传地址变化、旧协议入口、CRLF 检出、重克隆保全和首次发布中断恢复。文件测试覆盖链接、过期版本、标记异常、共享路径、混合换行编辑和批次部分失败。

全量回归与桌面构建并行时，首次文档测试因 Tauri 依赖产物切换出现 E0463。停止并行构建后单独运行文档检查通过；不把第一次完整命令描述为全绿。

最初未过滤的 Rust 基线有 5 项失败。本次未过滤回归仍为同样 5 项（751 通过、5 失败、7 忽略），后续审查修复后的全量验证明确排除这 5 项，未把它们计入通过数：

- `commands::skills::tests::a_monorepo_commit_flags_only_the_skill_it_touches`
- `commands::skills::tests::one_resolution_answers_every_sibling_of_a_remote`
- `core::merge::integration_tests::ignored_file_in_the_way_blocks_with_guidance`
- `core::merge::integration_tests::remote_deletion_leaves_local_ignored_files_untouched`
- `core::merge::integration_tests::resolve_use_remote_avoids_existing_ignored_target_path`

## 独立审查与修复

对 `94ef8da..5987542` 完成一次独立、只读审查，无放弃判断的项目。四个 Critical 和十个 Important 均纳入同一轮修复，通过先复现失败、再通过的后端与界面回归验证；没有将作者自查说成第二次独立审查。

主要修复包括启用前上传缺口、目的地与分支绑定、本机采纳误授权上传、重克隆资料丢失、冲突提案遗漏、许可过期后重建、共同祖先展示、远端能力检查、CRLF、专属段改动导致主档回退、异常标记修复、预览编辑的字节保留、本机操作不受网络锁阻塞，以及首次发布中断与解除关联流程。

两项实现判断：

- 将旧克隆测试中的任意 protocol JSON 换成有效 v2 标记，仍保留远端/本机哨兵字段；能力校验有意拒绝损坏的协议。代价是旧库中已损坏的协议需要修复，不能再被静默接受。
- 为本功能准备 1.46.0。现有 CLI 桥会复用同版本缓存，继续使用 1.45.0 可能保留旧备份逻辑。代价是占用一个新的次版本号；此步骤未创建远程 tag 或 Release。

两项 Minor 暂缓：

- 在分发成功反馈中加入各工具的新会话或重载提示；README 已说明这一使用条件。
- 为已消费预览、操作记录和已解决冲突固定引用增加清理策略；当前恢复记录保留在本机。

## 产物、回滚与实测边界

构建产物位于 `src-tauri/target/release/bundle/macos/My AI Workbench.app`，已安装到 `/Applications/My AI Workbench.app`。上一版保存在 `/Users/bytedance/Library/Application Support/AgentDeck/deployment-backups/20261129-192553/My AI Workbench.app`，回滚时先退出应用，再用该目录恢复应用本体；应用数据和背景文件不随应用本体回滚。

测试未修改用户真实智能体背景文件，未上传个人背景，也未发布本功能的远程 Release。Codex CLI 0.171.0-alpha.13.2、Gemini CLI 0.71.1 已在本机确认版本；没有为验证加载效果而改写这些工具的实际全局文件。四种智能体的新会话加载、Windows/Linux 原生运行仍待真实使用验证。
