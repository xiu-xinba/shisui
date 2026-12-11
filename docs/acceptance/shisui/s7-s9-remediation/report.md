# S7–S9 与复检修复验收记录 — 拾穗

- Date: 2026-12-11
- Branch: `main`（发布提交 `75e6988`；验收记录随后提交）
- Base: `683d0cd`（evidence-ledger UI Batch 1–3 合并）
- Scope: `docs/PLAN.md` §11.2 剩余 P1（P1-01/02/05/06/07/09）与 2026-12-11 只读审查复检确认的问题。UI 语义未改动。
- Runtime: Rust 单测 `cargo test --offline`；前端 `node --test`（Node 不在 PATH，用 `C:\Users\31948\.dsh\tools\node-shim\node.cmd`）；发布产物用 `scripts/smoke_release.ps1` 对 release 二进制实跑。

## 1. 提交范围

`683d0cd..9edf5e9` 共 25 个提交：

| 范围 | 提交 |
| --- | --- |
| 计划 | `bf30ec6` |
| S7a 软件 | `dd14278`（serve 数据目录单实例锁）、`c2e0727`（`pick_image` 引用保留） |
| S7b 网页 | `12ee09b`（`navigator.locks` 串行化 + `pick_image` 传当前路径） |
| S8 软件 | `3c7d77d`（P1-05）、`cafa9bf`（P1-06） |
| S9 软件 | `97e4164`（P1-07 + P1-09） |
| 复检修复 | `18fd6ed`、`0bb786e`、`dac34a3`、`cdda0b3`、`d43cc84`、`334ce43` |
| 复检修复（第二批） | `30742b0`、`b4a695c`、`c8f1e56`、`e6658f9`、`0e0caea`、`1bb2614`、`188ce7f`、`65f8717`、`3f5be84`、`301d4fc`、`2566b66` |
| 版本 | `9edf5e9`（`version.4th` 7→8 + CHANGELOG） |

## 2. 测试套件

命令：

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/test.ps1
```

结果：exit 0，`TEST_OK`。

| 项 | 基线 `683d0cd` | 当前 `9edf5e9` | 增量 |
| --- | --- | --- | --- |
| Rust 单测 | 419 passed / 1 ignored | **447 passed / 1 ignored** | +28 |
| Node 测试 | 125 | **132** | +7 |
| 前端语法检查 | 11 个文件 | 11 个文件 | — |
| clippy `--all-targets -- -D warnings` | 清零 | 清零 | — |
| 安装器自检（7 个） | 全通过 | 全通过 | — |

新增 Rust 测试（28）：

- `store::serve_lock_tests`：`second_holder_on_the_same_dir_is_rejected`、`distinct_dirs_can_be_locked_at_the_same_time`、`lock_name_is_stable_for_the_same_dir_and_differs_across_dirs`
- `serve::tests`：`serve_refuses_a_data_dir_locked_by_another_instance`、`unchecked_save_holdings_is_rejected_by_serve`、`every_response_carries_csp_and_frame_ancestors`、`connections_beyond_the_cap_are_closed`、`idle_connection_is_closed_after_the_header_timeout`
- `ocr_preview_tests`：`keep_reference_survives_newer_batches`、`keep_reference_outside_preview_dir_is_ignored`
- `data::tests`：`kline_chain_truncates_rows_after_target_and_is_not_lagging`、`short_primary_does_not_block_longer_fallback`、`history_gets_target_but_quote_snapshot_does_not`、`validated_cache_refetches_when_cached_value_is_rejected`、`rejected_cache_within_retry_window_is_served_stale_without_refetch`、`pack_bond_requires_the_conflict_check_marker`、`trading_date_semantics_are_fixed_to_beijing_time`、`cache_prune_drops_files_older_than_the_retention_window`、`target_day_skips_weekends_when_the_calendar_does_not_cover_the_year`
- `compass::analysis::real_data::tests`：`erp_requires_a_recent_common_date`、`out_of_range_pe_and_dividend_are_rejected`、`assessment_uses_independent_eval_cutoff_and_blocks_incomplete_history`、`complete_history_has_no_incomplete_blocker`
- `signals::tests`：`tech_view_states_the_unadjusted_price_basis`
- `update::tests`：`helper_write_is_exclusive_and_refuses_non_regular_targets`
- `ai_endpoint::tests`：`rejects_v4_compatible_and_nat64_embedded_addresses`
- `ocr::tests`：`decode_bounded_rejects_oversized_dimensions_before_decoding`、`decode_bounded_decodes_a_small_image`

新增 Node 测试（7）：`holdings-model` 4（`navigator.locks` 串行化、无锁回退、`recompute` 契约两条）、`view-guard` 2（`safeHref`/`safeImageSrc`）、`research-model` 1（blocker 标签）。

## 3. 逐项验证状态

| ID | 修复 | 代码 | 反例测试 | 真实入口 |
| --- | --- | --- | --- | --- |
| P1-01 | serve 数据目录单实例锁 + serve 拒绝未受检 `save_holdings` + 演示端 `navigator.locks` + 跨渲染进程存储屏障 | ✅ | ✅ | serve 部分**已实测通过**；演示端 **`file://` 与静态 HTTP 各 5/5（第 8 节）** |
| P1-02 | `pick_image` 引用保留契约（软件）+ 传当前路径（网页） | ✅ | ✅ | **NOT_RUN** |
| P1-05 | 缓存命中按目标日校验并重抓（带重试窗口）；ETF 也套目标日；短序列不挡更长备源；盘中行截断 | ✅ | ✅ | **NOT_RUN** |
| P1-06 | manifest 记录冲突检测标记，未标记旧包国债整段不可用 | ✅ | ✅ | **NOT_RUN** |
| P1-07 | ERP 共同日须在评估日 7 日内；PE/股息/国债按 `PE_MAX`/`YIELD_MAX` 拒绝 | ✅ | ✅ | **NOT_RUN** |
| P1-09 | 评估截止独立于供应商末行；历史未覆盖进入 blocker | ✅ | ✅ | **NOT_RUN** |

复检修复（均已代码 + 反例测试，真实入口除注明外 NOT_RUN）：

| 项 | 提交 | 真实入口 |
| --- | --- | --- |
| CI 冲突自检去机器绑定 | `dac34a3` | ✅ 实跑：缺夹具 exit 0 + 三条 SKIP；有夹具全用例 `C2_CONFLICT_SELFTEST_OK` |
| serve CSP / `X-Frame-Options` | `18fd6ed` | NOT_RUN |
| serve 连接上限 / 请求头超时 / accept 不阻塞 | `b4a695c` | NOT_RUN |
| SSRF IPv4 兼容与 NAT64 | `c8f1e56` | NOT_RUN |
| 更新助手独占创建 | `e6658f9` | NOT_RUN |
| OCR 尺寸检查 TOCTOU | `0e0caea` | NOT_RUN |
| 交易日语义固定 UTC+8 | `1bb2614` + `2566b66` | NOT_RUN（非 UTC+8 机器上的行为） |
| 行情缓存 30 天清理 | `188ce7f` | NOT_RUN |
| 提交队列 `recompute` 契约 | `0bb786e` | NOT_RUN |
| 前端 URL 白名单 / 转义 | `0bb786e` | NOT_RUN |
| `normHolding` 不伪造 0 | `65f8717` | NOT_RUN |
| 技术观察价格口径标注 | `cdda0b3` | NOT_RUN |
| 日历未覆盖年份排除周末 | `3f5be84` | NOT_RUN |
| 卸载项四段 `DisplayVersion` | `d43cc84` | NOT_RUN（未真装） |
| 罗盘 blocker 中文标签 | `301d4fc` | NOT_RUN |

## 4. 发布产物验证（1.4.0.8）

> 2026-12-11 修复跨标签页丢写入后按 `75e6988` 重建；下表为 attempt-02。
> attempt-01（`9edf5e9`）的旧包不再作为发布候选。

| 项 | 结果 |
| --- | --- |
| `RELEASE_OK` | ✅ |
| 安装包 | `Shisui-Setup-1.4.0.8.exe`，25,500,790 B |
| SHA-256 | `2c9d5737fee027168a15cd7279f9e8122c65bc447715bc7d2a2d393967c69120` |
| `build_source_commit` | `75e6988c44328e1f8efa001305524abc6fb33912`，`source_clean=true` |
| target / payload exe SHA-256 | 一致 `c312e2d785ef12f621635c208c94dafdc031b44074f65f07c14aa6b6c7b6046f` |
| `archive_check` | `OK` |
| release smoke（对构建出的二进制） | `VERSION_INFO_OK 1.4.0.8`、`SERVE_NO_DATA_DIR_REJECTED`、`SERVE_REAL_APPDATA_REJECTED`、`COMPASS_NOT_RUN/INVALID/VALID_OK`、`SMOKE_OK` |
| 发布 | `latest.json` version 1.4.0.8、SHA/size 一致、签名 128 hex、`build_source_commit=75e6988`；push main（四段无 tag；发布产物绑定 `75e6988`） |

## 5. NOT_RUN

- 真实 `--serve` 进程：双实例同 `--data-dir` 争锁、连接上限、请求头超时、CSP 实际响应、拒绝未受检保存
- 真实 OCR：连续失败批次下当前批次原图是否保留
- 盘前/盘中缓存命中后的重抓与重试窗口
- 旧 Pack（无冲突检测标记）的实际加载与国债降级
- 罗盘对真实数据的 ERP 时效与评估截止
- 真实 NSIS 安装/升级链（项目自列为发布前门禁）
- 桌面 GUI / WebView2、真实文件导入、真实计划任务、真实报告生成
- 非 UTC+8 机器上的日期语义
- 1.4.0.8 的安装版/桌面壳冒烟

## 7. 真实入口验证发现的缺陷：演示端跨标签页保存会丢写入（已修复）

**状态：已定位并修复（`4ac306b`）。第 7 节保留失败阶段的记录，根因与复测见第 8 节。**

验证方式：`src/` 以普通静态 HTTP 提供（无 serve token → `runtime=demo`），用 Edge headless
（`--headless=new` + CDP）开两个标签页。先清空 `localStorage` 让适配器重新播种，
读取同一 revision 后并发调用 `ShisuiWebAdapter.invoke("save_holdings_checked", ...)`，
两个载荷各带唯一名称，确保初始 revision 与两者都不同（否则 CAS 可能合法通过）。

结果：**10 次运行全部失败**——两个保存都返回成功，最终存储只保留其中一个标签页的数据，
另一个标签页的写入丢失。这正是 P1-01 的症状。

已排除的因素（均实测通过）：

- 两个标签页同源、共享 `localStorage`、共享锁管理器（tab2 的 `navigator.locks.query()` 能看到 tab1 持有的锁）。
- Web Locks 本身可靠：600ms 与 3ms 两个对照探针严格串行；**不经过应用**直接用
  `navigator.locks.request` + `localStorage` 做「读-改-写」，两个标签页的写入都完整保留
  （最终值 `|T2|T1`），说明平台组合没有问题。
- 应用的回调形态（返回 Promise 的非 async 箭头函数）同样可靠。
- 应用确实走了锁路径：打桩记录到两个标签页都调用了
  `navigator.locks.request('shisui.web.holdings', cb)`。
- 跨标签页 `localStorage` 读不陈旧：标签页 1 写入后，标签页 2 隔 3ms 读取即拿到新值，
  `storage` 事件也正常送达。
- 打桩（给 `navigator.locks.request` 加包装）后 5 轮全部正确且临界区明显串行；
  不打桩则失败。**打桩本身改变了时序**，因此不能作为「应用正确」的证据。

未定位：应用的保存路径与上述可靠的原始组合之间仍有未找出的差异。

**未做**：当时没有保留推测性修复（曾按「读缓存陈旧」假设加过锁内让出事件循环的读取，
实测无效且已撤回）。后续定位结果见第 8 节。

**影响范围**：仅演示运行时（普通 http / `file://` 网页预览）。桌面端与 `--serve`
走的是后端 `save_holdings_checked`（内容 revision + 文件级 CAS），不受影响。

## 8. 2026-12-11 追加：跨标签页丢写入的根因与修复（`4ac306b`）

**状态：已修复，真实双标签页复测通过（`file://` 与普通静态 HTTP 各 5/5 轮）。**

### 8.1 根因

Web Locks 已经把两个标签页的保存回调串行化；但锁只保证**访问顺序**，不保证另一个
渲染进程的 `localStorage.setItem` 已经同步到本进程的存储缓存。第一个标签页在临界区内
写入并释放锁后，第二个标签页的回调可能在同一毫秒内开始，`localStorage.getItem`
仍返回写入前的旧值；于是它用旧 revision 通过 CAS，再次覆盖第一个标签页的写入。

这与失败阶段的全部现象一致：

- 打桩记录显示两个回调几乎同时开始，且都读到了同一份旧种子；
- 不经过应用的 Web Locks + `localStorage` 对照探针严格串行；
- 两个标签页对同一 revision 并发保存时，两个都返回成功，最终只剩一个载荷；
- 在锁内先让出 10ms 再读，5/5 轮恢复为「一成一冲突、最终只保留一份数据」。

### 8.2 修复

`src/web-adapter.js` 的 `saveHoldingsChecked` 在拿到锁后、执行读-校验-写之前
等待 10ms：

```js
return locks.request(HOLDINGS_LOCK_NAME, async () => {
  // 锁只保证访问顺序，不保证另一个渲染进程的 localStorage 写入已同步到本进程。
  await new Promise((resolve) => setTimeout(resolve, 10));
  return saveHoldingsCheckedUnlocked(rows, expected);
});
```

这是演示运行时（`localStorage` 存储）的同步屏障，不改变桌面端或 `--serve` 的后端 CAS。
无 `navigator.locks` 的旧浏览器仍走原来的无锁回退。

### 8.3 复测

- 环境：Edge headless（`--headless=new` + CDP，独立 profile，端口 9335），
  两个标签页共享同一份 `localStorage`，直接调用真实
  `window.ShisuiWebAdapter.invoke("save_holdings_checked", ...)`。
- 每轮两个标签页读取同一 revision，再并发提交不同载荷。
- 结果：`file://` 与普通静态 HTTP（`127.0.0.1:8765`，无 serve token → demo）**各 5/5 轮**
  均为一笔成功、一笔 `HOLDINGS_CONFLICT`，最终存储只保留成功那一笔；通过轮次中赢家会在
  两个标签页之间交换，说明不是固定某一侧先写。
- 全量门禁：`scripts/test.ps1` → `TEST_OK`（Rust 447 passed / 1 ignored，Node 132）。
- 修复前同一探针的失败结果见第 7 节。

### 8.4 边界

- 10ms 是让 Chromium 跨渲染进程存储缓存完成同步的短屏障，不是新的业务协议；
  若未来在更慢的存储后端或不同浏览器上出现更长的可见性延迟，应以真实双标签页
  回归测试重新校准，而不是继续堆叠延时。
- 本次验证覆盖同一 profile 下的双标签页 demo（`file://` 与普通静态 HTTP）；桌面端与
  `--serve` 走各自的后端 CAS，不依赖这层屏障。

## 6. 结论

**IMPLEMENTED_WITH_VALIDATION_GAPS**

P1-01/02/05/06/07/09 的代码与反例测试已全部完成并通过全量门禁；P1-01 的演示端跨标签页
丢写入已定位并修复，`file://` 与静态 HTTP 各 5/5 轮通过。`docs/PLAN.md` §11.3 要求的其余
「真实入口验证」**尚未执行**；1.4.0.8 已按修复后的 `75e6988` 构建、smoke 并发布，
但这些 `NOT_RUN` 项仍是后续 1.5.0 前的门禁。发布决策应以此为准。
