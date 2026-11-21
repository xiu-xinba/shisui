# 拾穗 v1.2.29 · attempt-10 整改与本地交付

- 验收基线：`042a429f28b1c87186b9423585b20dc630fe27fc`（1.2.28）
- 上一轮构建：`912cd18e3b47e7f01aad33f559c23205b736ef4f`
- 本轮起点 HEAD：`042a429`；工作区干净；attempt-09 报告、旧包、正负例目录保留。
- 最终构建提交：`7bbd0d9895e27f9c3e767d9b037ede6fd351ec72`（1.2.29）
- 最终验收提交：本报告所在提交。
- 边界：未推送、未正式发布、未创建远程标签、未读取生产私钥、未写正式更新目录；真实安装/升级/卸载/任务写入未在本机执行。

## 一、版本与构建

- 版本同步：`Cargo.toml`、`Cargo.lock` 的 `shisui` 条目、`tauri.conf.json`、`setup.nsi` fallback/4-part 均为 1.2.29 / 1.2.29.0；`check_versions.ps1` 通过。
- 最终安装包：`target/release dist 1229-attempt-10-final2/Shisui-Setup-1.2.29.exe`
- 大小：**24,464,419** 字节
- FileVersion：**1.2.29**
- SHA256：**38d5a09145cda82aaa29795d35ac06832ebaccd0f8036b8eded155b82be88a05**
- 内嵌主程序 SHA256：**279839a8800eb794efc6ebf8979fdbb4dec46ef506274e43c4409cf3f445a060**
- 构建清单：`build-manifest-1.2.29.json`（commit=`7bbd0d9`，source_clean=true，archive_check=OK）
- 隔离正向发布目录：`target/test-tmp/updates-1229-final2`（latest 1.2.29、包 24,464,419 字节、SHA256 一致、Ed25519 签名 64 字节/128 个十六进制字符）

## 二、C2.1 安装归属与 1.2.16 兼容

**反例（基线）**：`check_install_conflict.ps1` 仅凭 `.shisui-owned` 或 `LegacyOwned` 即允许 `assets/licenses` 清单外文件；真实 1.2.16 有标记、无两份清单，被现代清单分支拒绝；旧拾穗目录同名 `CangMou.exe` 可被误判为旧品牌。

**修复**：
- `installer/setup.nsi` 不再以注册路径/标记整目录放行，统一调用生产助手 `check_install_conflict.ps1`；新增 `legacy_1216_files.txt`（933 个实际归档文件）作为 1.2.16 归属清单。
- 1.2.16 可信条件：`.shisui-owned` + `Shisui.exe` FileVersion `1.2.16` + SHA256 `3e1f0184…`；只允许该版本归档清单内文件，未知用户文件（含 `CangMou.exe`）拒绝且保留。
- 现代安装：以 `.shisui-files/.shisui-dirs` 逐路径授权；缺一份、损坏、非法路径、目标为目录均在修改前退出。
- `LegacyDir` 仅在存在 `CangMou.exe` 且无 `.shisui-owned`、无 `Shisui.exe` 时认定，避免旧拾穗目录中的同名 `CangMou.exe` 触发旧品牌清理；`assets/licenses` 不再按前缀整目录放行。
- 旧品牌清理仍只删除确认的 `CangMou.exe`/快捷方式/注册项/任务；用户文件保留。

**实测**：`installer/conflict_selftest.ps1` 输出 `C2_CONFLICT_SELFTEST_OK`，覆盖：
1. 实际 1.2.16 二进制 + 标记 + 归档清单 → 允许原位升级；放入清单外 `CangMou.exe` → 拒绝且哈希不变。
2. 只有标记、伪装 1.2.16 的未知目录 → 拒绝。
3. 现代注册目录 + `LegacyOwned=1` + `assets` 清单外文件 → 拒绝且哈希不变。
4. 普通用户文件、陈旧注册路径、单一标记、损坏清单、目录占用 → 拒绝且首项保留。
5. 正常现代原位/跨目录清单内文件 → 允许。

**证据级别**：STATIC + UNIT（生产助手、生产接线）。**INSTALL_REAL = NOT_RUN**：无 Windows Sandbox/VM，未做真实 1.2.16 安装、真实跨目录/原位升级和真实卸载。

## 三、C2.2 迁移提交与失败恢复

**反例（基线）**：载荷写入错误被 `ClearErrors` 清空；任务失败时 `-Undo` 退出码仅打印，提示仍称恢复；中途退出留下无归属载荷，原址重试被预检拒绝。

**修复**：
- `setup.nsi` 在写载荷前创建 `.shisui-pending`（含版本）；载荷写入后 `IfErrors install_payload_failed`，在 `ClearErrors` 前检查。新卸载入口失败 exit 3、退役失败 exit 2、任务迁移失败 exit 4。
- 预检助手识别 `.shisui-pending` + 当前 `payload-files.txt`，只允许当前载荷清单内路径重试；未知用户文件仍拒绝。成功结束删除 pending；失败保留 pending 供原址重试。
- 顺序改为：写载荷/新卸载入口 → 退役 → 任务迁移 → 写快捷方式/注册项。退役失败时任务未迁移，旧状态保留；任务失败时调用 `retire_old_uninstaller.ps1 -Undo` 恢复旧卸载入口，并检查撤销返回码。
- 正常迁移保留任务启用/禁用、触发器与自定义参数（`task_migrate.ps1` 原有逻辑）。

**实测**：
- `C2_RETIRE_SELFTEST_OK`：实际 1.2.16 包 `004d9b8ed5d34a425b04436ee76373d6659aa9242887adf96bee05e5bcd7493f`；成功退役、同目录 exit 11、空前代 exit 10、目标名被占用 exit 2 且旧入口/状态哈希不变；`-Undo` 恢复旧入口。
- `C2_CONFLICT_SELFTEST_OK`：pending 载荷清单允许重试、未知用户文件仍拒绝。
- NSIS 编译通过；静态断言退役发生在任务迁移之前、任务迁移发生在写快捷方式/注册项之前。
- **INSTALL_REAL = NOT_RUN**：未在真实安装器注入载荷写入失败、新卸载入口失败、退役失败、任务失败/撤销失败；未执行“失败→修复→原址重试→成功”的真实安装链。上述均为助手/静态/合成证据，不能替代安装矩阵。

## 四、B3.2 桌面可见报价与日报统一

**反例（基线）**：`get_portfolio_review`/日报已用 `holding_quotes`，但持仓行、排序、详情、总览仍用 `tech.metrics.last_close`，同屏两套价格。

**修复**：
- `main.rs` 的 `SignalView` 增加 `quote: Option<QuotePoint>`，由 `holding_quotes` 逐代码填充（价格/日期/来源/错误）。
- `app.js` 的 `holdingsItems` 携带 quote；行现价、浮盈、价格/浮盈排序、详情现价均只读 quote；详情同时显示报价日期/来源与技术观察日期。技术指标仍用 250 日序列。
- `research-model.js` 的 `portfolioStats` 只以 `v.quote.price` 计市值/覆盖，不再用技术尾价。
- 日报 `report.rs` 只读共享报价，明细现价/浮盈不再从技术序列兜底；`quote_date/quote_source` 在“报价来源”实际展示。

**实测**：
- Rust `report_table_uses_shared_quote_and_never_tech_fallback`：510300/100 份/成本 3 元、共享价 5 元 → 日报 `5.000 | 3.000 | 100 | +66.7%`；技术尾价 4 元被共享价覆盖；移除共享报价后现价/浮盈为 `—`，不出现 `+33.3%`。
- `shared_quote_drives_market_value_500`：桌面组合入口 5 元×100 份 → 500 元。
- Node：`portfolioStats never uses technical last_close as price`；技术价 5 元、共享价 null → 市值 0、缺价 1。
- UI_REAL（1280×820，DPR 1）：5 行现价 4.018/4.191/2.230/7.282/1.026，均来自 `quote.date=2026-11-20 / 新浪K线（1 日）`；将 510300 共享价置 5、技术尾价置 4，159919 共享价置 4、技术尾价置 5，价格升序实际行序 159919(4.000) 在 510300(5.000) 前，证明排序用共享价；详情显示“现价 5.000”“报价截至 2026-11-20 · 新浪K线（1 日）”，技术观察日期单列。
- **双入口 5/4 元真实缓存夹具 = NOT_RUN**：未构造桌面/日报两个生产入口的短/长缓存传输；上述为渲染/组合入口/UI 合成状态证据。

## 五、B1 文件数据日期

**修复**：`holdings_import.rs` 只解析紧邻标签的前 8/10 个字符；8 位日期后接数字拒绝；ISO 短横线形状但长度/日历非法直接未知；`T`/空格后只接受完整时间戳。

**实测**（Rust）：`2026-1-1中`、`2026-11-中`、`202611180`、`2026-11-18Tgarbage`、`2026-02-31`、`99999999，首次买入…`、`未披露，首次买入…` → 未知；`20261118导出`、`截至2026-11-18中`、`2026-11-18 12:30:00` → 2026-11-18；正常持仓行仍可解析。证据级别：UNIT。

## 六、A5 / B2 数据口径

**A5**：
- `bond_display` 使用评估日、`YIELD_MAX`、同日去重；2.50/2.50000000001 视为重复（1e-9 容差），2.50/3.50 冲突；最新 51%、未来日期、null 均不可当期，不回退较早值。
- `spread_assess` 同日近似重复去重、冲突返回 `SPREAD_DATE_CONFLICT`；历史参考仍带日期。
- 实测：`bond_display_rejects_future_out_of_range_duplicate_and_conflict`、`bond_latest_null_keeps_candidate_and_history_reference`、`bond_same_day_conflict_is_unavailable_order_independent` 通过。

**B2**：
- `normalize_date` 校验日历：`2026-02-31`、`99999999` 返回空；来源状态 `NO_VALID_DATE`；`app.js` 将 `NO_VALID_DATE` 显示为“源可用，日期未知”，不归为失败；结构分化两腿/长期估值失败分别列示。
- 实测：日期单测；来源分项为 STATIC；**真实一侧失败/回退注入 = NOT_RUN**。

## 七、总览加载与 A2

**总览**：
- `renderOverview` 在 `holdingsLoadState==="error"` 时显示错误、说明和“重新读取持仓”；加载中显示“正在读取持仓…”，成功空表显示空态。
- UI_REAL：将隔离 `holdings.json` 替换为目录 → 总览显示读取错误和重试；恢复后点击重试 → `state=ready`、5 行。attempt-09 的 `save_holdings` 增量为 0 证据仍适用（队列 canSave）。
- **首次读取挂起期间点击添加的完整 UI 注入 = NOT_RUN/UI_MOCK**。

**A2**：
- 动态“重新选择截图”在提交冻结时 disabled + 事件守卫；图片/文件选择器成功、取消、异常均校验代次；保存挂起时重选入口不启动新 IPC。
- 实测：代码/静态；原生对话框早/晚返回、取消、异常未自动化，**UI_MOCK/NOT_RUN**；普通 OCR 预览/核对回归沿用 attempt-09（最终包未改 OCR 路径）。

## 八、C3 发布目标类型

**修复**：`publish_update.ps1` 在复制前拒绝安装包最终路径为目录；切换 latest 前核对最终文件为普通文件、大小与 SHA256；保留 `File.Replace` 原子切换、互斥、同版本不可变。

**实测（Windows PowerShell 5.1，隔离目录）**：
- 1.2.28→1.2.29 后继发布 exit 0，latest 从 `0d371284…` 变为 `38d5a091…`（最终构建），签名 128 十六进制字符。
- 同包重发 exit 0，进入已有清单替换分支。
- 同版本不同哈希拒绝；安装包最终路径为目录拒绝；latest 为目录拒绝；真实锁定 latest 替换失败后旧清单保留、包 SHA256 相符。
- 正向目录 `updates-1229-final2` 未用于负例；早期 `updates-1229-positive` 保留为前一次构建试发。
- **正式更新目录/生产签名 = NOT_RUN**（边界）。

## 九、统一验证

| 项 | 结果 |
| --- | --- |
| `scripts/test.ps1` | TEST_OK |
| 版本一致性 | 1.2.29 / 1.2.29.0 通过 |
| Clippy | 通过（`-D warnings`） |
| Rust | **187 passed, 0 failed, 1 ignored** |
| Node | **58 passed, 0 failed**（holdings 36 / research 14 / view-guard 8） |
| 安装器自检 | C2_SELFTEST_OK、C2_MANIFEST_SELFTEST_OK、C2_CONFLICT_SELFTEST_OK、C2_RETIRE_SELFTEST_OK、RELEASE_CHAIN_SELFTEST_OK、PATH_GUARD_OK |
| 归档 | ARCHIVE_CHECK=OK；末项 THIRD_PARTY_NOTICES.md|licenses；NO_TRAILING_NEWLINE；601 许可证 |
| 依赖资产 | ECharts 5.5.1 / zrender 5.6.0；d3、plist LICENCE、zopfli COPYING 正文可查 |
| 发布 | 后继、同包、异哈希、包目标目录、latest 目录、锁定/切换失败均实测 |

## 十、证据索引

- `evidence/ui-real-holdings-1280x820-dark.png`：五行首屏、共享报价现价。
- `evidence/ui-real-detail-quote-1280x820-dark.png`：详情共享现价 5.000、报价日期/来源、技术日期分列。
- `evidence/ui-real-quote-sort-1280x820-dark.png`：共享价与技术尾价反向时的实际行序。
- `evidence/ui-real-overview-load-failure-1280x820-dark.png`：总览读取失败与重试。
- 发布负例：`target/test-tmp/updates-1229-pkgdir`、`updates-1229-latestdir`、`updates-1229-hashneg`。
- 构建入口回滚：`target/test-tmp/fail-restore-1225`（上一轮）与本轮发布自检。

## 十一、NOT_RUN / 未关闭

1. **INSTALL_REAL**：真实 1.2.16→1.2.29 跨目录/原位/静默升级、真实卸载、冲突目录拒绝、载荷/新卸载入口/退役/任务失败及撤销失败、失败后原址重试——无 Windows Sandbox/VM，全部 NOT_RUN。1.2.16 只完成可信二进制/归档清单的生产助手模拟。
2. **B3.2 双入口 5/4 元真实缓存夹具**：未执行；当前为渲染、组合入口、UI 合成状态证据。
3. **B2 真实供应商一侧失败/回退**：NOT_RUN。
4. **A2 原生选择器竞态/保存挂起重选**：NOT_RUN/UI_MOCK。
5. **总览首次读取挂起 UI 注入**：NOT_RUN；失败/重试为 UI_REAL。
6. **系统 125%/150% DPI**：无系统 DPI 环境；仅有 WebView2 强制缩放历史证据。
7. 真实 AI、生产签名、正式更新目录：按边界未执行。

## 十二、结论

本轮已关闭：1.2.16 可信原位升级、逐路径归属与清单外文件保护、pending 原址重试、载荷/退役/任务提交门与撤销、桌面可见报价统一、B1 日期、A5 近似去重、B2 日期状态、C3 包目标类型。

真实安装矩阵与部分双入口/注入用例仍缺失，状态为：

**IMPLEMENTED_WITH_VALIDATION_GAPS**

不声称 READY_FOR_INDEPENDENT_REVIEW；等待隔离 VM 补齐实机矩阵后复验。
