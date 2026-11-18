# 拾穗（Shisui / 持仓参谋）

A股 ETF 本地量化研判桌面软件，使用 **Rust + Tauri 2 + WebView2** 构建。项目面向个人持仓跟踪与研判辅助：市场估值、情绪量能、结构分化、杠杆资金、历史顶底与持仓信号集中在一个本地工作台里。

> ⚠️ **免责声明**
>
> 本软件只做分析与信息整理，**不提供交易功能，不接入券商下单接口**。所有信号基于公开历史数据与固定规则，不保证未来有效；输出内容不构成投资建议。

## 核心特性

- **总览**：市场温度、沪深300、两市成交额、持仓市值、今日结论、持仓信号、PE 锚、结构分化与风险提示。
- **持仓**：
  - 本地持仓管理，信号详情与净值/MA20/MA60 走势。
  - 支持券商导出的持仓文件导入（同花顺伪 `.xls` 制表符文本 / CSV / 分号文本；
    二进制 Excel 与 ZIP xlsx 暂不支持）。分隔符由表头行统一确定，支持带引号的
    千分位与名称；「成本价」与「成本金额」分列处理，只有金额时按 金额/份额
    换算单价，含义不明的「成本」列会明确报错而不是猜测。
  - 导入的数据日期只来自文件内容的明确标注；没有时显示「数据日期未知」，
    文件修改时间单独展示，不冒充数据截至日期。
  - 截图 OCR 导入作为备用路径，识别结果先预览、可修改、再合并；
    无法确信的成本/份额保留「待确认」状态，补全后才能入库。
  - 持仓表支持搜索、排序、来源与数据日期展示。
  - 新增、编辑、删除、导入共用串行提交队列，保存失败不丢已填内容。
- **研判**：李大霄框架六维分栏——估值锚、情绪量能、结构分化、杠杆资金、历史顶底、条件清单。
- **AI 解读**：可配置 OpenAI 兼容 API；Key 只保存在本机。
- **每日研判**：无界面 CLI 报告模式，可注册工作日 16:10 计划任务。
- **桌面体验**：深浅色主题、密度/动效偏好、窗口位置记忆、系统托盘、单实例、关闭行为设置。
- **一键更新**：本机更新目录 + Ed25519 签名清单 + SHA-256 校验 + 静默安装/重启。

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
2. 验证 Ed25519 签名与安装包 SHA-256。
3. 启动独立更新助手，关闭主程序、静默安装、校验版本并自动重启。

更新目录默认是：

```text
%APPDATA%\ashare-quant\updates
```

发布更新使用：

```powershell
powershell -ExecutionPolicy Bypass -File installer/publish_update.ps1 -Notes "更新说明"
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
├─ reports\             # 每日研判报告
├─ cache\               # 行情缓存
└─ updates\             # 更新包与签名清单
```

- 卸载软件不会删除上述用户数据。
- 不做模拟登录、抓取券商客户端、读取内存或交易接口。
- 券商持仓文件只读取用户主动选择的文件，不保存账号信息。
- AI Key 只保存在本机 `ai_config.json`，不会提交到仓库。

**外发说明**（除行情公开接口外，本软件不会上传任何数据；下列功能在用户主动触发时才外发）：

- **AI 解读**：点击「AI 解读」时，把市场快照与持仓信号摘要（代码/名称/信号结论/评分/技术指标，不含成本与份额）发送到**用户自己在设置里配置的** OpenAI 兼容接口；Key 只发往该接口。
- **AI 额度**：读取本机各厂商的登录凭据，调用对应厂商的官方用量接口；凭据只发往其所属厂商。
- **软件更新**：只读本机更新目录的清单与安装包，不联网。
- **行情/估值数据**：从新浪、东方财富、中证指数等公开接口拉取，不含用户数据。

**缓存说明**：行情数据按当日缓存；「⟳ 刷新」只重新抓取当日数据，历史日期缓存保留作回退（失败时展示旧数据并标注其日期）；设置里的「清空行情缓存」才是显式清空全部缓存。生成失败时报告状态页会记录原因，latest.md 快照写失败也有独立提示。

## 快捷键

| 按键 | 行为 |
| --- | --- |
| `Enter` | 普通窗口且焦点不在输入/交互控件时进入全屏 |
| `Esc` | 关闭弹层；无弹层时退出全屏；不会进入全屏 |
| 点 X | 首次询问「退出程序 / 最小化到托盘」，之后可修改 |

关闭行为可在「设置 → 关于」修改为：

- 每次询问
- 退出程序
- 最小化到托盘

## 开发

### 目录结构

```text
ashare-quant-tauri/
├─ src-tauri/
│  ├─ src/main.rs               # Tauri 命令与窗口/托盘/更新启动逻辑
│  ├─ src/core/
│  │  ├─ data.rs                # 行情、估值、两融、股息等数据链路
│  │  ├─ signals.rs             # ETF 信号规则引擎
│  │  ├─ report.rs              # 每日研判报告
│  │  ├─ quota.rs               # AI 套餐额度聚合
│  │  ├─ store.rs               # 持仓存取
│  │  ├─ holdings_import.rs     # 券商持仓文件导入
│  │  ├─ ocr.rs                 # PP-OCRv4 OCR 管线
│  │  ├─ update.rs              # 更新清单验签与安装
│  │  ├─ window_state.rs        # 窗口几何持久化
│  │  └─ app_prefs.rs           # 关闭行为等偏好
│  ├─ icons/
│  └─ tauri.conf.json
├─ src/                         # 前端：无构建步骤，原生 HTML/CSS/JS + 本地 ECharts
├─ tests/                       # Node.js 持仓模型测试
├─ assets/ocr/                  # OCR 模型与 onnxruntime.dll
├─ installer/                   # NSIS、构建、发布、签名脚本
├─ scripts/test.ps1             # 本地一键测试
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
2. 检查 `Cargo.toml` / `tauri.conf.json` / `setup.nsi` 版本一致。
3. 构建 release。
4. 组装 payload、校验 OCR 资产哈希。
5. 调用 NSIS 生成 `dist/Shisui-Setup-<version>.exe`。

### CLI 自检

```bash
Shisui.exe --report      # 生成当日研判报告
Shisui.exe --ai-test     # AI 连通性自检，结果不含 Key
Shisui.exe --quota-test  # 额度自检
```

## 测试

本地完整检查：

```powershell
powershell -ExecutionPolicy Bypass -File scripts/test.ps1
```

如果本机 `node` 不在 PATH：

```powershell
powershell -ExecutionPolicy Bypass -File scripts/test.ps1 -NodePath "C:\Program Files\nodejs\node.exe"
```

检查内容包括：

- 版本一致性检查。
- Rust 单元测试。
- `node --check src/app.js`。
- `node --check src/holdings-model.js`。
- 持仓模型 Node 测试。

GitHub Actions 在 push / PR / 手动触发时执行同类检查；当前只做验证，不打包、不安装、不上传产物。

## 数据源说明

- K 线主源：新浪。
- 涨跌家数：东方财富 push2ex；不可达时切乐咕 HTML。
- PE 分位：中证指数官网日频序列，约 10 年分位。
- 股息率：中证估值文件，近期约 20 个交易日口径。
- 股债性价比：1/PE − 10Y 国债收益率。
- 两融：东方财富。
- 汇金、社保、ETF 份额、北向资金等无公开实时口径，界面明确标注「需人工跟踪」，不做臆测。

## 版本记录

每个版本的变化见 [CHANGELOG.md](CHANGELOG.md)。近期版本：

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
- 软件内更新链路已在真实原位升级场景验证。
- 前端与核心逻辑有自动化测试，但 GUI 交互仍建议在正常桌面环境人工验收。
