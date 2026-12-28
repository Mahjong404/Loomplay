# Loomplay 文档 / Documentation

[中文](#中文) · [English](#english)

## 中文

| 文档 | 内容与更新时机 |
| --- | --- |
| [架构](zh_cn/architecture.md) | 正式架构、模块边界、并发/渲染不变量与源码入口。架构决策生效时更新对应章节。 |
| [当前设计](zh_cn/design.md) | 正在讨论、待确认或已批准且尚待实施的专题设计。落地后及时移入 Architecture 和 ADR，并清除已完成专题。 |
| [ADR](zh_cn/adr.md) | 按架构层级与能力记录关键工程决策的背景、理由、权衡和影响。决策替换时注明关系。普通源码变更由 Git 提交记录。 |
| [上游](zh_cn/upstream.md) | 依赖来源、固定版本、本地渲染补丁、动态加载运行时与许可证。依赖或工具链变化时更新。 |
| [未来功能](zh_cn/todo.md) | 按功能组织的用户已确认后续改进及明确延期项，维护规则见该文档。 |
| [安装](zh_cn/install.md) / [功能](zh_cn/features.md) / [快捷键](zh_cn/keys.md) / [开发](zh_cn/develop.md) | Loomplay 当前安装与资源配置、用户功能、默认键鼠操作、开发构建与门禁验证指南。 |
| `maybe-todo.md` | 未确认的远期设想，仅中文维护，Git 忽略；绝不为其提前抽象或预留接口。 |
| `pre-design/` | 本地前期调研与实证记录，Git 忽略，不上传至 GitHub。 |

编辑 `docs/` 前，先读本页并定位职责对应的既有文档。优先更新现有章节，重叠内容归并到唯一主责文档；移动或删改条目时同步修正链接。正式文档在 `zh_cn/` 与 `en_us/` 中使用一致的文件名，先写中文，同次更新英文的技术语义、状态和链接。根 [README.md](../README.md) 仅保留项目介绍与文档入口，不写阶段开发流水账。

新增独立正式文档需经用户确认，并说明文件名、用途、目录与既有文档为何不足。正文直接写设计、证据、当前实现与边界，明确区分已落地能力、待实施设计与外部可选资源，不写空泛占位或自证话术。

### 项目记录与协作约定

- **Git 分支与对象格式**：仓库采用 SHA-256 Git 对象格式（`git init --object-format=sha256`）。`main` 开启分支保护（强制 `CI gate` 通过、禁止强推与删除）；`stage/phase-N` 作为阶段检查点受非快进保护（禁止强推）。日常开发按具体功能切分支（`feat/*`、`fix/*`、`docs/*`，分支名不带阶段编号），通过 PR 合入。提交信息优先使用 Conventional Commits（`feat`、`fix`、`perf`、`refactor`、`docs`、`test`、`build`、`ci`、`chore`）。
- **PR 与 Release**：PR 正文采用中英双语排版，记录架构/功能变更、验证命令与实测数据、已知限制、回退方式与重要文档变更。正式发行版本按 SemVer 命名，通过 GitHub Releases 维护面向用户的双语变更说明。
- **隔离验收产物**：本地门禁输出、测试媒体、临时数据根统一置于 `target/runs/<run-id>/`（Git 忽略），绝不读写用户主机已有 `mpv` 配置目录或修改系统文件关联。验证结束后确认无残留播放进程。

## English

| Document | Scope and when to update |
| --- | --- |
| [Architecture](en_us/architecture.md) | Adopted architecture, module boundaries, render/concurrency invariants, and source entrypoints. Update when an architectural decision takes effect. |
| [Active design](en_us/design.md) | Technical designs under discussion, awaiting approval, or approved for upcoming implementation. Move adopted boundaries to Architecture and durable rationale to ADR once shipped. |
| [ADR](en_us/adr.md) | Context, rationale, tradeoffs, and consequences of durable engineering decisions. Record supersession when replacing a prior decision. Git commits carry ordinary code changes. |
| [Upstream](en_us/upstream.md) | Dependency provenance, version pins, local renderer patch, dynamic runtime ABI, and licenses. Update when dependencies or toolchains change. |
| [Future features](en_us/todo.md) | User-confirmed follow-up items and explicitly deferred polish work, maintained under the rules in that document. |
| [Install](en_us/install.md) / [Features](en_us/features.md) / [Keys](en_us/keys.md) / [Development](en_us/develop.md) | Current Loomplay installation and optional assets, user-facing features, default keyboard/mouse controls, and development build and gate verification guides. |
| `maybe-todo.md` | Unconfirmed long-term ideas, maintained locally in Chinese only and ignored by Git; never pre-abstract or reserve interfaces for it. |
| `pre-design/` | Local pre-design research and empirical spike reports, ignored by Git and never uploaded to GitHub. |

Before editing `docs/`, read this index and locate the owning document. Update existing sections first and consolidate overlaps under the single responsible document; fix links whenever moving or removing content. Formal documents use identical filenames in `zh_cn/` and `en_us/`. Write Chinese first and synchronize the English technical meaning, status, and links in the same change. Keep the root [README.md](../README.md) focused on project introduction and documentation entrypoints rather than development progress logs.

Ask the user before adding a new standalone formal document, stating its filename, purpose, outline, and why existing documents are insufficient. State design, evidence, current implementation, and limits directly. Clearly distinguish shipped behavior, pending designs, and optional external assets.

### Project records and workflow

- **Git branches and object format**: This repository uses SHA-256 Git object format (`git init --object-format=sha256`). `main` is protected (requires `CI gate`, blocks force-pushes and deletions); `stage/phase-N` checkpoint branches block non-fast-forward updates. Feature and fix branches are named by topic (`feat/*`, `fix/*`, `docs/*` without phase numbers) and merge via PRs. Prefer Conventional Commits (`feat`, `fix`, `perf`, `refactor`, `docs`, `test`, `build`, `ci`, `chore`).
- **PRs and releases**: PRs carry bilingual English and Chinese descriptions covering functional changes, validation commands and metrics, limits, rollback steps, and important document changes. Formal releases follow SemVer with user-facing notes in GitHub Releases.
- **Isolated verification outputs**: Keep local gate JSON reports, test clips, and temporary data roots under `target/runs/<run-id>/` (Git-ignored). Never read or modify an existing host `mpv` configuration or system file associations, and ensure no test player processes remain running after verification.
