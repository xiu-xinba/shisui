# 拾穗 v1.3.8 · Impeccable 审计与收口轮

- 基线：v1.3.7（`397a2f1`，市场历书视觉系统全量接入后的版本）
- 本轮性质：refinement（保留既有市场历书世界，不做重构）；版本按策略只递增 patch：1.3.7 → 1.3.8
- 方法：**CDP 无干扰审计**——Tauri/WebView2 打开 `--remote-debugging-port=9222`（仅 127.0.0.1），全部证据经 DevTools 协议采集（视口仿真 + 截图 + 键盘事件注入），不抢用户前台焦点、不改动用户桌面窗口

## 审计（impeccable audit · 5 维）

| # | 维度 | 得分 | 关键发现 |
| --- | --- | --- | --- |
| 1 | Accessibility | 4 | Tab 全环走查：20 步全部 `:focus-visible` + 2px outline，无键盘陷阱（回到起点）；主题按钮 aria-label 随状态切换 |
| 2 | Performance | 3 | 无布局抖动/昂贵动效；沿用上一轮结论，本轮未改数据路径 |
| 3 | Theming | 4 | 全令牌化；深浅两主题实际渲染核对（见下） |
| 4 | Responsive | 4 | 1440×900 / 1280×820 / 980×760 全部成立（日期轨保留、摘要收放、持仓表完整）；发现 1 处 P3 断词（已修） |
| 5 | Implementation Integrity | 4 | `impeccable detect --cdp 9222` = `[]`（零机械问题）；市场历书体系一致 |
| | **合计** | **19/20** | Excellent（minor polish） |

### 精确视口记录（attempt-05 轮遗留缺口本轮关闭）

| 条件 | innerWidth × innerHeight（CDP 实测） |
| --- | --- |
| 原生（还原窗口） | 1424 × 861，dpr=1 |
| 仿真 1440×900 | 1440 × 900 |
| 仿真 1280×820 | 1280 × 820 |
| 仿真 980×760 | 980 × 760 |

### 额度卡配色（上一轮遗留评审项）— 已在 1.3.5–1.3.7 解决

实测（深浅两主题截图）：品牌色已移除，提供商身份由单字徽标（oc/cx/cp/cl）承担，进度条/状态全部走主题令牌（slate/jade/vermilion）；`quota-card` 背景=ink 令牌、边框=bone 17%。无需再改。

## 本轮修复

1. **P3｜总览「持仓关注」日期断词**：`行情截至 2026-11-20，早于市场日
期 2026-11-23` 在「日/期」中间断开（CJK 逐字断行）。修复：`.ov-focus-note`、`.ov-kv-sub` 加 `word-break: keep-all`——日期短语整体换行。已用 CDP 热注入验证效果（截图 `audit-1.3.8-overview-1440-fixcheck.png`：两行断在「，」后，干净）。

## NOT_RUN / 未关闭（如实）

- 系统 DPI 125%/150% 矩阵：NOT_RUN（本轮为 CDP 仿真视口 + 100% DPI；DPI 需改系统设置）。
- 键盘走查覆盖总览页（本轮范围）；持仓/研判/设置的键盘专项未逐页走查（上一轮粒度）。
- 真实安装链路：见下「发布」——1.3.8 发布后由本机 1.3.5 通过应用内更新验证（发布后记录）。
- 宿主机当前安装版仍为 1.3.5（等待 1.3.6/1.3.7/1.3.8 链路）。

## 证据（docs/design/）

- `audit-1.3.7-overview-1440/1280/980-cdp.png`、`audit-1.3.7-{holdings,research,quota,settings}-1440-cdp.png`（深色矩阵 + 各页）
- `audit-1.3.7-overview-1440-light-cdp.png`、`audit-1.3.7-holdings-1440-light-cdp.png`、`audit-1.3.7-settings-1440-light-cdp.png`（浅色）
- `audit-1.3.7-cdp-summary.json`（精确视口 + 20 步键盘走查 + 额度卡取色）
- `audit-1.3.8-overview-1440-fixcheck.png`（keep-all 热验证）
- `audit-1.3.7-overview-1440.png`、`audit-1.3.7-holdings-1440.png`、`audit-1.3.7-research-1440.png`（首轮屏幕截屏；其后改用 CDP，屏幕截屏法废弃——曾误捕前台无关窗口，已删除该文件）

## 验证

- `scripts/test.ps1`：**TEST_OK**（Rust 195 passed / 0 failed；Node 36 passed；C2/发布链自检全绿）
- `node --check` 四个前端文件通过（含 layout.css 变更后的语法链）

## 发布（本机更新源）

| 项 | 值 |
| --- | --- |
| 代码提交 | `8e7b657`（build_source_commit 一致） |
| Shisui-Setup-1.3.8.exe SHA256 | `7490f645203cd479453c07876b44e107fd8167cfcbfa1097363ead29d03c94cb` |
| SETUP_SIZE | 24,813,731 字节 |
| 内嵌 Shisui.exe SHA256（7z 解包验证） | `296e6f616abfa91ceb43588a17b01bbc5bcafa2a872875c11da7029771bc7bf0`，FileVersion 1.3.8 |
| 发布校验 | version check installer/payload/expected=1.3.8；manifest commit+sha 一致；7z 内嵌一致 |
| 已发布 | `latest.json` → 1.3.8（本机更新源，2026-11-23）；本机安装版 1.3.5 将经应用内检查更新到此版本 |
| 备注 | ECharts vendor 本轮构建输出 5.5.1（1.3.x 轮已换版，构建期文档-版本核对通过，不与本报告审计结论冲突） |

## 追加（1.3.10）：总览页逐页打磨第 1 轮

- 基线/复检截图：`docs/design/polish-overview/`（before/after 深浅 + card 特写 + metrics-before.json）
- 打磨内容：`.unit` 单位字层级（ledger 0.6em / kv 0.8em）+ `fmtWanH`（HTML 上下文专用，text 上下文保留 fmtWan）+ ledger-note/ov-kv-sub/ov-focus-note 表格体数字
- 过程缺陷（复检抓到）：ledgerMetrics 的 value 走 esc()，unit span 被原样显示 → 增加 valueHtml 通道（代码内生成，不经 esc）
- 提交：`18ee761`（打磨）→ `e8ba63f`（1.3.10）→ `7452011`（esc 修复）
- 发布：Shisui-Setup-1.3.10.exe 24,810,143B SHA256 `3644a1d2…`；内嵌 EXE `859caa00…`（7z 验证）；latest.json → 1.3.10

## 版本策略变更（2026-11-23 用户决策）：1.3.10 → 1.3.10.1

- 用户决定：微小内容更新不抬三段位——同 patch 线的小步更新用四段 `x.y.z.N` 发布（三段留给功能/修复轮；发布 .N 前把 `installer/version.4th` 置为序号；功能轮三段递增并归零第四段）。
- 四段链路已落地并验证：`installer/version.4th` → `build.rs SHISUI_VERSION_4TH` → `update.rs current_version()`（check/prepare/install 与侧栏 AppStatus.version 都走它）→ 包名/清单四段（`Shisui-Setup-1.3.10.1.exe`、`build-manifest-1.3.10.1.json`，manifest 带 `version`=四段 + `version_short`=三段）→ publish 基线校验（前三段=Cargo，FileVersions 规范化四段比较）→ 助手安装后校验（payload 恒为 Cargo 三段语义）。
- **本包已按新策略重发**：Shisui-Setup-**1.3.10.1**.exe 24,807,345B SHA256 `77c7d233…`（内嵌 `72d7fc60…`=payload；installer FileVersion=1.3.10.1 / payload=1.3.10）→ latest.json = **1.3.10.1**（取代同内容的 1.3.10 包）。
- 相关提交：`cdce5d1`（链路）、`60d47fd`（第四段=1）、`7bbe24c`（回退检查）、`c2d3fd0`（payload 三段语义）。

## 桥接发布 1.3.11（鸡生蛋问题）

- **问题**：已安装的 1.3.5 的 `valid_version` 只认四段 `.0`（旧严格规则），收到 `1.3.10.1` 清单判「版本号无效」→ 检查更新失败。四段放开只存在于今天的构建里，而校验发生在旧程序里。
- **解决**：三段桥接版 **1.3.11**（内容=1.3.10/1.3.10.1 + 四段支持本身）；`version.4th` 归零。装上 1.3.11 后，后续小步更新以 **1.3.11.N** 发布即可被识别。
- 发布：Shisui-Setup-1.3.11.exe 24,808,606B SHA256 `4e237741…`（installer/payload FileVersion=1.3.11.0）→ latest.json = **1.3.11**；1.3.10 / 1.3.10.1 已归档到 updates\archive。
- 相关提交：`4554e89`（1.3.11）、`fb84e4a`（installer FileVersion 恒四段比较）、`c76b838`（publish 规范化比较）。

## 追加（1.3.11.2）：研判页逐页打磨第 3 轮

- 基线截图：`docs/design/polish-research/`（6 子标签 + 工作台 + 浅色，全部真实数据）
- 打磨内容：`.ov-pe-pct` 分档短语整词换行 + 表格体数字（历史中段/历史高位不再拆成「历/史中段」）；`.rs-note` 全局提至 12px（口径/风险/说明类功能性通知，detector tiny-text 清零；`.rs-card-sub` 等 caption 类保持 11px 为设计意图）；`.sample-note` 数据来源脚注限宽 920px + 12px（line-length 清零）
- 提交：`fdca6fa`（pe 分档）→ `cd43942`（第四段=2）→ `6db8de8`（12px 全局）→ `50c68a0`（脚注限宽）→ 发布
- **发布**：Shisui-Setup-1.3.11.2.exe 24,806,501B SHA256 `5a2d022a…`（installer=1.3.11.2 / payload=1.3.11.0，7z 内嵌一致）→ latest.json = **1.3.11.2**
- 对比图：`compare-research-dark.png` / `compare-research-watchlist.png`
- detector 残留 3 条均为有意保留的 caption 类（rs-card-sub ×2 + 脚注 12px 启发式误报），记录不修

## 追加（1.3.11.3）：设置页逐页打磨第 4 轮

- 基线截图：`docs/design/polish-settings/`（6 分区深色 + 外观浅色）
- 打磨内容：`.rs-kv .k` 标签 `flex-shrink:0 + keep-all`——长值（数据目录的完整路径）不再把「数据目录」标签挤成「数据目/录」断词；`.rs-kv .v` 加 `min-width:0` 让省略号恢复生效
- 六分区（外观/AI 模型/AI 额度/每日研判/数据与缓存/关于）基线均已达标；detector 本页 **0 条**
- 提交：`93caa63`（rs-kv 修复）→ `44ce993`（第四段=3）→ 发布
- **发布**：Shisui-Setup-1.3.11.3.exe 24,811,453B SHA256 `201bb48e…`（installer=1.3.11.3 / payload=1.3.11.0，7z 内嵌一致）→ latest.json = **1.3.11.3**
- 对比图：`compare-settings-data.png`

## 追加（1.3.11.1）：持仓页逐页打磨第 2 轮

- 基线/复检截图：`docs/design/polish-holdings/`（before/after 深浅 + 详情面板 + metrics/panel-metrics before JSON）
- 打磨内容：`pf-brief`（组合审阅条）入 2px 圆角体系 + `padding-block 9px / inline 14px`；`ledger-note` 在「 · 」分隔处换行（keep-all）；功能性提示（行情日提示/规则说明）11px → 12px（detector tiny-text 两条清零）
- 页面其余（表格右对齐表格体数字、印章 2px、行高 66px、详情面板指标栅格）基线已达标，未动
- 提交：`a7ab83a`（打磨）→ `47cb60e`（第四段=1）→ `1f0bb0d`（12px）→ 发布
- **发布**：Shisui-Setup-1.3.11.1.exe 24,812,683B SHA256 `6194c907…`（installer FileVersion=1.3.11.1 / payload=1.3.11.0，7z 验证内嵌一致）→ latest.json = **1.3.11.1**
- detector：`[]`
- detector：`[]`；CDP 实测 unitFs=13.8px（23px ledger 内）、spreadUnit=11.2px（14px kv 内）、三处小注 tabular-nums
