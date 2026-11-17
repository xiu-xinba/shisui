# 拾穗（持仓参谋）· 桌面版（Tauri 2）

A股 ETF 量化分析桌面软件：Rust 核心 + Web 前端（系统 WebView2 渲染）。

> ⚠️ 分析仅供参考，不构成投资建议。所有信号基于历史数据的公开规则，不保证未来有效。

## 安装（推荐）

```text
dist/Shisui-Setup-*.exe   # NSIS 安装包；版本由 src-tauri/Cargo.toml 决定（按用户安装，无需管理员）
```

默认安装到 `%LOCALAPPDATA%\Programs\Shisui`，主程序 `Shisui.exe`；界面与快捷方式显示「拾穗 / 持仓参谋」。
安装时可勾选「每日自动研判」（工作日 16:10 计划任务）。卸载不会删除 `%APPDATA%\ashare-quant` 下的持仓、设置与报告。

第三方组件与许可证见 [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md)；发布脚本会把它一并放入安装目录。

可复现发布（读取 Cargo 版本、构建、校验 OCR 资产、生成安装包）：

```powershell
powershell -ExecutionPolicy Bypass -File installer/build_release.ps1
```
发布前可单独检查版本一致性：`installer/check_versions.ps1`。

## 更新

安装 1.2.0 及以后，可在软件内「设置 → 关于 → 检查更新」一键升级，不再走安装向导：

- 构建后运行 `powershell -ExecutionPolicy Bypass -File installer/publish_update.ps1 -Notes "更新说明"`，会把安装包和 `latest.json` 写入 `%APPDATA%\ashare-quant\updates`
- 软件检查版本、验证 `latest.json` 的 Ed25519 签名、校验安装包 SHA-256，静默调用安装器，完成后自动重启
- 首次升级到带更新器的版本仍需手动安装一次

更新清单必须由离线 Ed25519 私钥签名；应用内置公钥，验签失败会拒绝显示或安装。密钥生成、发布签名与威胁模型见 [installer/UPDATE_SIGNING.md](installer/UPDATE_SIGNING.md)。

也可以直接运行新安装包原位升级：

- 自动读取旧版安装位置（包括旧名 `CangMou` / 「持仓参谋」及自定义目录）
- 检测到程序在运行会先关闭，再覆盖文件
- 清理旧品牌快捷方式、旧品牌计划任务与卸载注册项，避免出现两份安装；保留现有「Shisui Daily Report」计划任务及其启用/禁用状态
- 持仓、设置、报告都在 `%APPDATA%\ashare-quant`，升级不删除

若旧版是未安装的便携文件夹，请把新安装包安装到任意目录；数据仍会读取原目录。

## 运行

开发模式：

```bash
cd src-tauri
cargo run
```

发布版（便携文件夹）：

```bash
cargo build --release
# 产物 target/release/shisui.exe + assets/ocr/（模型与运行时）
```

运行要求：Windows 10/11。Windows 11 通常自带 WebView2 Runtime；Windows 10 可能需要手动安装，安装器会检查并提示下载（https://developer.microsoft.com/microsoft-edge/webview2/）。OCR 需要 Microsoft Visual C++ 2015-2022 Redistributable，安装器会检查，缺失时提示安装。

AI 连通性自检（可选）：

```bash
Shisui.exe --ai-test
# 结果写入 %APPDATA%\ashare-quant\reports\ai_test.txt（不包含 Key）
```

额度自检（可选）：

```bash
Shisui.exe --quota-test
# 结果写入 %APPDATA%\ashare-quant\reports\quota_test.json
```

## 开发与测试

本地完整检查（不启动 GUI，不读取真实持仓、AI Key 或报告）：

```powershell
powershell -ExecutionPolicy Bypass -File scripts/test.ps1
```

本机 `node` 不在 PATH 时，用 `-NodePath` 指定可执行文件：

```powershell
powershell -ExecutionPolicy Bypass -File scripts/test.ps1 -NodePath "C:\Users\31948\.dsh\tools\node-shim\node.cmd"
```

脚本依次执行：版本一致性检查（`installer/check_versions.ps1`）、Rust 单测（`cargo test --offline`）、`node --check` 检查 `src/app.js` 与 `src/holdings-model.js`、持仓模型测试（`node --test tests/holdings-model.test.js`）。任一步失败立即退出并返回 1，全部通过时输出 `TEST_OK`。

GitHub Actions（`.github/workflows/ci.yml`）在 push 到 `main`、提交 PR 和手动触发时运行同类检查（版本一致性、`cargo test --locked`、两个前端语法检查、前端测试）；工作流只做验证，不打包、不安装、不上传产物。

## 功能

- **总览**：一页看清市场温度、沪深300、成交额与持仓市值；今日结论、持仓信号、PE 锚、结构与风险
- **持仓**：紧凑持仓列表；点击行查看信号详情与走势；支持券商持仓文件导入与截图 OCR 导入；AI 解读
- **研判**：结论常驻 + 六个分栏（估值锚 / 情绪量能 / 结构分化 / 杠杆资金 / 历史顶底 / 条件清单）
- **设置**：外观（深浅色 / 密度 / 动效）、AI 模型（保存 / 测试连接）、AI 额度、每日研判（状态 / 立即生成 / 打开报告 / 开关计划任务）、数据与缓存、关于
- **AI 解读**：设置中填 OpenAI 兼容 API（已适配 OpenCode Zen 网关的 `User-Agent` + `x-opencode-session` 头）；Key 仅存本机 `ai_config.json`
- **每日研判**：`Shisui.exe --report` 生成 Markdown 报告到 `%APPDATA%\ashare-quant\reports`；安装时可注册工作日 16:10 计划任务

## 架构

```
ashare-quant-tauri/
  src-tauri/src/main.rs        # Tauri 命令（fetch_market / compute_signals / run_ocr ...）
  src-tauri/src/core/          # Rust 核心（复用自 egui 版，UI 无关）
    data.rs                    # 新浪K线/快照 + 东财涨跌分布 + 乐咕兜底
    signals.rs                 # 规则信号引擎（9 个单测）
    report.rs                  # 无界面每日研判报告（Markdown）
    quota.rs                   # AI 套餐额度聚合（OpenCode Go / Codex / Copilot / Claude）
    store.rs                   # 持仓存取
    holdings_import.rs         # 券商持仓文件导入
    ocr.rs                     # PP-OCRv4 管线（det+rec，ONNX Runtime）
  src/                         # 前端（无构建步骤，纯 HTML/CSS/JS + 本地化 ECharts）
  assets/ocr/                  # OCR 模型 + onnxruntime.dll（运行时读取 exe 同级目录）
```

数据链路说明：东财 push2/push2his 在部分网络环境下不可达（代理 fake-IP），K线主源为新浪，
涨跌家数主源为东财 push2ex（不可达时自动切乐咕 HTML）。估值以中证指数官网 PE 日频序列为主
（约 15 年，10 年分位），点位分位兜底；股息率取中证估值文件（仅近约 20 个交易日）；
股债性价比用 1/PE − 10Y 国债（东财）；两融余额与融资净买入来自东财。
汇金/社保/ETF 份额/北向资金无公开实时口径，界面明确标注「需人工跟踪」，不做臆测。
