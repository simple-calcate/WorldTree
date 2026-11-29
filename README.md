# 概念图谱工坊（Concept DAG Corpus Studio）

面向未来大模型训练与微调的高纯度认知语料库协作应用，覆盖**底层基础概念依赖图谱（DAG）**、**多轮自由追问推演对话**与**逻辑学复杂分步推理（CoT）**。应用遵循本地优先（Local-First）与零门槛协作理念，让不熟悉 Git 命令行的普通协作者也能安全参与语料共建、实时排查循环定义，并一键导出标准训练用 `JSONL` 数据集。

---

## 核心特性

### 1. 动态分层 DAG 图谱与实时防环校验
- **层级靠算法计算**：无需人工标死 L0/L1/L2，仅需在概念的「直白定义」中用 `[[概念名]]` 标记底层依赖词；观测锚点与叶子节点深度自动为 `L0`，其余节点深度动态计算为 `max(所有依赖节点深度) + 1`。
- **红链自动任务池**：被 `[[...]]` 引用但尚未建档的词条自动成为临时叶子节点（虚线红色样式），并按被引用次数降序汇入「红链任务池」，点击即可认领创建。
- **实时三色 DFS 环检测**：编辑时即时检测 `A → B → ... → A` 循环定义闭环，在图谱与质检面板中标出完整闭环路径，并在提交 PR 前强阻断。
- **双视图与移动端适配**：支持默认「局部子树视图」（可切换 1 层 / 2 层 / 全链）与「全局拓扑视图」（ELK 分层布局，支持底座沉底 / 置顶切换）；窄屏移动端自动切换为底部抽屉（Bottom Sheet）交互。

### 2. 双模式实时编辑器与风格红线检查
- **引导式表单 / Markdown 源码双向同步**：默认提供结构化卡片表单（含 `[[` 实时词条自动补全、正反例边界列表、多轮追问分支气泡），随时可切至标准 YAML Frontmatter + Markdown 源码模式。
- **内容风格红线实时提示**：自动校验必填定义、观测锚点判据、正反例边界，并对常见修辞比喻与空洞标签发出中文修改建议。
- **本地草稿与 Diff 对比**：所有修改自动保存在本地浏览器草稿区，支持逐行 Markdown Diff 对比与一键撤销。

### 3. 四类推演模式与 Gemini 多轮追问助手
- 内置多轮对话助手（支持 `gemini-4-hydrogen` 通用严谨推演与 `gemini-3.1-flash-lite` 极速响应），可绑定当前语料库中的任意概念卡片，按五种专业角色展开对话：
  - **边界压测**（`boundary_probe`）
  - **递归下钻**（`recursive_unpacking`）
  - **近义切割**（`disambiguation`）
  - **去标签化**（`de_labeling`）
  - **逻辑与公理审查**（`logic_review`）
- 追问产生的多轮高质量对话支持**一键写入当前概念卡片的「追问与推演」分支**，直接进入训练语料管线。

### 4. 纯 REST API 自动化提交贡献（零命令行）
- 后端通过纯 HTTP REST API 对接 **GitHub / Gitee**（不依赖原生 `libgit2`），仓库地址、分支名、目录路径均在界面中可配置、零硬编码。
- 支持 **GitHub OAuth Device Flow**（8 位配对码授权）与个人 Access Token 授权；点击「一键提交贡献」后自动完成核验账号、自动 Fork、同步主干 SHA 建分支、写入变更 `.md` 文件、发起附带无环校验报告的 Pull Request。

### 5. 大模型训练语料一键导出
- 自动过滤阻断错误卡片，导出兼容主流开源模型 SFT / 持续预训练的标准 `messages` 格式 JSONL 文件：
  - `concepts_qa.jsonl`：直白定义 + 正反例边界单轮问答
  - `recursive_dialogues.jsonl`：多轮自由追问长对话
  - `logic_reasoning.jsonl`：显式分步推导（CoT）逻辑题
  - `dataset_merged.jsonl`：去重并打乱后的全量合并训练集 + 统计摘要与 Token 粗估

---

## 目录结构

```text
├── server.ts                          # Express 全栈服务（Vite 中间件、GitHub/Gitee REST API、Gemini 对话接口）
├── scripts/
│   └── validate-corpus.ts             # CLI 语料无环校验与统计脚本（供 CI 与本地使用）
├── seed-corpus/                       # 初始示范语料（人类可读 Markdown + YAML Frontmatter）
│   ├── concepts/                      # 知识、人、环境、经验、稳定、利用、变化、边界
│   └── logic/                         # 公理推导、循环定义谬误、因果变量控制示范题
├── .github/workflows/
│   └── corpus-ci.yml                  # 语料仓库 PR 自动防环与格式质检 Action
└── src/
    ├── engine/                        # 纯 TypeScript 核心引擎（parser / dagEngine / validator / exporter / diff）
    ├── store/                         # Zustand 本地优先状态管理与草稿持久化
    └── components/
        ├── TopBar.tsx                 # 顶栏导航与一键提交入口
        ├── GraphView/                 # React Flow + ELK.js 交互式分层 DAG 图谱
        ├── CardEditor/                # 引导式表单 / Markdown / Diff 三模式概念编辑器
        ├── RedLinkPool/               # 待定义红链任务池
        ├── LogicLibrary/              # 逻辑学与复杂推理卡片库
        ├── AssistantChat/             # Gemini 多轮概念追问与推演助手
        ├── ExportPanel/               # JSONL 训练语料导出与统计仪表盘
        └── SubmitModal/               # 仓库配置、OAuth 授权与自动化 PR 流水线
```

---

## 标准语料文件格式

### 概念卡片（`concepts/<id>.md`）

```markdown
---
id: knowledge
title: 知识
status: active # active | anchor
aliases: []
---

## 直白定义
[[人]] 对 [[环境]] 的一套可以 [[稳定]] [[利用]] 的 [[经验]] 总结。

## 观测判据
（仅 status 为 anchor 时必填可观测/可检验操作判据）

## 边界与反例
- [反例] 只碰巧成功一次、换个时间无法复现的做法 | 原因：不满足 [[稳定]]
- [正例] 多次复现并可用于指导决策的规律记录 | 原因：满足 [[稳定]] 与 [[利用]]

## 追问与推演
### 分支：环境变化后的边界检验 | type: boundary_probe
- **U**: 如果环境彻底变了，以前管用的总结不再有效，它还算知识吗？
- **A**: 按定义，它在当前环境下不再属于有效知识，而是退化为历史条件下的 [[经验]] 记录。
```

### 逻辑推理卡片（`logic/<id>.md`）

```markdown
---
id: logic_knowledge_desert
title: 环境缺失导致知识失效的条件推导
category: concept_axiom_deduction # deduction | induction_abduction | causality | fallacy | concept_axiom_deduction
related_concepts: [knowledge, environment, stability, utilization]
---

## 题目与前提
...

## 分步推导
1. 引用前提：...
2. 事实核对：...
3. 逻辑判定：...

## 结论
...
```

---

## 本地开发与运行

### 环境要求
- Node.js >= 20（推荐 Node 22）
- 如需启用「AI 追问助手」，请在运行环境中配置 `GEMINI_API_KEY`（参考 `.env.example`）

### 常用命令

```bash
# 安装依赖
npm install

# 启动全栈开发服务器（端口 3000）
npm run dev

# 类型检查
npm run lint

# 构建生产前端产物
npm run build

# 运行语料库 CLI 无环校验与统计
npx tsx scripts/validate-corpus.ts
```

---

## PR 质检 CI 集成

仓库已内置 `.github/workflows/corpus-ci.yml`。当协作者通过应用一键发起 Pull Request 修改 `concepts/` 或 `logic/` 目录下的 `.md` 文件时，GitHub Actions 会自动运行 `npx tsx scripts/validate-corpus.ts`，验证全图无循环依赖与格式完整性，确保主语料库始终保持高纯度无环结构。
