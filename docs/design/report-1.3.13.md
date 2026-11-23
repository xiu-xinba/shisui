# 拾穗 v1.3.13 交付报告：模型设置多档案 + 侧栏图标 + 页面架构

日期：2026-11-24　源码提交：`8e8b418`　发布包：`Shisui-Setup-1.3.13.exe`（24,878,850B，SHA-256 `992f416a…`）

## 1. 架构文档与关键决策

- 文档：`docs/design/page-architecture-1.3.13.md`（页面树/导航、各页职责与数据来源、壳层归属、状态归属表、组件约定、CSS 分层、响应式与无障碍、迁移映射）。
- 关键决策：
  - 模型设置保持为设置分区，不升顶级导航；内部改为主从（左 252px 档案列表 + 右编辑器 + 下方可折叠额度卡）。
  - 单档案 → 多档案：`ai_config.json` v2（`version/active_id/providers[]`），旧 v1 读取时自动迁移（`id=default`、名称取主机名、Key 保留），保存写回 v2。
  - 旧 `get_ai_config` / `save_ai_config` 删除，不保留双轨；AI 解读「设为默认」改为更新当前档案模型。
  - 主题入口收敛到侧栏底部图标（三态循环）；外观分区只留说明与密度/动效。
  - 所有出站 AI 请求继续经 `core::ai_endpoint`；保存档案时同样校验 Base URL。显式换 Base URL 且 Key 留空时拒绝复用旧 Key。

## 2. 文件清单与关键改动

Rust：

- `src-tauri/src/core/ai_providers.rs`（新增）：v2 读写、v1 迁移、CRUD、active 回退、脱敏视图、`resolve_request`、9 项单测（迁移/损坏/脱敏/新增/保留 Key/删除回退/设当前/凭据不串用/SSRF 拒绝）。
- `src-tauri/src/main.rs`：新命令 `list_ai_providers` / `save_ai_provider` / `delete_ai_provider` / `set_active_ai_provider`；`ai_chat`/`fetch_ai_models` 增加 `provider_id`；删除旧 AI 配置结构/命令；`--ai-test` 用当前档案。
- `core/quota.rs`：OpenCode 卡改读当前档案（不再直接解析 JSON）。
- `core/research_cmd.rs`：研报 AI 用当前档案。
- `core/mod.rs`：注册 `ai_providers` 模块。

前端：

- `src/ai-providers-model.js`（新增，UMD）：草稿规范化/校验、宿主解析、has_key/脱敏视图、upsert/remove/active 回退/选择回退、主题循环与 tooltip；11 项 Node 测试。
- `src/app.js`：模型设置主从渲染、预设弹层、档案 CRUD/设当前/复制/删除、脏草稿确认、模型选择器复用、额度折叠、AI 解读与研判卡改用档案视图、侧栏主题三态、外观分区收敛、设置分区离开确认。
- `src/index.html`：侧栏底部图标组、`i-monitor` 图标、加载 `ai-providers-model.js`。
- `src/layout.css`：档案列表/编辑器/预设/额度折叠/图标组样式。
- `tests/ai-providers-model.test.js`（新增）、`scripts/test.ps1`、`.github/workflows/ci.yml`。

文档与版本：

- `CHANGELOG.md`、`README.md`、`installer/payload/README.txt`。
- `Cargo.toml` / `tauri.conf.json` / `setup.nsi` fallback = 1.3.13；`installer/version.4th = 0`。

## 3. v1→v2 迁移、命令清单、前端状态流

迁移（`load_from` → `parse_text`）：

- 文件不存在 → 空档案；空文件 → 空档案。
- 含 `providers` → 按 v2 解析并规范化（去除空 id、active 不存在时回退第一个）。
- 旧结构（含 `base_url`/`model`/`api_key`）→ 单档案：`id="default"`、名称=主机名、保留 base/model/key、`active_id="default"`。
- 解析失败或结构无法识别 → 明确报错（“已损坏/无法识别，不会自动清空”），保存也不会静默覆盖。

命令（全部 async + spawn_blocking）：

| 命令 | 入参 | 返回/语义 |
| --- | --- | --- |
| `list_ai_providers` | — | `{active_id, providers:[{id,name,base_url,model,has_key,updated_at}]}`（无 Key） |
| `save_ai_provider` | `{provider:{id?,name,base_url,api_key,model}}` | 视图；新档案可无 Key；已有档案空 Key=保留；换 Base URL 空 Key 拒绝复用 |
| `delete_ai_provider` | `{id}` | 视图；删当前→剩余第一个；删最后→空 |
| `set_active_ai_provider` | `{id}` | 视图；id 必须存在 |
| `fetch_ai_models` | `{providerId?, baseUrl?, apiKey?}` | 模型 id 列表；档案缺省用当前；显式参数覆盖 |
| `ai_chat` | `prompt, base_url, api_key, model, provider_id?` | 文本；缺省用当前档案 |

前端状态流：

- `state.aiProviders`（脱敏视图）← 命令返回；`aiSelectedId` 选中档案；`aiDraft` 编辑草稿；`aiDirty` 未保存标记；`aiBusy` 防重入。
- 输入 → 更新 `aiDraft` + `aiDirty`；保存/设当前/删除成功后用返回视图覆盖列表与徽标。
- 切换选中、离开模型设置分区、切换主题、设为当前/删除前，若 `aiDirty` 先确认；取消则留守。
- 删除当前档案时后端回退 active，前端用 `pickSelection` 同步选中；无档案时编辑器与列表进入空态。
- 模型缓存仍按 Base URL（`state.aiModelsByBase`），换地址不串用。

## 4. 测试输出

- `cargo test --offline`：**219 passed / 0 failed / 1 ignored**（含 `ai_providers` 9 项）。
- `cargo clippy --all-targets -- -D warnings`：通过（0 warning）。
- `node --test tests/ai-providers-model.test.js`：**11 passed**；`scripts/test.ps1` 全绿（holdings/research/view-guard/AI providers + 语法检查）。
- `installer/check_versions.ps1`：Cargo 1.3.13 / tauri.conf 1.3.13 / setup.nsi fallback 1.3.13 / 四段 1.3.13.0，OK。
- 发布链：build manifest 绑定 `8e8b418`，installer SHA-256 `992f416a…`，内嵌 payload=1.3.13；`publish_update.ps1` 校验通过并写入本机更新目录 `latest.json = 1.3.13`。
- 更新检查实测（隔离环境）：“已是最新版本 当前 v1.3.13 · Ed25519 已验证 · SHA-256 已比对”。

## 5. UI 覆盖与证据

采集：隔离 APPDATA + CDP 1440×900，深浅各一组；断言写入 `docs/design/multi-profile-1.3.13/results.json`。

覆盖清单：

- 迁移：v1 单档案启动后面板显示 1 张卡（id=default，名称 opencode.ai，当前），编辑器 Base/模型一致；保存后磁盘为 v2（`version:2`，providers 数组）。
- 新增：预设弹层 8 项（自定义 + 7 预设）；选 DeepSeek 预填名称/地址；保存后 2 张卡，当前仍为原档案。
- 选中/设当前：选中第二档案（编辑标题=编辑档案、`设为当前` 可用）→ 设为当前后徽标与底部计数更新为 DeepSeek。
- 脏草稿：改名后切换，取消则留在 DeepSeek；确认后切换到 opencode.ai，确认文案被记录。
- 删除：删除当前 DeepSeek → 自动回退 opencode.ai；删除最后一个 → 列表与编辑器空态；磁盘 v2 空档案。
- 侧栏：两个图标按钮无文字（label/title 正确），设置页 active；主题循环 深色→浅色→跟随系统→深色，图标 moon/sun/monitor，tooltip 正确，system 解析实际色。
- 外观：无主题三选按钮；说明包含「侧栏底部图标」；密度/动效保留。
- AI 解读（无档案）：模板解读 + “当前接口档案未配置完整” + 「去模型设置」。
- 说明：自动化中 `window.confirm` 改为页面内桩（CDP 无法在此 WebView 中拦截原生对话框）；真实用户点击仍走原生确认框。

截图/对比图：

- 主对比：`compare-model-settings-{dark,light}.png`（1.3.12.4 单档案表单 → 1.3.13 主从）。
- 侧栏对比：`compare-sidebar-{dark,light}.png`（文字行 → 图标组）。
- 其余：`after-provider-1-dark`、`after-provider-2-{dark,light}`、`after-preset-sheet-dark`、`after-empty-dark`、`after-appearance-dark`、`after-sidebar-{dark,light}`。

## 6. C 类提案（只提案，未实施）

| 项 | 价值 | 实现要点 | 风险/工作量 | 新依赖 |
| --- | --- | --- | --- | --- |
| CC Switch 配置导入 | 换机/复用现有配置 | 读 cc-switch 的 provider 配置并映射到 v2；未知字段忽略 | schema 漂移、重复项合并；M | 无 |
| 本地/内网模型（SSRF 白名单） | Ollama/LM Studio | 登录时显式勾选“允许本机端点”，后端按档案记录白名单并只放行 127.0.0.1/::1 指定端口 | 安全边界需评审；M | 无 |
| 档案导入/导出（含 Key 加密） | 迁移与备份 | 导出 JSON + 口令派生密钥（ring AES-GCM），默认不含 Key | 口令/密钥管理与误分享；M–L | 无（ring 已在） |
| 托盘快速切换档案 | 常驻场景 | 托盘菜单列出档案 + `set_active_ai_provider` | 菜单长度与隐私（名称）；S | 无 |
| 套餐额度与档案绑定 | 多账号额度一目了然 | provider 增加 quota_kind 字段，额度卡按档案筛选 | 与厂商端点耦合；M | 无 |
| 每档案独立温度/系统提示词 | 不同模型不同风格 | v2 增字段 + `ai_request` 参数化 + 编辑器高级区 | 提示词注入与测试矩阵；M | 无 |

## 7. 残余与风险

- 真实 Key 的“获取模型 / 测试连接 / AI 解读”成功路径未用真实凭据验证（隔离环境无 Key）；错误路径、SSRF 与解析逻辑有单测/实测。
- CDP 无法在此环境拦截原生 `confirm`；自动化用桩，真实对话框外观未在自动化中截图。
- 迁移只覆盖 v1→v2；更早/未知结构按损坏报错，需要用户手动修复（不会清空）。
- 删除最后一个档案后 AI 解读退化为模板，这是明确设计；用户需重新新增档案。
- 本地/内网端点被 SSRF 规则拒绝（本轮明确不支持），需要时走 C 类白名单提案。
- 额度卡只在打开分区/刷新时读取；当前档案切换后会立即刷新，但厂商接口失败时仍显示各自错误态。
- 未改 CSP/权限/更新签名/安装器升级逻辑/更新视图；未动持仓、行情、研判规则与报告内容。

## 追加（1.3.13.1）：侧栏图标移入日期栏并竖排

- 布局：主题与设置按钮从主栏底部横排改为左侧 48px 日期栏（与日期同一列）底部竖排（`margin-top:auto` 常驻）；日期文本包进 `aria-hidden` 容器，按钮保留 title/aria-label；版本号仍在主栏底部。外观分区说明同步为「左侧日期栏底部图标」。
- 验证（`docs/design/sidebar-rail-1.3.13.1/results.json`）：`toolsInRail=true`、`toolsInBottom=false`、`vertical=true`（x 均为 7，y=810/850）、日期块 y=20、版本 x=58；设置页按钮 active；主题三态循环仍为 sun/monitor/moon。
- 发布：Shisui-Setup-1.3.13.1.exe 24,883,644B SHA256 `f10eb00e…`（installer=1.3.13.1 / payload=1.3.13，7z 内嵌一致）→ latest.json = **1.3.13.1**；提交 `2cffdad`。
- 对比图：`docs/design/sidebar-rail-1.3.13.1/compare-rail-{dark,light}.png`（BEFORE 横排 → AFTER 日期栏竖排）。
- 备注：`@media (max-width: 880px)` 仍隐藏日期栏及其图标；桌面窗口 minWidth=980，正常不会触发。

## 追加（1.3.13.2）：快捷主题只切深/浅，跟随系统回到外观

- 交互：侧栏日期栏主题按钮只切显式深色/浅色（`quickTheme`），不再进入「跟随系统」；从跟随系统点一次会落到当前实际色的反色并退出跟随（localStorage 写显式值）。
- 设置 → 外观恢复主题三选（深色 / 浅色 / 跟随系统），跟随即时生效；说明文案改为「左侧日期栏图标只快速切换深色/浅色」。
- 验证（`docs/design/theme-quick-1.3.13.2/results.json`）：外观 3 个选项、dark 选中；选 system 后 mode/stored=system、tooltip「当前：跟随系统（深色）· 点击切换到浅色」；快捷按钮第一次→light（stored=light），第二次→dark；连续 4 次均为 light/dark 交替、neverSystem=true。
- 发布：Shisui-Setup-1.3.13.2.exe 24,882,539B SHA256 `ddcdff4f…`（installer=1.3.13.2 / payload=1.3.13）→ latest.json = **1.3.13.2**；提交 `8ef78ad`。
- 对比图：`docs/design/theme-quick-1.3.13.2/compare-appearance-{dark,light}.png`。
