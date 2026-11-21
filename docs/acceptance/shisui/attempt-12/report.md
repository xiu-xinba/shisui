# 拾穗 v1.2.31 · attempt-12 整改与本地候选

- 起点：`7b9e13e6854dbf265ee9bb1b5263f224c6db4342`
- 最终构建提交：`5632dd8cb97d5fb391369689f4a2dc4cdceddc4f`（1.2.31）
- 最终验收提交：本报告所在提交。
- 工作区：干净（报告/证据提交前）。
- 边界：未推送、未创建远程标签、未读取生产私钥、未写正式更新目录；1.2.31 未在宿主机执行覆盖安装。

## 一、最终候选

- 安装包：`target/release dist 1231-attempt-12-final2/Shisui-Setup-1.2.31.exe`
- 大小：**24,483,293** 字节
- FileVersion：**1.2.31**
- SHA256：**f74f5f867ab87196deef458ccffcd5ac1beb1ce4765890aac48ea568c46be447**
- 内嵌主程序 SHA256：**5651c118f5368b92756d02a27924d696694ec91b24b5263f78b2249057186a90**
- 构建清单：`build-manifest-1.2.31.json`（commit=`5632dd8`，source_clean=true，archive_check=OK）
- 隔离正向发布：`target/test-tmp/updates-1231-final2`（latest 1.2.31、包 24,483,293 字节、SHA256 一致、Ed25519 签名 64 字节/128 十六进制字符）

## 二、P0 · 现代原位升级误删 CangMou.exe

**基线反例**：`CheckInstallDirConflict` 在 `PreviousShisuiDir == INSTDIR` 时把 `LegacyOwned` 设为 1；助手对 `LegacyOwned=1` 放行 `CangMou.exe`，安装末尾 `Delete "$INSTDIR\CangMou.exe"` 直接删除现代目录中的用户同名文件。旧自检只传 `LegacyOwned=0`，漏掉生产分支。

**修复**：
- `setup.nsi` 不再用 `PreviousShisuiDir==INSTDIR` 授予旧品牌权限；`LegacyOwned` 只来自 `LegacyDir==INSTDIR` 的实际旧品牌目录。
- `check_install_conflict.ps1` 增加防御：`LegacyOwned=1` 只有在无现代标记、无两份收据、且非可信前代时才生效；现代目录即使被错误传 1 也不放行 `CangMou.exe`。
- 旧品牌清理整体放在提交成功之后，并用 `${If} $LegacyDir == "$INSTDIR"` 守卫 `Delete "$INSTDIR\CangMou.exe"`；跨目录旧品牌只走独立分支。
- 预检按实际文件/目录目标检查类型和归属；计划中的 `Uninstall.exe`、两份收据、pending、载荷目标被目录/文件占用均拒绝。
- 现代目录中由 1.2.15/1.2.16 升级遗留的已知旧产品文件（旧 OCR 模型、旧许可证副本等）按两份可信旧清单允许存在，不删除、不覆盖；用户新增路径仍冲突。实际 `E:\Shisui` 1.2.30 的旧 `ch_ppocr_mobile_v2.0_cls_infer.onnx` 和旧许可证副本因此通过预检。

**回归**：`conflict_selftest.ps1` 输出 `C2_CONFLICT_SELFTEST_OK`：
- 现代完整收据 + 清单外 `CangMou.exe`，生产旧参数 `LegacyOwned=1` 仍返回 2；冲突前后哈希不变。
- 现代跨目录、陈旧注册路径、缺少旧品牌注册项、可信 1.2.15/1.2.16 正例均通过。
- 实际 `E:\Shisui` 1.2.30 现代目录预检（当前载荷清单）返回 OK；**1.2.31 真实原位覆盖 = NOT_RUN**（本轮未授权宿主机安装，且无 VM）。

## 三、P1 · 旧版原址恢复、提交与卸载

### pending 身份与阶段

- `write_pending.ps1` 首次 `pre_payload` 从实际前代目录取版本/哈希；重试和后续阶段保留首次 `previous_exe_sha256/previous_version/previous_dir`，不再被目标目录新主程序覆盖。
- 记录 `version/target/previous_dir/previous_exe_sha256/previous_version/stage`；版本完整匹配、目标绝对路径匹配；未知用户文件仍拒绝。
- 阶段 `pre_payload → payload_done → retired → task_done`；新增阶段记录失败 exit 7、提交核验失败 exit 8。
- 提交核验：桌面/开始菜单快捷方式、注册表 `DisplayVersion`、`.shisui-owned` 必须实际落地；失败不进入旧品牌清理。
- 退役后阶段记录失败不再误报为“新卸载入口写入失败”；保留 pending 和恢复件说明。

**回归**：`conflict_selftest.ps1` 验证重试后 pending 仍保留旧哈希、跨目录 pending 记录实际前代目录；`setup_flow_selftest.ps1` 输出 `SETUP_FLOW_SELFTEST_OK`，静态断言 P0 守卫、exit 7/8、阶段更新和旧品牌清理顺序。**真实 1.2.16/1.2.15 中断→修复→重试 = NOT_RUN**。

### 安装提交与任务撤销

- 退役失败 exit 2；任务迁移失败且撤销失败 exit 6；撤销成功 exit 4；阶段记录失败 exit 7；提交核验失败 exit 8；载荷 exit 5；新卸载入口 exit 3。
- `-Undo` 结果与旧入口实际状态一起检查；恢复件位置写入提示。
- `retire_old_selftest.ps1` 输出 `C2_RETIRE_SELFTEST_OK`。**真实任务 XML/撤销失败 = NOT_RUN**。

### 现代卸载完整收据

- `setup.nsi` 在只有 `.shisui-dirs`、只有文件清单、标记存在但两份收据均缺失、非法目标类型时停止，不落入旧版删除分支。
- `uninstall_manifest.ps1` 的 `DirsManifest` 改为必填，缺失/目录/非法路径即拒绝。
- `uninstall_manifest_selftest.ps1` 输出 `C2_MANIFEST_SELFTEST_OK`，含静态断言。**真实卸载 = NOT_RUN**。

## 四、P1 · 冷缓存并发

**基线反例**：single-flight 查找与插入分两次加锁，两个冷缓存调用可同时查到空表并各自抓取；一方 5 元、一方 4 元，100 份同屏 500/400。

**修复**：
- `quote_points_with` 在同一次加锁内完成同键查找或登记；等待者复用首个结果；成功/失败/panic 都发布并通知；发布后才退出票据，且只删除自己登记的记录（`Arc::ptr_eq`），避免过期抓取方清除新请求。
- 测试 `quote_single_flight_atomic_find_or_insert_race` 两个线程同时进入，首次抓取 5 元、第二次若发生则 4 元；修复后抓取次数 1，两端均 5 元。既有等待者、失败恢复、热缓存 5/4、缺价测试保留。

**证据级别**：UNIT。**桌面 IPC/日报两个生产命令的合成传输 = NOT_RUN**；当前没有真实进程级 5/4 回放。

## 五、P2 定点回归

- **A2**：清空导入时递增 `ocrRunSeq`、清除 busy/恢复按钮，作废已启动的选择/解析/OCR；迟到成功/失败不回填。当前选择器异常保留草稿的回归保留。原生选择器自动化 = NOT_RUN。
- **A5**：`valuation.rs` 已有最新共同日冲突、历史有效日期错开、双行序和 `SPREAD_DATE_CONFLICT` 测试；本轮未改其规则。
- **B2**：`normalize_date` 只保留可解析的供应商日期；`not-a-date` 返回空，`2026/11/11` 归一为 `2026-11-11`；桌面/日报 `NO_VALID_DATE` 语义保持。
- **C3**：以隔离的 1.2.30 健康 latest/包为起点，新版本包目标为目录时生产发布拒绝；旧 latest 仍 1.2.30、旧包 SHA256 `76ebfacf…` 不变、签名 128 字符。正向 `updates-1231-final2` 发布成功。
- **截图**：`evidence/ui-real-detail-quote-1280x820-dark.png` 同时含现价 4.018、报价日期 2026-11-20 和来源“新浪K线（1 日）”；1280×820、DPR 1。

## 六、统一验证

| 项 | 结果 |
| --- | --- |
| `scripts/test.ps1` | TEST_OK |
| 版本一致性 | 1.2.31 / 1.2.31.0 通过 |
| Clippy | 通过（`-D warnings`） |
| Rust | **189 passed, 0 failed, 1 ignored** |
| Node | **58 passed, 0 failed**（holdings 36 / research 14 / view-guard 8） |
| 安装器自检 | C2_SELFTEST_OK、C2_MANIFEST_SELFTEST_OK、C2_CONFLICT_SELFTEST_OK、C2_RETIRE_SELFTEST_OK、SETUP_FLOW_SELFTEST_OK、RELEASE_CHAIN_SELFTEST_OK、PATH_GUARD_OK |
| 归档 | ARCHIVE_CHECK=OK；NO_TRAILING_NEWLINE；601 许可证；ECharts 5.5.1 / zrender 5.6.0 |

## 七、历史与实机证据

- 历史已完成：1.2.15→1.2.30 **静默安装器** `/S` exit 0，持仓哈希一致；保留 attempt-11 证据。
- 历史失败：1.2.15 的 App 内一键更新因旧助手 `Get-FileHash` 不可用失败；源码已改 .NET SHA-256，需 1.2.31 之后的新版本验证完整助手链。
- 本轮 **1.2.30→1.2.31 原位覆盖、干净新装、1.2.15/1.2.16 升级、含空格跨目录、真实卸载、任务 XML、完整 App 内更新链 = NOT_RUN**：无 Windows Sandbox/VM，且本轮未获宿主机安装授权。

## 八、结论

P0 现代原位升级误删已由代码、生产参数自检和静态守卫关闭；pending 身份、阶段/提交失败码、完整收据卸载、冷缓存原子 single-flight、B2 日期与 A2 清空竞态已完成可执行回归。真实安装矩阵仍缺。

**状态：IMPLEMENTED_WITH_VALIDATION_GAPS**；本机升级门槛 **PENDING**。不声称 READY_FOR_INDEPENDENT_REVIEW。
