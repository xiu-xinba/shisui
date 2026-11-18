# 拾穗 · 实施自测报告（attempt-01）

- 实施日期：2026-11-18
- 审查基线：`bf329405fb9923b0f4989325d9d5ff4f6c4dfd6c`（v1.2.7）
- 实施起点：与基线相同（`git rev-parse HEAD` = `bf329405`，工作区干净，分支 `main`）
- 最终版本：**1.2.12**（Cargo.toml / tauri.conf.json / setup.nsi 一致，check_versions 通过）
- 最终分支/HEAD：`main` / 见 §2 提交清单；工作区在提交后干净
- 自评状态：**IMPLEMENTED_WITH_VALIDATION_GAPS**（安装矩阵与部分 GUI 矩阵存在缺口，见 §9）

## 1. 实施环境

- Windows 10.0.28000 x64，Git Bash + PowerShell 5.1
- Rust 工具链：cargo 需先 `vcvars64.bat`（ring/cc 需要 MSVC 环境；`scripts/test.ps1` 在本机已可直接运行）
- Node：`C:\Users\31948\.dsh\tools\node-shim\node.cmd`（`node` 不在 PATH，test.ps1 用 `-NodePath` 指定）
- 网络访问：新浪/东财等公开接口可用；github.com 的 `microsoft/onnxruntime` 返回 404（本机网络限制），ONNX Runtime 许可证改由 PyPI 官方 wheel（1.32.0 win_amd64）内提取

## 2. 每个阶段 / patch 的提交

| 阶段 | 版本 | 提交 | 范围 |
| --- | --- | --- | --- |
| A | 1.2.8 | `87bec37` | 持仓导入解析重写（CSV 引号/成本金额歧义/坏行原因）、OCR 字段保守识别 + 真图推理测试、compute_signals 下标与错误传播、前端信号版本守卫 + 提交队列 + 编辑精度、导入日期语义、估值缺失解释 |
| B | 1.2.9 | `2ac4bf2` | 缓存回退与原子写入、刷新/清缓存分离、原生关闭草稿保护协议、AI 弹层代次、窗口恢复可达性、OCR 资源上限、OCR 阅读排序、阻塞命令异步化 |
| C | 1.2.10 | `36da9f4` | 第三方许可证随包、安装器组件必选、计划任务迁移、构建失败保留旧包 + 路径护栏、发布版本元数据校验、更新暂存副本与精确版本比对、隐私文档统一 |
| D | 1.2.11 | `9048cac` | 设计令牌与标题层级归一、全局涨跌语义色、总览阅读主线重排、持仓页状态区稳定、DESIGN.md / UX-CONTRACT.md |
| E | 1.2.12 | 本次提交 | view-guard 共享模块 + 生产模块测试、宽屏详情非模态面板、导入大工作面、涨跌色层级修复（.pos/.neg !important）、NSIS payload 目录参数化 |

## 3. 问题映射（B/F/X/R/U 逐项）

状态：✅ 已修复并验证；⚠️ 已修复、验证存在缺口（原因见证据列）；❌ 未做（原因见证据列）。

| 编号 | 问题 | 修复位置 | 行为变化 | 回归用例 | 证据 | 状态 |
| --- | --- | --- | --- | --- | --- | --- |
| B1 | 刷新先毁全部缓存、最新缓存损坏不回退 | `core/data.rs`（cached_json_in/fallback_cache_in/write_cache_atomic/clear_today_cache）、`report.rs:generate_daily_report`、前端 refreshMarket | 强刷新只清当日缓存；抓取失败按日期从新到旧逐个尝试旧缓存；写入原子替换；回退日期进 source_note | cache_tests 6 条（fresh/fallback/损坏候选/无回退/清当日保留历史/损坏重抓） | `test.ps1` Rust 全绿；STATIC+UNIT | ✅ |
| B2 | ai_config 损坏/不存在不分；报告与状态文件非原子 | `main.rs`(load_ai_config_blocking/save)、`store.rs:write_atomic`、`app_prefs.rs`、`update.rs:write_result`、`window_state.rs:save_to`、`report.rs`（latest_error.txt） | 损坏时报错提示可重填；所有小文件原子写；latest.md 失败落盘 latest_error.txt 并在状态页显示 | Rust 单测（record_report_* 3 条已有）+ 编译验证 | UNIT | ✅ |
| B3 | 解析/哈希/进程等待阻塞主线程；重复提交 | `main.rs`：parse_holdings_file/check_update/install_update/set_daily_task/ai_config 全部 async+spawn_blocking；`update.rs` UPDATE_IN_PROGRESS；TASK_OP_IN_PROGRESS | 重操作移出主线程；更新与计划任务防重入 | helper_script_parses / version matrix（真实 PowerShell 运行） | UNIT+INTEGRATION | ✅ |
| B4 | 原生 X 直接退出丢草稿 | `main.rs` CloseRequested → `app-close-requested`；前端统一处理器 | 先草稿保护（可取消）再执行退出/托盘/询问；前端不可达时回退旧行为 | 前端逻辑走 requestCloseSheet（有 guard 单测覆盖 HM.isDraftDirty）；真实 X 按钮交互未在 GUI 验证 | UNIT + 代码审查；GUI 缺口 | ⚠️ |
| B5 | AI 弹层过期回填 | `app.js openAiReview`（seq + 节点捕获 + isConnected）+ closeSheet 作废 | 旧请求不得回填新弹层/继续调用 | 代次语义由 view-guard 测试覆盖；真实 A/B 时序未在 GUI 演练 | UNIT（守卫）+ 代码审查 | ⚠️ |
| B6 | 窗口恢复仅 1px 交集即认为可见 | `window_state.rs`（intersection_size/visible_enough，220×90 或 1/4 面积） | 只剩边缘缝时改居中 | window_state tests 3 条新增（负坐标/副屏断开/任务栏/1px） | UNIT（纯函数）；真实显示器变化未复现，未写“已复现” | ✅（逻辑级） |
| B7 | OCR 解码无上限 | `ocr.rs`（MAX_IMAGE_BYTES/SIDE/PIXELS、check_image_dims、into_dimensions 预检） | 超限可解释拒绝，不解码 | image_dims 检查 + 伪造大尺寸 BMP 拒绝 + 坏输入后恢复 | UNIT | ✅ |
| B8 | OCR 阅读排序比较器不满足传递性 | `ocr.rs:sort_reading_order`（中位行高聚类 → 固定行号 → 行内 x） | 全序、确定 | 审查反例 + 多行错位两条测试 | UNIT | ✅ |
| F1 | 旧信号覆盖新持仓 | `app.js computeSignals` + `view-guard.js` | 请求绑定 (seq, rev)；旧结果成功/失败都不得提交 | view-guard 7 条（生产模块重放 A/B 乱序） | UNIT | ✅ |
| F2 | 导入与编辑/删除丢更新 | `app.js commitHoldings` 串行队列 | 四入口共用；执行时读最新 rows；失败保留输入 | 队列逻辑代码审查 + HM.mergeOcr/upsert/remove 单测；两操作真实并发未在 GUI 演练 | UNIT + 代码审查 | ⚠️ |
| F3 | 原生关闭与草稿保护 | 同 B4 | 同 B4 | 同 B4 | 同 B4 | ⚠️ |
| F4 | AI 弹层过期回填 | 同 B5 | 同 B5 | 同 B5 | 同 B5 | ⚠️ |
| F5 | 编辑丢精度 | `openHoldingForm`（原始数值输入）；HM.normalizeRow null→NaN | 1.23456 保持；空成本不再静默存 0 | holdings-model tests（normalize null/NaN 3 条新增） | UNIT；GUI 表单交互未演练 | ✅（模块级） |
| F6 | 结构涨跌条比例错 | `app.js rsStructure`（`|pct|×10000/3`） | ±3% 为满幅 | 代码级修正（GUI 研判页截图未覆盖该区） | STATIC | ⚠️ |
| F7 | pos/neg 无颜色规则 | `styles.css` 全局 `.pos/.neg`（!important 防层级覆盖） | 全局红涨绿跌生效 | GUI 截图 ui-real-03（+4.05% 红 / -58.43% 绿） | UI_REAL | ✅ |
| F8 | 错误字段无 aria 关联 | `openHoldingForm` showError(field) + aria-invalid/aria-describedby | 出错字段标记并聚焦 | 代码审查；表单错误路径未 GUI 演练 | STATIC | ⚠️ |
| X1 | 第三方资料只有链接 | `THIRD_PARTY_NOTICES.md` 重写；`licenses/`（Apache/MIT/BSD3/MPL/Zlib/ONNX LICENSE+ThirdPartyNotices/ECharts NOTICE）；build_release 收集每 crate LICENSE 到 `licenses\crates\` + CARGO-DEPENDENCIES.txt | 正文与版权随包；构建缺源码即失败 | 真实 NSIS 构建成功含 licenses（见 §6 C4 NSIS 测试）；579 crate / 536 有副本 / 43 无文件已列入清单 | INTEGRATION（真实构建） | ✅ |
| X2 | 主程序组件可取消 | `setup.nsi` SecMain `SectionIn RO` | 不可取消 | NSIS 编译通过（桩 payload）；真实安装矩阵未跑 | STATIC+NSIS compile | ⚠️ |
| X3 | 目录变化不迁移任务 | `installer/task_migrate.ps1` + setup.nsi MigrateDailyTask | 只改路径与参数，保留 Enabled/时间；不重复创建 | PS 语法检查通过；schtasks 真实矩阵（存在/禁用/交互/静默）未在隔离环境执行 | STATIC；INSTALL_REAL 缺口 | ⚠️ |
| X4 | 构建失败删旧包 | `build_release.ps1` 重写（只清 .building.exe、路径护栏、-DistDir/-FailStage） | 失败保留全部历史包 | 真实构建三个失败阶段（prereq/cargo/nsis）下旧包 SHA 不变（§6） | INTEGRATION | ✅ |
| X5 | 只信文件名；前缀比较版本 | `publish_update.ps1`（安装器+payload FileVersion 校验）；`update.rs` PS_VERSION_CHECK | 改名旧包/损坏元数据拒绝；安装后 1.2.8.0 通过、1.2.80.0/1.2.7.0/1.2.8.1 拒绝 | Rust 行为测试在真实 PowerShell 运行 6 反例 | UNIT+INTEGRATION | ✅ |
| X6 | 校验与执行时间窗 | `update.rs helper_script`（暂存副本 + 句柄内哈希 + 只读共享句柄直到安装结束） | 执行前被替换 → 哈希不符拒绝执行 | helper_script 断言 + PowerShell 解析测试；真实替换攻击未演练（威胁模型文档已如实声明同用户限制） | UNIT；攻击演练缺口 | ⚠️ |
| X7 | 隐私与功能说明不一致 | README「本地数据与隐私」、payload README、setup.nsi 欢迎页、UPDATE_SIGNING.md、app.js AI 说明 | 区分本机/外发、刷新/清缓存、数据日期、Ed25519 vs Authenticode | 文档对照代码审查 | STATIC | ✅ |
| X9 | 测试补齐 | 各阶段测试 | 见 §4/§5 | Rust 117 passed/1 ignored；前端 25+9+7 | UNIT/INTEGRATION | ✅（覆盖范围见下） |
| R1 | 窗口恢复 | 同 B6 | 同 B6 | 同 B6 | UNIT | ✅（逻辑级） |
| R2 | OCR 资源上限 | 同 B7 | 同 B7 | 同 B7（未复现 OOM，报告如实写“未复现”） | UNIT | ✅ |
| R3 | OCR 排序 | 同 B8 | 同 B8 | 同 B8（“排序缺陷已确认”，“panic 未复现”分开记录） | UNIT | ✅ |
| U1/U4/U7 | 设计系统 | `styles.css` 令牌 + DESIGN.md + UX-CONTRACT.md | 令牌唯一归属、层级归一 | DESIGN/CONTRACT 与代码对照；check_versions/CI 通过 | STATIC | ✅ |
| U2 | 总览重排 | `app.js renderOverview` | 阅读主线（组合→关注→市场→研判→口径） | GUI 截图 ui-real-01/02/06 | UI_REAL | ✅ |
| U3/U5/U6 | 持仓工作面 | `renderHoldings` + layout.css | 状态区稳定、首屏 ≥5 行、列对齐 | GUI 截图 ui-real-03 | UI_REAL | ✅ |
| U7（其余页面） | 研判/设置渐进优化 | 现有规则沿用 + 文档化 | 未大改 | 研判页未单独截图 | STATIC | ⚠️ |
| B8/F6 之外的小整理 | D7 | `view-guard.js` 抽取、holdingDetailBody 共享 | 纯函数模块化 | view-guard tests | UNIT | ✅ |

A 阶段补充（对应审查 B1/B2/B3/B7/F1/F2/F5/B7/X6 之外的 A1–A8）：A1（CSV/金额歧义）、A2（OCR 字段保守识别）、A3（信号下标/错误传播）、A7（导入日期语义）、A8（估值缺失解释）均已在 1.2.8 修复并带测试；A8 的研究模型反例（无 PE 点位 10% 等）见 `tests/research-model.test.js`。

## 4. 测试命令与结果

命令（每次阶段提交前均运行）：

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/test.ps1 -NodePath "C:\Users\31948\.dsh\tools\node-shim\node.cmd"
```

最终结果（1.2.12）：`TEST_OK`

- 版本一致性：OK（Cargo/tauri.conf/setup.nsi = 1.2.12）
- `cargo clippy --offline --all-targets -- -D warnings`：通过
- Rust 测试：**117 passed；0 failed；1 ignored**（ignored=verifies_generated_manifest_from_env，需要生产签名链输入）
- 前端语法：app.js / holdings-model.js / research-model.js / view-guard.js 全部通过
- 前端模型测试：holdings-model **25**、research-model **9**、view-guard **7**，共 **41 passed / 0 failed**

Rust 测试明细（新增于本次实施）：holdings_import 14、ocr 15（含真实图片推理）、data cache_tests 6、window_state +2、update +2（helper 断言、版本矩阵）、report +4、signals/store/main 状态测试沿用。

## 5. 测试覆盖与 X9 十三类对照

| X9 要求 | 覆盖情况 |
| --- | --- |
| 1 CSV 引号/金额歧义/编码/异常行 | ✅ holdings_import 单测（含反例 1/2、BOM/UTF-16/GB18030、列数不符） |
| 2 OCR 整数成本/不确定字段/真实图片/失败恢复 | ✅ ocr 单测 + 合成图片真实推理（det+rec 全流程，本机跑通）；失败恢复（坏路径后正常识别）✅ |
| 3 空代码下标/单只隔离/任务级异常 | ✅ compute_signals 重写（逐行返回）；并发单测沿用；任务级异常以 Result 传播（代码级） |
| 4 信号请求乱序/旧失败晚返回 | ✅ view-guard 生产模块重放（A/B 乱序 + 旧失败不清空） |
| 5 导入与其他修改并发 | ⚠️ 机制为串行队列（代码级）；真实双操作并发演练未做 |
| 6 编辑不丢精度/保存失败不丢数据 | ✅ HM 单测（null→NaN）；保存失败保留输入为队列语义（代码级） |
| 7 原生关闭/取消关闭/AI 弹层替换 | ⚠️ 协议实现 + guard 单测；真实 X 按钮/AI 弹层时序未 GUI 演练 |
| 8 缓存失败/损坏候选/写入中断/并发归属 | ✅ cache_tests 6 条（含损坏候选、清当日保留历史）；并发任务归属通过“每次调用返回值”重构消除静态全局 |
| 9 估值未知/股息差正零负 | ✅ research-model + report 单测（正/零/负、无 PE 点位低/高） |
| 10 安装组件/目录迁移/任务状态/错误退出/版本误配 | ⚠️ NSIS 编译验证 + PS 语法/版本矩阵；真实安装矩阵需 Windows Sandbox（未执行） |
| 11 构建失败保留旧包 | ✅ 真实构建三失败阶段实测（§6） |
| 12 更新文件被替换拒绝执行 | ⚠️ 暂存副本哈希校验（代码+解析测试）；真实替换攻击未演练 |
| 13 窗口恢复/大图边界/排序不变量 | ✅ 纯函数单测（负坐标/任务栏/1px；40MP 边界；反例排序） |

## 6. 关键集成验证记录（本机实测）

1. **C4 构建失败保留旧包**（隔离临时 dist：`%TEMP%\shisui-dist-test`，内置假旧包 SHA256=`75156c0b329b01817ab737460ae198e64b19d3fce76486afe119021038a3e274`）：
   - `-FailStage prereq`：`RELEASE_FAILED: …prereq…`，exit 1，SHA_AFTER 与 SHA_BEFORE 一致，目录仅剩旧包。
   - `-FailStage cargo`：真实 `cargo build --release` 1m52s 成功后抛钩子，SHA 不变，无 .building.exe 残留。
   - `-FailStage nsis`：真实 staging（含许可证收集 579 crate）+ 真实 makensis（24.2MB 压缩）成功后抛钩子，SHA 不变，无 .building.exe。
   - 过程中发现并修复缺陷：`-DistDir` 未传给 NSIS 的 payload/OUTFILE 路径 → setup.nsi 增加 `PRODUCT_PAYLOAD_DIR` 参数化。
2. **NSIS 语法**：`setup.nsi` 以桩 payload 编译通过（含 File /r licenses、SectionIn RO、MigrateDailyTask）。
3. **task_migrate.ps1**：PSParser 语法检查通过（PS_PARSE_OK）；运行时 schtasks 矩阵未执行。
4. **OCR 真实图片推理**：`ocr_real_image_inference_recognizes_synthetic_digits` 在本机有模型资源时真实运行（510300 合成点阵数字图 → 检测+识别输出含数字行）。
5. **版本比对矩阵**：真实 PowerShell 运行生成脚本：1.2.8.0/1.2.8 通过；1.2.80.0/1.2.7.0/1.2.8.1/1.2.9 拒绝。

## 7. GUI 验收（UI_REAL，本机真实 WebView2）

环境：`target\release\shisui.exe`（1.2.12），**隔离数据环境**（APPDATA 指向 `%TEMP%\shisui-gui-env\appdata`，合成 8 行持仓：长名称、前导零 013210、负成本 -1.25、零成本、空代码行、零份额行），WebView2 用户数据目录独立（`target\release\wvdata`，每次启动前删除）；窗口客户区 **1280×851**（bounds 639,270,1282,852），标准密度，深/浅两主题截图。

| 记录 | 结果 |
| --- | --- |
| 总览（深色，首屏+底部） | ✅ 阅读主线生效：组合概览（市值/浮盈/覆盖/仓位参考）→ 需要关注的持仓（数据失败 2 行排前 + 强信号）→ 市场快照 → 研判依据 → 口径说明脚注 |
| 持仓页（深色） | ✅ 首屏 ≥5 行；摘要/仓位参考/状态区/搜索/吸顶表头；列右对齐；`导入表格.xls · 数据日期未知`（A7 语义可见）；负成本 -1.250、零成本 "—"、浮盈 "不适用" |
| 详情面板（D4） | ✅ 点击行在右侧打开非模态面板（列表保持可操作），指标/理由/图表/编辑；焦点环可见；**Esc 关闭**并回收焦点 |
| 导入大工作面（D4） | ✅ 1080px 宽 sheet，空态提示正确 |
| 浅色主题 | ✅ 层级与语义一致（数据错误红、减仓绿） |
| 涨跌语义色（F7 修复后） | ✅ +4.05%/+27.78% 红、-58.43%/-3.03% 绿（首次实测发现 layout 层覆盖全局 pos/neg，已用 !important 修复并重截） |
| 隔离与清理 | ✅ 未读取真实持仓/Key/偏好；运行后进程已结束，临时环境保留于 %TEMP%（可删除） |

证据截图（进入 Git）：`evidence/ui-real-01…06.png`（共 6 张，约 0.5MB）。

未覆盖的 GUI 矩阵：980/1920 视口、125%/150% DPI、紧凑密度、纯键盘全流程、长文本/导入真实解析/编辑弹层交互、AI 失败降级演示——记为缺口（§9）。

## 8. 构建产物记录

本 attempt **未生成正式发布安装包**（任务约束：不自动发布）。当前可复现的构建来源与产物：

- build_source_commit：本 attempt 最终提交（见 §2 E 行）；review_head = 同一提交（E 阶段提交后工作区干净，产物由该 HEAD 构建物验证：`target\release\shisui.exe` 在 C4 NSIS 测试中由该源码状态编译，且其前一次成功构建产物参与了真实 makensis 组装）。
- 严格说明：`target\release\shisui.exe` 与 `dist\Shisui\Shisui.exe`（临时 dist 测试）来自 **C4 测试时的源码状态**（含 1.2.12 源码、CSS 修复之前的 app 资源——CSS 修复发生在该构建之后，因此该 exe 内嵌的前端不含 pos/neg 修复；GUI 截图使用的是**修复后重新构建**的 exe）。若需要发布级安装包，请在最终 HEAD 上重跑 `installer/build_release.ps1`，以输出中的 SETUP_SHA256 为准。
- 更新公钥身份：`src-tauri/update_signing_pub.hex` 自 1.2.3 未变；私钥不在仓库、本次未使用。
- 未进入 Git 的本地产物：`%TEMP%\shisui-dist-test`（临时 dist 测试目录）、`%TEMP%\shisui-gui-env`（GUI 隔离数据环境）、`target\` 构建缓存。

## 9. 已知限制、失败尝试与未执行项

1. **安装/升级矩阵未执行**（X2/X3/X5 的 INSTALL_REAL 部分）：需要 Windows Sandbox/VM 里的真实安装器交互（首次安装/静默升级/任务禁用迁移/卸载清理）。本机执行会触碰真实计划任务与安装目录，超出本任务边界。
2. **GUI 矩阵缺口**：仅覆盖 §7 列表；980/1920 视口、高 DPI、紧凑密度、纯键盘、AI 降级演示未跑。
3. **真实替换攻击演练未做**（X6）：暂存副本机制有代码级与解析级验证；按 UPDATE_SIGNING.md 的声明，同用户主动攻击者本就不在威胁模型内。
4. **ONNX Runtime 上游 raw 链接在本机 404**（网络限制）：许可证正文改从 PyPI 官方 wheel（1.32.0）提取，文件头与 ThirdPartyNotices 一并随包；来源已记录。
5. **debug 版 exe 无法创建 WebView2**（0x800700AA/0x8000FFFF，与构建/环境相关）；release 版正常——已按“环境失败，不改判代码”记录，未深挖 debug 环境差异。
6. **AI 通道未真实调用**：遵守“不调用产生费用的真实 AI 服务”，AI 解读仅模板降级路径存在（代码级）。
7. **43 个 crate 的 registry checkout 无 LICENSE 文件**：多为未参与 Windows 构建的跨平台 crate（objc2/ndk 等）；已在 CARGO-DEPENDENCIES.txt 逐条注明并以 crates.io 许可证页为准，未编造副本。
8. **修复后残留**：无。所有测试在最终 HEAD 通过（117 Rust + 41 Node）。

## 10. 审查员复验指引

```powershell
# 1. 全量测试（版本一致性 + clippy + Rust + 前端语法/模型测试）
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/test.ps1 -NodePath "<node.exe 路径>"
# 2. C4 失败保留旧包（隔离 dist，安全可重复）
powershell -NoProfile -ExecutionPolicy Bypass -File installer/build_release.ps1 -DistDir "<空目录>" -FailStage prereq
# 3. NSIS 桩编译 / 真实构建
#    真实构建请用 installer/build_release.ps1（输出 RELEASE_OK + SETUP_SHA256）
# 4. GUI（可选，隔离数据环境）
#    设置 APPDATA=<临时目录> 与 WEBVIEW2_USER_DATA_FOLDER=<临时目录> 后运行 target\release\shisui.exe
```

审查基线 `bf329405` → 最终 HEAD 的全部差异为本次实施内容；未覆盖他人工作（实施期间无其他提交进入）。
