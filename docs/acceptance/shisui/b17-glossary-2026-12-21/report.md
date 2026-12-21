# `B-17` 重复代码阻断、术语表与历史分支归档验收报告（2026-12-21）

- **日期**：2026-12-21
- **版本**：保持 `1.5.3`（未升版、未发布新 Release、未修改 `Cargo.toml`/`Cargo.lock`）
- **基线**：`2cb728b`（P3 审查修复与验收提交，已推 `origin/main`）

## 1. 交付项与提交

1. **`recover/qoder-floating-ui` 历史实验分支归档清理（`D-01`）**
   - 经只读审阅确认该分支（`73db989`，2026-12-12 三栏悬浮重构，11 提交 / 13 文件 / `+4720 -1369`）分叉早于 T3 渲染边界、沪深300/上证50 研究页及 1.5.1–1.5.3 全部修复，不宜合并。
   - 已创建本地 annotated 归档标签 `archive/qoder-floating-ui-2026-12-12` 指向 `73db989`，并删除本地分支 `recover/qoder-floating-ui`。
2. **`B-17` 持仓导入同批次重复证券代码检测与阻断（`ef6fe28`）**
   - `src/holdings-model.js`：新增纯函数 `findDuplicateCodes(preview)`；`mergeOcr()` 在同批次存在重复有效代码时返回 `rows: null` 与明确中文错误（不再静默末行覆盖）。
   - `src/app.js` / `src/layout.css`：导入预览实时高亮重复代码行（`.row-duplicate` + `aria-invalid="true"` + `#import-dup-hint`），就地编辑/删除后不重建 DOM 保持焦点；`mergePreview()` 入口优先检测并阻断落盘，焦点移至首个重复代码输入框。
   - 新增单测：`tests/holdings-model.test.js`（`findDuplicateCodes` + `mergeOcr` 拒绝重复代码）与 `tests/view-guard.test.js`（`B-17` 预览高亮与阻断提交 VM 回归）。
3. **术语表与新手解释（`6361c74`）**
   - `src/layout-model.js`：新增只读常量 `GLOSSARY_ITEMS` 与 `filterGlossary(query)`，覆盖 **PE 分位、ERP、MA200、折溢价、跟踪误差、风险预算** 六项指标，每项给出「定义 / 口径与读法 / 边界与局限 / 常见位置」，严格不含交易指令、目标价或收益承诺。
   - `src/app.js` / `src/layout.css`：接入「设置 → 快捷键与帮助」可实时筛选的卡片网格，并在研判页口径脚注增加「查看术语表」跳转按钮（顺带修正脚注遗留「近 5 个自然年」为「近 10 个自然年」）。
   - 新增单测：`tests/layout-model.test.js`（六项完整性、禁用词扫描与筛选）与 `tests/view-guard.test.js`（`renderKeysPanel` 渲染断言）。

## 2. 全量隔离门禁结果

在隔离 `$env:APPDATA`（`src-tauri\target\test-tmp\b17-glossary-appdata`，测后清理；未触碰真实 `%APPDATA%\ashare-quant`）下执行：

```powershell
powershell -NoProfile -NonInteractive -ExecutionPolicy Bypass -File scripts\test.ps1 -Smoke -NodePath "<local-node-path>"
```

- **退出码**：`0`（耗时 1m9s）
- **版本与合规守卫**：`check_versions.ps1` `OK`、`CARGO_PROFILE_GUARDS_OK`、`NO_HIDDEN_POWERSHELL_OK`、`LICENSE_COMPLETENESS_OK`、`PATH_GUARD_OK`、7/7 安装器自检通过
- **Rust**：`clippy -D warnings` 0 警告；`shisui` **593 passed / 0 failed / 1 ignored** + `shisui-setup-helper` **16 passed / 0 failed**（合计 **609 passed**）
- **前端与 Node**：11 个 `node --check` + 10 个套件合计 **214 passed / 0 failed**
- **运行入口冒烟**：`SMOKE_EXE` `src-tauri\target\debug\shisui.exe`（SHA-256 `5e0144a3ffcb9534c890b6158dbaacc952717bea4ca8694ec880ac998cae814f`），`VERSION_INFO_OK 1.5.3`、`SMOKE_OK`、`TEST_OK`

## 3. NOT_RUN 说明

- 真实 Tauri/WebView2 GUI 交互截图、深浅主题视觉复核与读屏焦点检查（仅经 Node `vm` 沙箱与静态契约验证，标注 `NOT_RUN`）。
- 隔离 Windows VM 安装/升级/卸载/回滚矩阵（无独立 VM 环境，标注 `NOT_RUN`）。
- `docs/PLAN.md` §8 仍保持 11 项 `[ ]`，待用户审阅确认后再决定是否勾销术语表条目。
