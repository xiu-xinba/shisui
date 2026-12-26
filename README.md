# 拾穗（Shisui / 持仓参谋）

A股 ETF 本地量化研判桌面软件，使用 **Rust + Tauri 2 + WebView2** 构建。项目面向个人持仓跟踪与研判辅助：市场估值、情绪量能、结构分化、杠杆资金、历史顶底与持仓信号集中在一个本地工作台里。

> ⚠️ **免责声明**
>
> 本软件只做分析与信息整理，**不提供交易功能，不接入券商下单接口**。所有信号基于公开历史数据与固定规则，不保证未来有效；输出内容不构成投资建议。

## 核心特性

- **v1.3.0 / v1.5.0 研报工作台**：市场/组合/个股三种范围，冻结证据快照（`shisui-research-snapshot/2`）后生成、校验、保存、导出/导入研报；证据包与研报均带快照标识、规则版本、日期、来源和缺口。
- **个股多期财报质量（v2）**：JSON/CSV 模板导入，记录报告期、披露时间（`disclosed_at`）、币种、单位、合并/母公司范围、行业标记与公告链接；严格执行 `disclosed_at <= eval_date` 防未来函数门槛（回测模式下禁止缺少披露日，实盘展示给警告）；支持 3–5 年多期评估（所有者盈余近似 `OE_proxy = operating_cash_flow - |capex|`、累计 `OE/净利比` 含非正净利双负防护、ROE 中位数/最小值/标准差与高杠杆 ROE 提醒、分红连续性、净股本变化），并对银行/保险/券商等金融行业豁免经营/自由现金流失真惩罚。
- **总览**：市场温度（MA60 连续偏离映射）、沪深300、两市成交额、持仓市值、今日结论、持仓信号、PE 锚、结构分化与分指数风险画像提示（移除仓位操作指令）。
- **持仓**：
  - 本地持仓管理，信号详情与**收盘价**/MA20/MA60 走势（净值仅指基金单位净值，不用于持仓行情曲线）。
  - 支持券商导出的持仓文件导入（同花顺伪 `.xls` 制表符文本 / CSV / 分号文本；
    二进制 Excel 与 ZIP xlsx 暂不支持）。分隔符由表头行统一确定，支持带引号的
    千分位与名称；「成本价」与「成本金额」分列处理，只有金额时按 金额/份额
    换算单价，含义不明的「成本」列会明确报错而不是猜测。
  - 持仓首次读取成功（或确认空表）前，添加/导入/保存一律拒绝，避免用未确认的空数组覆盖磁盘。
  - 持仓列表、排序、详情与总览现价/浮盈统一使用共享报价（含报价日期、来源、回退/缺价状态）；技术观察的 250 日序列只负责技术指标。
  - 导入的数据日期只来自文件内容的明确标注；没有时显示「数据日期未知」，
    文件修改时间单独展示，不冒充数据截至日期。
  - 截图 OCR 导入作为备用路径，识别结果先预览、可修改、再合并；
    无法确信的成本/份额保留「待确认」状态，补全后才能入库。原图通过受限 IPC 预览，
    载入失败会显示原因与「重新选择截图」入口。OCR 可能错码
    （基线合成图 510300 被识别成 510388），界面始终要求逐行人工核对代码与金额。
  - 持仓表支持搜索、排序、来源与数据日期展示，并新增组合成本/盈亏统计与单标的 >40% 集中度提醒。
  - 新增、编辑、删除、导入共用串行提交队列，保存失败不丢已填内容。
- **罗盘（`shisui-compass-analysis/2`）**：六指数（沪深300/上证50/中证500/创业板/科创50/红利低波）就绪矩阵与四问评估；采用 10 年 PE 相对分位联合绝对回报安全垫（ERP / 股息率差）四档定档（深度低估/低估/合理/高估），剥离右侧趋势门控（趋势仅作背景观察，高估叠加量能 ≥80% 与动量转弱时输出高位放量波动提示），PB/PE 隐含 ROE 仅作代理参考；支持非重叠/周期末多折扩展窗口 walk-forward 验证（`conclusion_allowed=false`），未通过前只展示证据与缺口。
- **研判与宏观风向标**：估值锚、情绪量能、结构分化、杠杆资金、历史顶底、条件清单；新增 Tier 1 宏观观测（两融占流通市值四档杠杆 2%/3%/4%、东方财富 HSAHP AH 股溢价指数、沪深300 vs 中证500 PE 估值剪刀差），巴菲特指数与资金供需保留为 Tier 2 结构预留。
- **AI 解读**：可配置 OpenAI 兼容 API；Key 只保存在本机。
- **每日研判与独立投顾 Agent（Open Design 双调用架构）**：
  - 全宽书刊式研报阅读器，支持「深度研报 / 纯底账 / 原始 Markdown」三态切换，所有深度研报通过 `<!-- shisui-facts-anchor -->` 锚点无损保留原始客观底账，既有本地算法明确标注 `advisory_only`；生成前可直接从本机已登录的 OpenCode 后台服务导入真实可用模型（区分 `OpenCode Go`、`OpenCode API` 付费与免费模型）及思考强度档位，所有研报会话统一归拢在 `%APPDATA%\ashare-quant\shisui-advisor` 工作区并按北京时间精确到分钟命名。
  - 「设置 → Agent 引擎与画像」采用 CC Switch + Open Design 式多 CLI 引擎管理：默认推荐 **OpenCode**（强制只读沙箱 `bash/edit/write=deny` + 自动挂载随包本地 MCP Server `shisui-cli.exe mcp` 与只读插件 + Win32 Job Object 托管），同时支持 **OMP (`oh-my-pi`)** 与 **自定义 CLI（内置 DSH 无头预设）**；桌面端支持官方 GitHub Releases SHA-256 校验一键安装与离线本地包导入。多轮私人投顾追问可直接通过 `shisui-cli.exe mcp` 在 OpenCode Desktop / Claude Code / Codex / DSH 等外部专业宿主中进行并按需回写 `reports/report_YYYYMMDD.md`。
  - 独立 `shisui-agent` 技能包随安装包分发至 `agent/` 并支持 `%APPDATA%\ashare-quant\agent\` 热覆盖；内置 4 套投顾风格包（默认「李大霄书籍稳健价值风」，另含「新手白话启蒙风」「均衡防守与配置风」「宏观政策与景气追踪风」）及自定义 Markdown 风格库，强制附带「你可能没注意到的风险与反方视角」及免责声明；默认严格脱敏，仅传递持仓比例与盈亏百分比，绝不外发持仓具体份额与金额（除非用户显式勾选）。
  - 保留无界面 CLI 报告模式（`--report`）与工作日 16:10 计划任务（默认仅生成客观底账，可在设置中 opt-in 附加深度研报，超时/失败优雅降级保留客观底账）。
- **桌面体验**：深色 / 浅色（左侧日期栏图标快速切换）+ 跟随系统（设置 → 外观）、密度/动效偏好、窗口位置记忆、系统托盘、单实例、关闭行为设置。
- **一键更新**：本机更新目录 + Ed25519 签名清单 + SHA-256 校验 + 原生更新助手（`shisui-setup-helper.exe`，不调用 PowerShell）+ 可见安装窗口 `/UPDATEVIEW` → 版本回读 → 自动重启。
- **开发中（未发布；仅本地 main，版本仍 1.5.2）上证50 最小研究卡**：研判页新增只读「上证50研究」子页签（官方 000016 `2026-12-16` 静态 50 只名单、五类模板 + 待归类、质量/估值/风险/缺口四张卡，缺失「暂无」+原因码，不联网估值）；桌面专用手工财报 CSV：固定 15 列、dry-run 逐行校验、schema v3 版本/PIT 事务导入；`--serve`/demo 禁用并标「仅桌面版」；真实 Tauri 新页签视觉/交互与桌面 CSV 导入落盘验收 NOT_RUN，尚未进入发布包，见 [验收记录](docs/acceptance/shisui/sse50-minimal-2026-12-17/report.md)。
- **v1.5.2 沪深300 研究数据（1.5.x 小版本，不宣称完整 1.6.0）**：研判页只读「沪深300研究」页签；schema v3 严格 PIT 财报版本与首次启动自动迁移备份；CSIndex 当前成份/权重快照+手动 CSV；SSE 官方 ETF 份额（深市 missing）与标注为估算的份额变动净流入；HS300 成分等权 % above MA200（全市场 missing）；opt-in 巨潮公告元数据（不抓 PDF）；`--sync-research`/`--import-constituents` 与 `--report` 只读研究段。原 1.6.0 路线图（完整域/历史成分官方源/全量自动化等）仍未完成。

## 运行环境

- Windows 10 / 11。
- WebView2 Runtime；Windows 11 通常自带，Windows 10 可能需要手动安装。
- OCR 功能需要 Microsoft Visual C++ 2015-2022 Redistributable；安装器会检查并提示。
- 开发环境需要 Rust / Cargo、Node.js（前端测试）与 NSIS（打包）。

## 安装

发布产物是 NSIS 安装包：

```text
dist/Shisui-Setup-<version>.exe
```

- 按用户安装，无需管理员。
- 默认安装目录：`%LOCALAPPDATA%\Programs\Shisui`。
- 安装时可勾选「每日自动研判」计划任务。
- 升级不会删除 `%APPDATA%\ashare-quant` 下的持仓、设置与报告。
- 安装器会自动识别旧安装位置，包括旧名「持仓参谋 / CangMou」。

本仓库不把安装包提交到 Git；正式安装包由发布脚本生成。GitHub Releases 中的版本说明记录每个版本的变化，二进制是否附带以对应 Release 页面为准。

## 软件内更新

从 1.2.0 起，可以在「设置 → 关于 → 检查更新」升级：

1. 应用读取本机更新目录中的 `latest.json`。
2. 验证 Ed25519 签名与安装包 SHA-256，并把目标版本与 SHA-256 冻结在进程内快照中。
3. 应用把随程序安装的 `shisui-setup-helper.exe` 独占复制到 `%APPDATA%\ashare-quant\updates`（`create_new`，不覆盖已存在的文件），以 `update-agent` 启动原生更新助手；应用随即退出。
4. 原生助手等待主程序退出，在更新目录独占创建安装包暂存副本并从副本字节重算 SHA-256（与冻结清单不一致即拒绝执行），以只读共享锁定暂存副本后启动安装器 `/UPDATEVIEW`（显示进度条与文件展开日志的可见安装窗口）。
5. 安装器退出码非 0、安装后 FileVersion（前三段匹配且第四段为 0）或 `Shisui.exe --version-info` 的实际运行版本（与目标四段精确一致）任一不符，都写 `failed` 结果并尝试重启应用；仅在全部通过后才写 `success` 并重启。
6. 更新结果与日志写入 `%APPDATA%\ashare-quant\updates\update_result.json` / `update.log`（日志含暂存副本 SHA-256、安装器退出码、安装后 FileVersion 与运行版本）。全程不调用 Windows PowerShell。

> 尚未包含原生助手的旧版本（含已发布的 1.5.0.2）升级到首个携带原生助手的版本时，首次仍由旧版本自带的助手执行；升级完成后，后续更新走上述原生链路。

更新目录默认是：

```text
%APPDATA%\ashare-quant\updates
```

发布更新使用：

```powershell
# 必须绑定经审核的 40 位构建提交；输出目录用隔离绝对路径，避免覆盖正式更新目录
powershell -ExecutionPolicy Bypass -File installer/publish_update.ps1 `
  -ExpectedCommit <40位提交> `
  -DistDir "D:\builds\shisui-<version>" `
  -UpdatesDir "D:\builds\shisui-updates-test" `
  -Notes "更新说明"
```

更新签名机制、私钥位置与威胁模型见 [installer/UPDATE_SIGNING.md](installer/UPDATE_SIGNING.md)。签名私钥不在仓库内。

## 本地数据与隐私

数据保存在本机：

```text
%APPDATA%\ashare-quant\
├─ holdings.json        # 持仓
├─ ai_config.json       # AI 配置与 Key
├─ app_prefs.json       # 关闭行为等偏好
├─ window_state.json    # 窗口几何
├─ shisui.db            # 本地研究与历史行情/财报 SQLite 数据库（含升级前 .pre-v*.bak）
├─ reports\             # 每日研判报告
├─ cache\               # 行情缓存
├─ pack\                # 离线数据包（manifest/JSONL/current.json）
├─ raw\                 # 原始 HTTP 响应归档
├─ calendar\            # 交易日历缓存
├─ ocr_preview\         # OCR 临时预览（启动与关闭时自动清理）
└─ updates\             # 更新包与签名清单
```

- 卸载软件不会删除上述用户数据。
- 不做模拟登录、抓取券商客户端、读取内存或交易接口。
- 券商持仓文件只读取用户主动选择的文件，不保存账号信息。
- AI Key 只保存在本机 `ai_config.json`，不会提交到仓库。

**外发说明**（除行情公开接口外，本软件不会上传任何数据；下列功能在用户主动触发时才外发）：

- **模型与套餐**：设置 → 模型设置支持多条接口档案（左列档案卡 + 右侧编辑器，可新增/复制/删除/设为当前；新增可选 OpenCode Go、DeepSeek、OpenAI、Moonshot、智谱、DashScope、硅基流动等预设，也可自定义）。`/models` 列表拉取后可在可搜索列表里直接挑选，也支持手动输入；四家额度卡在下方（OpenCode 卡跟随当前档案）。AI 解读入口在总览/持仓右上角与研判页底部的「AI 解读」卡（弹层内可临时切换模型并「设为默认」）；每日研判在设置 → 每日研判。接口地址只允许公网 http/https，本机/内网地址会被拒绝。
- **AI 解读**：只有用户主动点击「AI 解读」时，才把当前有效版本的市场快照与持仓技术观察（代码/名称/技术语气/指标/观察文字，不含成本与份额）发送到**当前接口档案**配置的 OpenAI 兼容接口；Key 只发往该接口。持仓或信号版本不一致时请求不会发出；旧响应会被丢弃。
- **AI 额度**：读取本机各厂商的登录凭据，调用对应厂商的官方用量接口；凭据只发往其所属厂商。额度卡在 设置 → 模型设置 内，OpenCode 卡跟随当前档案。
- **软件更新**：只读本机更新目录的清单与安装包，不联网。
- **行情/估值数据**：从新浪、东方财富、中证指数等公开接口拉取，不含用户数据。

**缓存说明**：行情数据按当日缓存；「⟳ 刷新」只重新抓取当日数据，历史日期缓存保留作回退（失败时展示旧数据并标注其日期）；设置里的「清空行情缓存」才是显式清空全部缓存。生成失败时报告状态页会记录原因，latest.md 快照写失败也有独立提示。

**数据来源与时效**（页面与日报逐项显示数据日期、缓存抓取日、是否回退与来源；缓存抓取日不等于数据日期）：

| 数据 | 公开来源 | 时效与缺口 |
| --- | --- | --- |
| 指数/ETF 日线与快照 | 新浪财经 | 按交易日；停牌/接口失败时如实显示缺失或旧缓存 |
| PE 序列、沪深300 股息率 | 中证指数官网 | 近 10 个自然年、≥500 有效样本；同日冲突或最新域外值 → 当期估值未知 |
| 10 年期国债 | 东方财富公开接口（中债尚未接入） | 按同日或 ≤7 天共同日对齐（超出窗口 → 缺口） |
| 两融余额与占比 | 东方财富 | 数据日期随行展示（含融资余额/流通市值比四档观测）；失败时缺失 |
| AH 股溢价指数（HSAHP） | 东方财富 | 日频收盘观测；失败或非正值保持缺失 |
| 涨跌家数 | 东方财富 / 乐咕（备用） | 双源均失败时缺失 |
| 基金单位净值 | 东方财富基金档案（HTTPS） | 校验基金代码/名称/日期/重复冲突/有限正值后才缓存；净值滞后 → 折溢价标历史参考 |
| ETF 跟踪偏离/误差 | 净值 + 价格指数 | 偏离为算术差；样本≥30、相邻交易日、无分红窗口才给年化误差，否则明确显示缺口 |

事件类证据（回购/解禁/汇金等）与底层企业质量评分尚未接入，界面与日报保持明确缺口，不生成代填评分。

## 快捷键

| 按键 | 行为 |
| --- | --- |
| `F11` | 切换全屏（弹层打开时不响应） |
| `Esc` | 关闭弹层；无弹层时退出全屏；不会进入全屏 |
| `Enter` | 不再触发全屏 |
| 点 X | 首次询问「退出程序 / 最小化到托盘」，之后可修改 |

关闭行为可在「设置 → 启动与托盘」修改为（同区还有「启动时最小化到托盘」，下次启动生效）：

- 每次询问
- 退出程序
- 最小化到托盘

## 开发

### 目录结构

```text
ashare-quant-tauri/
├─ src-tauri/
│  ├─ src/main.rs               # Tauri 命令与窗口/托盘/更新启动逻辑
│  ├─ src/cli.rs                # 无头 CLI 参数分类与 --data-dir 隔离校验
│  ├─ src/commands.rs           # 桌面与 --serve 共用的命令分发层
│  ├─ src/serve.rs              # --serve 本机 HTTP、token、Host/Origin 与同用户会话校验
│  ├─ src/core/
│  │  ├─ data/                  # 行情、估值、两融、股息等数据链路与当日缓存（mod/http/cache/kline/macro_feeds）
│  │  ├─ db.rs                  # SQLite schema v3、PIT 版本表与事务/备份管理
│  │  ├─ hs300.rs               # 沪深300 PIT 成分、SSE ETF 份额、等权广度与公告元数据
│  │  ├─ sse50.rs               # 上证50 静态名单、行业模板、手工 CSV 财报导入与四卡证据
│  │  ├─ valuation.rs           # 市场证据规则（PE 分位/股息/股债差）
│  │  ├─ signals.rs             # 技术观察（未复权收盘价口径）
│  │  ├─ compass.rs + compass/  # ETF 决策罗盘、就绪矩阵与 walk-forward
│  │  ├─ research.rs + research_cmd.rs  # 研报工作台与证据包
│  │  ├─ pack.rs + pack_cmd.rs  # 离线数据包（manifest/JSONL/回滚）
│  │  ├─ trading_calendar.rs    # 交易日历
│  │  ├─ raw_archive.rs         # 原始响应归档
│  │  ├─ source_registry.rs     # 数据源注册表
│  │  ├─ etf_registry.rs / etf_metrics.rs  # ETF→指数映射与折溢价/跟踪
│  │  ├─ portfolio.rs           # 组合审阅
│  │  ├─ report.rs              # 每日研判报告
│  │  ├─ quota.rs               # AI 套餐额度聚合
│  │  ├─ ai_endpoint.rs / ai_providers.rs / ai_models.rs  # AI 连接校验与档案
│  │  ├─ store.rs               # 持仓存取与 serve 数据目录锁
│  │  ├─ holdings_import.rs     # 券商持仓文件导入
│  │  ├─ ocr.rs                 # PP-OCRv4 OCR 管线
│  │  ├─ update.rs              # 更新清单验签、冻结快照与原生助手启动
│  │  ├─ window_state.rs        # 窗口几何持久化
│  │  └─ app_prefs.rs           # 关闭行为等偏好
│  ├─ src/bin/shisui-setup-helper/ # 随包原生 helper（发布版无控制台窗口）
│  │  ├─ main.rs                # 子命令入口与参数解析
│  │  ├─ update_agent.rs        # update-agent：等待退出→暂存重哈希→/UPDATEVIEW→版本回读→结果→重启
│  │  ├─ task_migrate.rs        # 计划任务 XML 查询/迁移（quick-xml）
│  │  ├─ conflict_check.rs      # 逐路径归属/冲突预检
│  │  ├─ install_ops.rs         # write-pending、retire-old-uninstaller、uninstall-manifest
│  │  └─ winutil.rs             # Win32 版本资源、进程快照、重命名/隐藏属性/路径封装
│  ├─ icons/
│  └─ tauri.conf.json
├─ src/                         # 前端：无构建步骤，原生 HTML/CSS/JS + 本地 ECharts
├─ tests/                       # Node.js 模型与演示适配器测试
├─ assets/ocr/                  # OCR 模型与 onnxruntime.dll
├─ installer/                   # NSIS、构建、发布、签名脚本与自检
├─ scripts/test.ps1             # 本地一键测试
├─ scripts/smoke_release.ps1    # 运行入口冒烟
└─ .github/workflows/ci.yml     # GitHub Actions 检查
```

### 开发模式

```bash
cd src-tauri
cargo run
```

### 发布版构建

```powershell
powershell -ExecutionPolicy Bypass -File installer/build_release.ps1
```

脚本会：

1. 读取 `src-tauri/Cargo.toml` 版本。
2. 检查 `Cargo.toml` / `tauri.conf.json` / `version.4th` / `setup.nsi` 版本一致。
3. 构建 release（主程序 `shisui.exe` 与原生 `shisui-setup-helper.exe`）。
4. 组装 payload、校验 OCR 资产与 helper 的 SHA-256；helper 计入 `.shisui-files` 与构建清单 `helper_exe_sha256`。
5. 调用 NSIS 生成 `dist/Shisui-Setup-<version>.exe`；解包核验归档中的主程序、helper、许可证正文与卸载清单均与 payload/哈希一致。

### 网页模式（`--serve`）

同一份 `src/` 可由本机 HTTP 提供，供浏览器访问（127.0.0.1 随机端口 + 每次运行生成的 token）：

```powershell
Shisui.exe --serve --data-dir <隔离目录> [--web-dir src] [--open]
```

- `--data-dir` 必须显式指定且不得指向真实 `%APPDATA%\ashare-quant`；同一目录同时只允许一个实例。
- 网页模式不含：截图 OCR、文件选择、研报工作台写盘/财报、上证50 手工财报 CSV 导入（`preview_sse50_financials_csv` / `import_sse50_financials_csv`）、更新安装、计划任务；这些命令在 serve 下直接返回不支持。研判页「沪深300研究」（`get_hs300_research`）与「上证50研究」（`get_sse50_research`）只读证据通过 `/api/invoke` 读取隔离数据目录，手动同步走显式命令；普通浏览器 demo 明确显示演示/缺失状态且拒绝写入。
- AI Key 由服务端按档案解析，不写入浏览器存储。

#### 本机网页版入口（`--serve-web`，v1.5.7.2 起提供；v1.5.7.3 修复真实浏览器自动退出）

面向桌面快捷方式的本机网页版启动模式（v1.5.7.2 起随安装包提供；桌面快捷方式可将目标设为 `<安装目录>\Shisui.exe`、参数 `--serve-web`）：

```powershell
Shisui.exe --serve-web [--port <端口>] [--no-open] [--open]
```

- **数据目录与互斥**：固定使用真实用户数据目录 `%APPDATA%\ashare-quant`，不接受 `--data-dir` 绕过。桌面版与网页版共用数据目录 `.serve.lock` 单写者锁（全程持有，进程退出自动释放）；网页版遇桌面版占用时会弹出原生 MessageBox 并退出 1，桌面版在单实例检查之后、创建 WebView2 之前获取同一把锁，遇网页版占用时原生提示并退出 2，绝不静默并发写。再次启动已运行的桌面版仍由既有单实例插件聚焦已有窗口。
- **内嵌前端资源**：由 `tauri::generate_context!()` 内嵌到 exe，不依赖安装目录旁的 `src/`，也不接受 `--web-dir`；静态文件沿用路径清理、扩展名白名单、CSP 与 token `<meta>` 注入，token 不进入 URL。默认随机端口只绑定 `127.0.0.1`，通过 `explorer.exe` 打开默认浏览器；release 无控制台窗口，启动错误写 stderr 并弹原生错误框。
- **浏览器页面 presence 与自动退出**：仅 `--serve-web` 的首页会额外注入 `<meta name="shisui-serve-presence">` 与 `/serve-presence.js`；页面以 token 请求头建立同源流式 `GET /api/serve-presence`（SSE 心跳 500ms，不使用 `setInterval`/页面心跳定时器）。每个标签页一条连接；最后一个连接断开后宽限 2.5s 再优雅关闭 listener、释放锁并以 0 退出。宽限内刷新/重连会取消退出；多标签只关一个不退出；浏览器崩溃/RST/连接静默断开依赖 TCP 关闭与下一次 SSE 心跳写失败触发计数归零。普通 `--serve` 不注入、不启用 presence，原有隔离语义与测试保持不变。
- **自动化测试参数**：`--no-open` 仅供测试（正常启动默认打开默认浏览器）；`SHISUI_SERVE_WEB_NO_DIALOG=1` / `SHISUI_DESKTOP_NO_DIALOG=1` 仅用于测试抑制 MessageBox，生产使用不要设置。真实进程集成测试：`powershell -NoProfile -ExecutionPolicy Bypass -File scripts/test_serve_web.ps1 -ExePath <shisui.exe> [-TestDesktopConflict]`（使用隔离的 `%APPDATA%`，不触碰真实持仓）；真实 Edge 回归：`node scripts/test_serve_web_edge.js <shisui.exe>`（关闭浏览器后要求 5s 内 exit 0）。

### CLI 自检与研究数据命令（v1.5.2）

```bash
Shisui.exe --report      # 生成当日研判报告（末尾追加只读沪深300研究数据段，仅用本地 SQLite）
Shisui.exe --ai-test     # AI 连通性自检，结果不含 Key
Shisui.exe --quota-test  # 额度自检
Shisui.exe --sync-research --sources csindex,sse,breadth --as-of 2026-12-16 --data-dir <隔离目录>
Shisui.exe --import-constituents <调整事件.csv> --data-dir <隔离目录>
```

- `--sync-research` 默认来源 `csindex,sse,breadth`；`announcements` 永不默认启用，必须显式指定 `--sources announcements --announcement-codes <6位代码,...> [--announcements-start/end]`（仅元数据，不抓 PDF）。`--data-dir` 必须显式指定隔离目录。
- 手动成分 CSV 表头：`index_code(可省默认000300),con_code,effective_from,effective_to(可空),announced_at,observed_as_of,source`；严格校验日期/PIT，覆盖起点前或公告日前查询返回 missing，绝不用当前快照回填历史。
- 08:45 晨间定时同步任务、Tushare/SZSE/全市场广度/历史成分官方源/PDF 解析不在本轮实现，已列 PLAN 后续项；既有单一 16:10 `Shisui Daily Report` 计划任务不变。

## 测试

本地完整检查：

```powershell
powershell -ExecutionPolicy Bypass -File scripts/test.ps1
```

如果本机 `node` 不在 PATH：

```powershell
powershell -ExecutionPolicy Bypass -File scripts/test.ps1 -NodePath "C:\Program Files\nodejs\node.exe"
```

如需同时构建 debug 产物并执行运行入口冒烟（`scripts/smoke_release.ps1`）：

```powershell
powershell -ExecutionPolicy Bypass -File scripts/test.ps1 -Smoke
```

`scripts/test.ps1` 检查内容包括：

- 版本一致性检查（当前发布版本 1.5.3；Cargo/tauri `1.5.3`、`installer/version.4th=0`、安装器四段 `1.5.3.0`、`src/web-adapter.js` 与 `src/web-fixtures.js` 为 `1.5.3-web`）（`installer/check_versions.ps1`）。
- Cargo profile 守卫：`scripts/check_cargo_profile_guards.ps1`（断言 `src-tauri/Cargo.toml` 四个逐包 profile 段保留 `debug = false`，输出 `CARGO_PROFILE_GUARDS_OK`）。
- 运行时隐藏 PowerShell 静态守卫：`scripts/check_no_hidden_powershell.ps1`（递归扫描 `src-tauri/src/**/*.rs`、`src-tauri/build.rs`、`installer/setup.nsi` 与 payload 的非注释/非测试代码，payload 同时按 ASCII 与 UTF-16LE 扫描：禁止运行时 PowerShell/脚本宿主引用、5 个旧 `.ps1` 与 payload 内脚本；要求安装器调用原生 helper），成功输出 `NO_HIDDEN_POWERSHELL_OK`。
- 随包许可证完整性检查：`scripts/check_licenses.ps1`（校验 `THIRD_PARTY_NOTICES.md`、`licenses/` 下 11 份必需正文引用及 ECharts/zrender 关键条款，输出 `LICENSE_COMPLETENESS_OK`；CI 与本地共用）。
- 构建原生 helper：`cargo build --offline --locked --bin shisui-setup-helper`；随后 7 个安装器自检通过 `SHISUI_HELPER_EXE` 调用该原生二进制：`task_migrate_selftest.ps1`、`updateview_task_selftest.ps1`、`uninstall_manifest_selftest.ps1`、`retire_old_selftest.ps1`、`conflict_selftest.ps1`、`setup_flow_selftest.ps1`、`release_chain_selftest.ps1`（均含 `try/finally` 清理临时目录）。
- 发布路径边界自检：`Test-ReleasePathGuard`（`installer/release_common.ps1`）。
- Rust lint：`cargo clippy --offline --locked --all-targets -- -D warnings`。
- Rust 单元测试：`cargo test --offline --locked`（当前主程序 598 项 + 原生 helper 16 项 = 614 passed、1 ignored）。
- 前端 JS 语法检查（`node --check`）与 Node 测试套件（`node --test`）：文件清单与数量以 `scripts/test.ps1` 的 `$nodeCheckFiles` / `$nodeTestFiles` 为准（当前 11 个语法检查、10 个套件 / 216 项；包含 `tests/contract-sync.test.js`、`tests/render-boundary.test.js` 与 `tests/view-guard.test.js` 的 HS300/SSE50 运行时、B-17 重复代码阻断、术语表、复盘提醒与 T3 边界测试）。
- 传入 `-Smoke` 时额外执行：`cargo build --offline --locked` 与 `scripts/smoke_release.ps1`（校验版本信息、`--serve` 隔离/拒绝/令牌 API、罗盘三态、第 65+ 连接与慢头超时探针）。

GitHub Actions（`.github/workflows/ci.yml`）在 push / PR / 手动触发时执行版本检查、Cargo profile 守卫（`scripts/check_cargo_profile_guards.ps1`）、运行时隐藏 PowerShell 静态守卫（`scripts/check_no_hidden_powershell.ps1`）、原生 helper 构建（`cargo build --locked --bin shisui-setup-helper`）、许可证完整性检查（`scripts/check_licenses.ps1`）、上述 7 个安装器自检、`cargo clippy --locked`、`cargo test --locked`、`cargo build --locked`、隔离 `$env:APPDATA` 下的 `scripts/smoke_release.ps1`（不再跳过真实 APPDATA 拒绝验证），以及前端语法检查与 Node 测试套件（清单同 `scripts/test.ps1`，当前 11 个语法检查、10 个 Node 套件）；当前只做验证，不打包、不安装、不上传产物。

## 数据源说明

- 指数日线主源：中证指数（000001/000016/000300/000905）→ 新浪 → 腾讯 → 东方财富（备源）；其余指数与 ETF 为 新浪 → 腾讯 → 东方财富。
- 涨跌家数：东方财富 push2ex；不可达时切乐咕 HTML。
- PE 分位：中证指数官网日频序列，近 10 年自然年窗口（≥500 样本）。
- 股息率 / 股息率差：中证估值文件（保留原始序列与同日冲突检测）；股息率差为股息率减 10Y 国债收益率（≤7 日共同日对齐）。
- 股债性价比（ERP）：1/PE − 10Y 国债收益率。
- 宏观与结构风向标：两融余额及占流通市值比（东方财富）、AH 股溢价指数（东方财富 HSAHP，5 年窗口分位）、沪深300 与中证500 PE 估值剪刀差（中证 PE 现值对比）；巴菲特指数与市场供需结构暂作 Tier 2 预留。
- 汇金、社保、北向资金等无公开实时口径，界面明确标注「需人工跟踪」，不做臆测；ETF 份额仅接入 SSE 官方源（默认 510300，深市 missing）。
- **v1.5.2 研究数据增量（1.5.x 小版本，不占用/不宣称完整 1.6.0；原 1.6.0 路线图未完成）**：沪深300 PIT 成分当前快照仅来自 CSIndex 公开 `.xls` + 手动/CSV 调整事件，覆盖前 missing；权重独立 `weight_as_of`；SSE 官方 ETF 份额为当前唯一已确认份额源（默认 510300），深市 missing，净流入仅「份额变动估算，非官方净流入」；东财 `fqt=1` 前复权日线计算 HS300 成分等权 % above MA200（≥200 样本），全市场广度保持 missing；巨潮公告仅显式 opt-in 元数据（不抓 PDF）；财报 schema v3 保留版本并按 `knowledge_cutoff` 查询，v3 前历史显式部分覆盖。上述仅本地研究证据，不进入统一评分、无买卖/仓位指令、不承诺收益。

## 版本记录

每个版本的变化见 [CHANGELOG.md](CHANGELOG.md)。近期版本：

- **v1.5.3**：1.5.x 小版本（不占用/不宣称 1.6.0）：新增上证50 最小研究卡（只读）与 15 列手工财报 CSV 导入（复用 schema v3 事务），并完成全面审查 40 项修复（P0 1 / P1 22 / P2 17，覆盖安全隔离、安装/更新链、数据口径、研判与前端边界）及共享许可证校验/CI 隔离门禁；剩余 7 项 P3 暂缓，§8 保持未勾选。
- **v1.5.2**：1.5.x 小版本（不占用/不宣称 1.6.0）：研判页只读「沪深300研究」页签、schema v3 严格 PIT 财报版本与首次启动自动迁移备份（`shisui.db.pre-v3.bak`）、CSIndex 当前快照+手动 CSV、SSE ETF 份额（深市 missing）与份额变动估算（非官方净流入）、仅 HS300 成分等权 MA200 广度（全市场 missing）、opt-in 公告元数据（不抓 PDF）、CLI `--sync-research`/`--import-constituents` 与 `--report` 只读研究段、渲染边界修复（后台刷新不覆盖活动表单）；完整原 1.6.0 路线图与§8 欠账仍未完成。
- **v1.5.0**：投资内核 v2 全面升级（`shisui-compass-analysis/2` 10 年相对+绝对联合定档、剥离右侧趋势门控、交易日历对齐 completed bar、非重叠多折扩展 walk-forward；`shisui-research-snapshot/2` 3–5 年多期财报质量、`OE_proxy`、严格 `disclosed_at` 防未来函数与金融行业豁免；Tier 1 宏观风向标接线与 8 项本地算法修复）。
- **v1.4.0.x**：ETF 决策罗盘（四问/情景/决策日志/回测门槛）、数据层 Pack/交易日历/原始归档、serve 按客户端连接绑定当前 Windows 用户与登录会话、更新目标二次确认、研报校验单一门槛。
- **v1.3.x**：研报工作台（证据快照/生成/校验/保存/导出导入）、个股财报首版、券商持仓文件导入、OCR 导入、一键更新分阶段安装。
- **v1.2.14**：ETF→指数映射注册表（待核验门控，不猜指数）、组合审阅（同指数暴露/覆盖分母/研究优先矩阵）、资金纪律四项本地确认、持仓页组合审阅卡与日报覆盖小节。
- **v1.2.13**：价值研判模块（规则版本/状态/原因码）、PE 分位按指数各算各（5 年窗口/500 样本/并列 0.5 计）、股债差同日交集、技术指标迁移为「技术观察」（移除加减仓与固定百分比）、规则登记文档。
- **v1.2.12**：信号竞态守卫抽共享模块并补生产模块测试、宽屏详情右侧非模态面板、导入大工作面（预览/原图并排）。
- **v1.2.11**：设计系统落档（DESIGN.md / UX-CONTRACT.md）、设计令牌与标题层级归一、全局涨跌语义色、总览阅读主线重排、持仓页状态区稳定、涨跌条比例与表单 aria-invalid 修正。
- **v1.2.10**：第三方许可证正文随包（licenses\ + 每 crate 副本）、安装器组件必选与计划任务迁移、发布版本元数据校验、更新暂存副本与精确版本比对、隐私说明统一。
- **v1.2.9**：刷新与清缓存分离、缓存回退与原子写入加固、关闭草稿保护协议、AI 弹层代次、窗口恢复可达性、OCR 资源上限与阅读排序修复。
- **v1.2.8**：导入解析重写（CSV 引号/成本金额歧义/坏行原因）、OCR 字段保守识别、信号版本守卫与提交队列、数据日期语义修正、估值缺失解释修正。
- **v1.2.7**：行情/信号/额度并行提速，持仓表搜索排序，导入计数对齐，旧 CSS 清理。
- **v1.2.6**：券商持仓文件导入、图表 tooltip/图例完善、首次启动跟随系统主题。
- **v1.2.5**：系统托盘、单实例、X 关闭行为设置。
- **v1.2.4**：一键更新可靠性修复与更新弹层。
- **v1.2.3**：前端可访问性、弹层焦点、行情错误提示、窗口记忆、Ed25519 更新验签等系列修复。

## 第三方组件

OCR 模型与运行时、ECharts、Rust crate 等第三方组件及许可证见 [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md)。该文件会随安装包一起放入安装目录。

## 项目状态

- 当前为私有项目。
- 旧版软件内更新链路已在历史原位升级场景验证；原生助手链路已通过本地门禁、合成目录/隔离副本演练与发布构建，并已发布 `v1.5.1`（GitHub Release 与本机已签名更新源；CI 通过）。发布后用户报告“刚刚更新了，本次未弹出报警”，已登记为真实环境用户实测反馈；真实安装器 `/S` 逐步证据、首次旧版助手转换具体证据、第二用户等细项仍为 NOT_RUN，详见[本轮验收记录](docs/acceptance/shisui/native-update-chain-2026-12-16/report.md)。
- 前端与核心逻辑有自动化测试，但 GUI 交互仍建议在正常桌面环境人工验收。
