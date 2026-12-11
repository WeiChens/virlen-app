<div align="center">
  <img src="public/logo.png" alt="Virlen 未霖 Logo" width="120" height="120">
  <h1 align="center">Virlen 未霖</h1>
</div>

**中文** | [English](./README.md) 

![Tauri](https://img.shields.io/badge/Tauri-2.x-purple)![Rust](https://img.shields.io/badge/Rust-core-000000)![React](https://img.shields.io/badge/React-19-61DAFB)

## 简介

Virlen 未霖 是一款**全能型 AI 智能体桌面客户端**。它不是某个厂商 API 的聊天壳子，而是一个跑在本地的智能体运行时，
外面套着一间顺手的工作区。

给它一个目标：它读你的文件、在真正的沙箱里跑命令、用完全不出本机的视觉模型看截图，而且你关掉窗口它照样在干活。
供应商可插拔，39 个工具全部原生执行，智能体循环与你的数据一起放在 Rust 那边。

> **状态**：v1.1.74，持续迭代中。Windows 是主要目标平台；macOS / Linux 共用同一套核心。

## 特性

- **多供应商，一个会话** — 兼容 OpenAI 协议端点、Anthropic Messages、Gemini。自定义 Base URL、请求头、
  按模型设置推理档位，会话中途换模型不丢上下文。
- **39 个原生工具，不是 JS 桥** — 带哈希校验的文件编辑、文档解析（PDF / Word / Excel / PPT）、ripgrep 搜索、
  命令执行、后台服务、MCP 资源、知识库、长期记忆。一个工具就是一次 Rust 函数调用。
- **端侧视觉** — UI 元素检测、OCR（中/英）、254 类物体、81 种图标，由
  [Quasivision](https://crates.io/crates/quasivision) 驱动，跑在 ONNX Runtime（DirectML / CoreML）上。
  即便模型本身不支持看图，它也能"看见"你的截图——图片在请求离开本机之前就被本地分析结果替换掉了。
- **真正的操作系统级沙箱** — 每条命令都在内核强制的写隔离边界内运行：Windows 上受限令牌 + NTFS ACL + Job Object，
  Linux 上 Landlock，macOS 上 Seatbelt。每个工具都有三态权限（`allow` / `ask` / `deny`），每条命令都有风险分类。
- **随处暂停，原地恢复** — 一轮运行就是一个快照。工具调用卡在等你确认时，会话已经落盘。关掉应用再打开，
  智能体从那一步继续——它绝不会重跑一个已经产出结果的步骤。
- **不打断前缀缓存的压缩** — 超长对话由模型自己总结，压缩请求与聊天请求同构，所以前缀缓存照样命中
  （实测 54% → 98%+）。另有一条零成本的本地模式兜底。
- **不重编译就能扩展** — 技能（Markdown 领域知识）、Hook（6 个生命周期挂点的 TypeScript 插件）、
  MCP 服务器（stdio / SSE）、搜索供应商（Tavily / 博查 / SearXNG），以及一个可以直接导入分享技能的技能广场。
- **不只是聊天，是一间工作区** — 右侧面板是带标签页的工作区：文本编辑与文件预览、你自己的交互终端、
  后台服务控制台、浏览器、工作区文件树。「对话」与「轨迹」是同一份消息的两种看法。
- **会话活得比界面久** — 消息、设置、Agent 配置都由 Rust 引擎写进同一个本地 SQLite 库（WAL + 单写连接）。
  WebView 卡住不会让你丢一次对话。
- **无界面模式** — 同样的引擎、同一个数据库，但没有窗口：一个给脚本用的 CLI，以及一个给终端用的 `chat`。
- **中英双语界面** — 中英文、明暗主题、可调字号。

## 预览

> 仓库里暂时还没有截图。名称与 Logo 在 `public/`；把截图放进 `docs/images/` 再在这里引用即可。

## 为什么是这个架构

多数「AI 桌面应用」本质是一个套在远程 API 外面的 WebView。那个形状在三个地方会崩，Virlen 就是围着这三点建的：

**1. 智能体必须活得比窗口久。**
智能体循环、工具执行与持久化都在 `virlen-core` 里——一个**零 `tauri::` 依赖**的 Rust crate。GUI 和 CLI 是它上面
的两层薄壳，共用同一套核心、同一个沙箱、同一个 `virlen.db`。一轮运行就是一份快照；状态先落盘、再上屏。

**2. 命令需要一道智能体没法讲价的边界。**
提示词层面的护栏只是建议。Virlen 把写隔离做在操作系统里：子进程物理上写不进工作目录、临时目录与显式授予的根之外；
即便在根之内，`.git`、`.agents` 这类路径也保持不可写。审批是架在这道边界**之上**的策略层，不是它的替身。

**3. 昂贵的事情只该发生一次。**
渲染两万条消息、每一帧重新解析流式 Markdown、每个请求重新数 token——每一件都会变成用户看见的卡顿。所以消息列表做了
虚拟滚动，并且用一颗能在前插历史时存活的行 key 锚住阅读位置；流式回复按块渲染，已闭合的块按引用复用；
用量由引擎记账，而不是由界面猜。

更深的笔记在 [`docs/agents/`](./docs/agents/)——其中那份踩坑文件里，每一个决定都带着它要防止的那次故障，
是被论证过的，不是被拍下来的。

## 快速开始

### 环境要求

| 依赖                                       | 版本    | 说明           |
| ------------------------------------------ | ------- | -------------- |
| [Node.js](https://nodejs.org/)             | ≥ 18    | 前端构建       |
| [pnpm](https://pnpm.io/)                   | ≥ 8     | 包管理器       |
| [Rust](https://www.rust-lang.org/)         | ≥ 1.78  | 智能体核心     |
| [Tauri CLI](https://v2.tauri.app/)         | ≥ 2.0   | 桌面外壳       |
| [LLVM / libclang](https://releases.llvm.org/) | ≥ 15 | **仅构建期** |

> 为什么要 libclang？核心内嵌了一个 JS 沙盒规则引擎（QuickJS），`bindgen` 在构建期为它生成 FFI 绑定。
> `clang-sys` 只探测 `LIBCLANG_PATH` 与 `llvm-config.exe`，**从不扫 `PATH`**。Windows 上请安装 LLVM 并把
> `LIBCLANG_PATH=<LLVM>\bin` 设为**用户级持久环境变量**，然后重开终端：只在某个 shell 里临时设置的
> `$env:LIBCLANG_PATH` 传递不到 `tauri dev` 新起的那个 shell。典型症状是「`cargo build` 能过，
> `pnpm tauri dev` 报 *Unable to find libclang*」。

### 安装与运行

```bash
pnpm install          # 安装前端依赖
pnpm tauri dev        # 开发模式启动桌面应用（前端 + Rust）
```

```bash
pnpm dev              # 仅前端（浏览器里跑，无原生能力）
pnpm tauri build      # 生产构建与安装包
```

首次启动会有一个简短的引导流程，让你填一家供应商（API Key + Base URL，或选一个 OpenAI 兼容端点）。
所有配置都存在本地，不需要注册账号。

## 上手

桌面端的设计目标是键盘可控、不挡路：

| 操作 | 快捷键 |
| ---- | ------ |
| 全局搜索会话 | `Ctrl` + `P` |
| 新对话 | `Ctrl` + `N` |
| 停止当前运行 | `Esc` |
| 同意 / 拒绝待确认的工具调用 | 直接点卡片，或在右侧面板里回答 |
| 跳到某条消息 | 右边缘的会话锚点圆点 |

智能体提方案，你拍板。任何要写到工作目录之外、要脱离沙箱、或命中「危险命令」特征的操作，都会停在审批卡片上，
并写清楚它想做什么、为什么。

## 设置

设置按关注点分组，且与对话存在同一个本地库里：

| 分组 | 可以配什么 |
| ---- | ---------- |
| **供应商** | 端点、密钥、模型列表、推理档位、自定义请求头 |
| **Agent** | 系统提示词、工具白名单（三态）、技能、工作目录 |
| **安全** | 路径白/黑名单、沙箱脱壳规则、按工具的权限表 |
| **搜索** | Tavily / 博查 / SearXNG，默认引擎 |
| **MCP** | 服务器（stdio / SSE）、暴露的工具与资源 |
| **Hook** | 绑定 6 个生命周期挂点的 TypeScript 插件 |
| **知识库** | 本地 RAG 集合、嵌入供应商 |
| **记忆** | 长期记忆：整理、召回调参、导出 |
| **手机控制** | 通过 WebRTC 配对手机，逐条操作审计日志 |
| **通用 / 聊天 / 编辑器 / 浏览器 / 代码显示** | 外观、行为、排版 |

## 支持的供应商

| 供应商 | 协议 | 说明 |
| ------ | ---- | ---- |
| **OpenAI 兼容** | `/v1/chat/completions`、`/v1/responses` | 任意兼容服务，含自建网关 |
| **Anthropic** | Messages API | Claude 系列、工具调用、流式、前缀缓存 |
| **Gemini** | Gemini API | 由 JS 桥提供，不走原生核心 |

工具定义按平台变体下发（Windows / macOS / Linux），模型看到的 shell 语法就是你这台机器上真实存在的那些。

## 内置工具

39 个工具，全部在 Rust 端原生执行：

| 分组 | 工具 |
| ---- | ---- |
| **文件** | `read_file` · `write_file` · `edit_file` · `delete_file` · `copy_move_file` · `list_files` · `file_info` · `mkdir` · `parse_document` · `present` |
| **搜索** | `search_files_by_name` · `search_text_in_files`（ripgrep，遵循 `.gitignore`） |
| **执行** | `execute_command` · `execute_script` · `start_background_service` · `get_background_service` · `kill_background_service` · `list_background_services` |
| **网络** | `web_search` · `web_fetch`（HTML → Markdown） |
| **视觉** | `vision_analyze`（端侧） |
| **知识库** | `list_knowledge_bases` · `search_knowledge_base` · `write_to_knowledge_base` · `list_knowledge_base_documents` · `get_knowledge_base_document` · `delete_knowledge_base_document` |
| **记忆** | `memory_search` · `memory_recall` · `memory_write` |
| **技能** | `list_skills` · `read_skill_source` |
| **MCP** | `list_mcp_resources` · `read_mcp_resource` |
| **规划与交互** | `todo_write` · `user_choice` · `get_current_time` |
| **历史** | `list_messages` · `read_messages`（读回被压缩掉的内容） |

`edit_file` 在「文件在读取之后被改过」时会拒绝写入（哈希冲突检测）。`present` 把一个**已经存在**的文件或
`http(s)` 网址声明为交付物——于是它会常驻在右侧面板里，而不会被你下一次预览的文件顶掉；面板渲染不了的类型它直接
拒绝，而不是开一个看不懂的标签页。

## 扩展

**技能**是一个含 `SKILL.md` 与若干附件的文件夹，内容就是普通的 Markdown 指令，按需加载、只在相关时才出现在模型眼前
——所以装了 20 个技能，在没用到之前几乎不占上下文。技能可以从 ZIP 导入，也可以从技能广场安装。

**Hook** 是存放在 `<数据目录>/hooks/` 下的 TypeScript 文件，可绑定六个生命周期挂点：

| 挂点 | 时机 | 能做什么 |
| ---- | ---- | -------- |
| `request.before` | 请求发出前 | 改系统提示词 / 请求头，拦下这次请求 |
| `message.before` | 最新一条消息处理前 | 检视或拦下 |
| `tool.before` | 工具执行前 | 改参数、拒绝这次调用 |
| `tool.after` | 工具返回后 | 改结果文本 |
| `response.after` | 模型回复完成后 | 改最终文本 |
| `session.before` | 一轮对话开始前 | 拦截，或往本轮系统提示词追加内容 |

插件永远拿不到你的 API Key——只有供应商的只读事实（协议、Base URL、名称、配置 id）。插件出错时的策略是显式的：
`continue` 或 `block`。

**MCP** 服务器可以是独立进程（stdio）或走 SSE，它们的工具与资源跟原生工具并排出现。

## 项目结构

```
virlen-app/
├── src/                    # 前端（React 19 + MobX + Sass，六边形架构）
│   ├── domain/             # 纯业务逻辑 —— 不做 I/O
│   ├── infrastructure/     # 适配器：供应商、工具、仓储
│   ├── services/           # 应用流程编排
│   ├── ui/                 # 聊天、设置、右侧工作区
│   └── tests/              # Vitest 用例（domain / infra / services / ui）
├── src-tauri/
│   ├── virlen-core/        # 引擎 —— 零 tauri:: 依赖
│   │   ├── agent/          # 聊天循环、原生工具、压缩、记忆、Hook、MCP
│   │   ├── sandbox/        # 操作系统级写隔离（Win / Linux / macOS）
│   │   ├── security/       # 规则引擎（文本 / 正则 / 内嵌 QuickJS）
│   │   ├── rag/            # 本地知识库 + 向量存储
│   │   ├── session_db/     # SQLite 持久化（WAL、单写连接）
│   │   └── vision/         # 端侧视觉（Quasivision）
│   ├── virlen-cli/         # 无界面 CLI + 终端界面
│   └── src/                # GUI 外壳：窗口、托盘、命令
│       └── resources/      # 视觉模型、分词器、随包资源
├── docs/                   # 架构笔记与决策记录
└── public/                 # Logo 与静态资源
```

三个 crate，一个依赖方向：`virlen-core` ← `virlen-cli` ← `virlen-app`。核心从不依赖 Tauri，
这正是无界面模式不需要第二份实现的原因。

## 无界面 CLI

CLI 与桌面端共用同一个数据库、同一份设置，所以 `config set` 改的就是桌面端读到的那份：

```bash
pnpm cli config get                     # 打印全部设置（JSON）
pnpm cli config set defaultSelectModel gpt-4o
pnpm cli run "解释一下这个仓库"          # 跑一轮；stdout = 回答，stderr = 工具进度
pnpm cli run --session <id> "继续"       # 续跑已有会话
pnpm cli chat                           # 交互式终端界面
pnpm cli list-session --json            # 会话 / Agent 列表
pnpm virlen-cli memory list             # 长期记忆：列出 / 再蒸馏 / 导出 / 完整性自检
```

写脚本时的注意事项：stdin 不是 TTY 时，待确认的审批一律**拒绝**（fail-closed）；只重定向 stdout/stderr 时 stdin 仍
连着终端，进程会看起来像卡住——把 stdin 也重定向（`< NUL` / `< /dev/null`），或者干脆把该权限改成 allow/deny。
只在 JS 桥里实现的供应商（Gemini）在 CLI 下不可用。

## 部署

应用以各平台安装包形式分发（Tauri bundle：Windows 上 MSI/NSIS、macOS 上 DMG、Linux 上 AppImage/deb），
由 `.github/workflows/build-{windows,macos,linux}.yml` 构建。CLI 以 ZIP 形式发布，视觉模型就放在二进制旁边，
解压即用。打版本标签（`v*`）会跑完整质量门——`tsc`、`vitest`、`cargo test --workspace`，任一项失败即阻断发布。

## 开发

| 命令 | 说明 |
| ---- | ---- |
| `pnpm dev` | 前端开发服务器 |
| `pnpm tauri dev` | 开发模式启动桌面应用 |
| `pnpm test` | Vitest 用例 |
| `pnpm test:watch` / `pnpm test:ui` | 监听模式 / 图形面板 |
| `pnpm build` | 类型检查 + 生产前端构建 |
| `pnpm tauri build` | 生成安装包 |
| `pnpm cli` | 从源码运行无界面 CLI |
| `pnpm build:cli` | 构建 CLI 发布二进制 |
| `pnpm update` | 同步升级所有清单里的版本号 |

动智能体循环、沙箱或消息列表之前，先读
[`docs/agents/06-pitfalls-toolchain.md`](./docs/agents/06-pitfalls-toolchain.md) 里对应的一节。
它记着每个设计决定背后真实发生过的故障——而那个「看起来更简单」的写法，通常正是已经试过的那个。

## 如何贡献

欢迎提 Issue 与 Pull Request —— [提一个 Issue](https://github.com/WeiChens/virlen-app/issues)，或者：

1. Fork 仓库，从 `main` 拉分支（`git checkout -b feat/thing`）。
2. 保持三道门为绿：`npx tsc --noEmit`、`pnpm test`、`cargo test --workspace`。
3. 提交信息用约定前缀（`feat:`、`fix:`、`perf:`、`refactor:`、`docs:`、`chore:`）。
4. 开 PR 时描述你当时看到的是什么故障，而不只是改了哪些代码。

## Star 历史

[![Star History Chart](https://api.star-history.com/svg?repos=weichens%2Fvirlen-app&type=Date)](https://star-history.com/#weichens/virlen-app&Date)

## 许可证

[MIT License](./LICENSE) © 2025 JianweiChen

<div align="center">
  <sub>用 Rust、React，以及一份对「说不清来历的卡顿」的强烈反感搭起来。</sub>
</div>
