# Batch 2 acceptance record — 拾穗 evidence-ledger

- Date: 2026-12-10
- Branch: `ui/evidence-ledger`
- Worktree: `D:\Desktop\code\just a demo\ashare-quant-tauri\.worktrees\evidence-ledger`
- Scope: Task 7 import three-step/confirmation bar, Task 8 research summary/chart metadata/workbench steps, Task 9 daily-report three-card grid, and this Task 10 verification record. Settings/sheets remain Batch 3.
- Runtime used for evidence: headless Microsoft Edge (`--headless=new`) over `file:///.../src/index.html` with demo fixtures (`网页预览 · 演示数据`), fresh temporary Edge profiles under `target/task10/`. Node was run through `C:\Users\31948\.dsh\tools\node-shim\node.cmd`.
- Product code was not modified by Task 10. This record only adds this report and `screens/batch2-*.png`.

## 1. Commit range

Batch 2 implementation commits:

| Task | Commit | Subject |
| --- | --- | --- |
| Task 7 | `2603c9f` | feat(ui): organize import into source, preview, and confirm |
| Task 8 | `cc64980` | feat(ui): compact research summary and chart context |
| Task 9 | `154c099` | feat(ui): organize daily report state and feedback |
| Task 9 fix | `9fac5c0` | fix(ui): keep report cards in three columns at 980 |
| Task 10 | acceptance record | test(ui): record evidence-ledger batch 2 acceptance |

`git log 2603c9f..9fac5c0` contains `cc64980`, `154c099`, `9fac5c0`; `2603c9f` itself is the Task 7 commit. HEAD before this record was `97a0d46` (`docs(plan): keep report cards three-column at 980`). The plan commits `5743831` and `97a0d46` are documentation only. No `src-tauri/`, installer, version, or release artifacts changed.

## 2. Test suite

Command:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/test.ps1 -NodePath "C:/Users/31948/.dsh/tools/node-shim/node.cmd"
```

Result: exit 0, `TEST_OK`.

| Area | Result |
| --- | --- |
| Version consistency / installer self-tests | passed (`check_versions`, task-migrate, updateview, uninstall manifest, retire-old, conflict, setup-flow, release-chain, release path guard) |
| Rust lint | `cargo clippy --offline --all-targets -- -D warnings` passed |
| Rust unit tests | 419 passed, 0 failed, 1 ignored (`finished in 126.87s`) |
| Node syntax checks | 11 frontend files passed |
| Node model tests | 125 passed, 0 failed: holdings 42, research 37, view-guard 9, ai-providers 11, web-import 19, layout 7 |

Log: `target/task10-test.log` (git-ignored; not committed).

## 3. Screenshot evidence

All captures used the demo `file://` page, a fresh temporary profile, and were taken after injecting `*{transition:none!important;animation:none!important}`. Dimensions were verified from the PNG headers; all 38 PNGs match their scenario size.

Import preview used a temporary TSV fixture (`target/task10/fixtures/holdings-2026-11-24.tsv`, 3 rows, mtime fixed to 2026-11-24 15:30) attached with CDP `DOM.setFileInputFiles`. No native file dialog was used. The fixture produced `来源 holdings-2026-11-24.tsv · 数据截至 2026-11-24 · 文件修改于 2026-11-24 15:30 · 新增 0 · 更新 3` (the demo holdings already contain those three codes).

Core matrix (3 sizes × 2 themes, dark/light):

| Page | File pattern | 980×640 | 1280×820 | 1440×900 |
| --- | --- | --- | --- | --- |
| Import empty | `batch2-import-empty-{size}-{theme}.png` | dark / light | dark / light | dark / light |
| Import file preview | `batch2-import-preview-{size}-{theme}.png` | dark / light | dark / light | dark / light |
| Research market | `batch2-research-market-{size}-{theme}.png` | dark / light | dark / light | dark / light |
| Research sentiment | `batch2-research-sentiment-{size}-{theme}.png` | dark / light | dark / light | dark / light |
| Daily report | `batch2-report-{size}-{theme}.png` | dark / light | dark / light | dark / light |

Additional captures:

| File | Purpose |
| --- | --- |
| `batch2-import-preview-bottom-980-dark.png` | import preview scrolled to the bottom; last row fully above the sticky bar |
| `batch2-import-merge-freeze-980-dark.png` | merge in progress with frozen controls (`合并中…`) |
| `batch2-research-chart-meta-980-dark.png` | sentiment chart after scrolling; chart metadata and axes visible |
| `batch2-research-chart-meta-1280-dark.png` | same at 1280 |
| `batch2-report-populated-1280-dark.png` | stubbed status with an existing latest report and `在文件夹中显示` |
| `batch2-report-busy-1280-dark.png` | manual generation busy state (`正在生成…`, `aria-busy=true`) |
| `batch2-report-980-dark-compact.png` | optional compact density; three cards remain three columns |
| `batch2-research-980-dark-rail-collapsed.png` | optional collapsed rail; no overflow |

## 4. Geometry vs targets

Measurements are viewport CSS pixels at DPR 1. Dark and light produced identical numbers. Pane bottom is the active `.pane` rect bottom.

### 4.1 Import steps and confirmation bar

| Size | Sheet client / scroll height | Steps (preview) | Confirm bar top–bottom | Last input bottom vs bar top | Max-scroll last-row gap | Verdict |
| --- | --- | --- | --- | --- | --- | --- |
| 980×640 | 518 / 583 | 1 done, 2 current, 3 next | 512.00–557.00 | 511.66 < 512.00 | 61.00 | PASS |
| 1280×820 | 583 / 583 | 1 done, 2 current, 3 next | 634.33–679.33 | 569.33 < 634.33 | 61.00 | PASS |
| 1440×900 | 583 / 583 | 1 done, 2 current, 3 next | 674.33–719.33 | 609.33 < 674.33 | 61.00 | PASS |

- Steps never overlap the confirmation bar: steps bottom 241.28 / 298.95 / 338.95 vs bar top 512.00 / 634.33 / 674.33.
- At 980 the sticky bar intersects the last row's transparent 4px bottom padding by 3.66 px at initial scroll (`row box bottom 515.66`), but the last input/control bottom is `511.66`, above the bar top `512.00`; no text, input, checkbox, or delete control is covered. Scrolling to the bottom (`scrollTop=65`) leaves a 61 px gap. This is the plan's known tight spot and it passes on content.
- Duplicate-ID check: exactly one `#btn-merge` and one `#btn-clear-ocr` after preview; after clearing, zero.

### 4.2 Research first screen

| Size | Tabs top–bottom | First evidence row (PE row) top–bottom | Pane bottom | Tabs and first row visible in first screen | Verdict |
| --- | --- | --- | --- | --- | --- |
| 980×640 | 341.05–380.05 | 468.89–511.27 | 610 | yes | PASS |
| 1280×820 | 345.69–384.69 | 473.53–515.91 | 790 | yes | PASS |
| 1440×900 | 345.69–384.69 | 473.53–515.91 | 870 | yes | PASS |

The summary strip is 107.25 px tall at every size; `风险与口径（0 项规则）` is closed by default. The sentiment chart metadata (`沪深300 · 日线 · 收盘点位（点） · 未复权价格 · 来源 网页演示 · 截至 2026-11-24`) is below the fold at 980 (`top 1062.00`) and 1280 (`top 791.03`), and is visible in the first screen at 1440 (`791.03–808.08`, chart starts `814.08`). Scrolled captures at 980/1280 show the metadata and 250 px chart fully in view.

### 4.3 Daily report cards and action row

| Size | Grid top–bottom | Card width (each) | Same top | Action row top–bottom | Pane bottom | Cards and action row inside pane | Verdict |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 980×640 | 274.88–429.45 | 213.33 | yes | 445.45–475.45 | 610 | yes | PASS |
| 1280×820 | 279.52–416.84 | 306.66 | yes | 432.84–462.84 | 790 | yes | PASS |
| 1440×900 | 279.52–416.84 | 360.00 | yes | 432.84–462.84 | 870 | yes | PASS |

- Three cards stay in one row at 980 (breakpoint is `max-width: 860px`); compact density at 980 gives 218.66 px cards and the action row remains inside the pane.
- Empty demo state: `未开启` / `暂无成功记录` / `还没有报告`, no `#btn-open-latest`.
- Horizontal overflow: `document.documentElement.scrollWidth` equalled `innerWidth` in every measured state: 980/980, 1280/1280, 1440/1440. Import sheet, research, report, compact, and collapsed-rail states all report no overflow.

## 5. Behavior results

Import:

| Check | Result |
| --- | --- |
| Empty state steps | PASS: step 1 `current`, steps 2–3 `next`; confirmation container empty (15 px padding only). |
| File preview steps/bar | PASS: after the TSV preview, step 1 `done`, step 2 `current`; bar shows source/date/file-modified/added/updated; merge/clear present once. |
| Clear | PASS: click `清空` returns to step 1 `current`, 0 preview rows, empty preview, empty confirmation bar, status `文件导入优先 · OCR 备用`, and no `#btn-merge`. |
| Merge freeze | PASS: with a stubbed pending `save_holdings_checked`, merge text became `合并中…`; merge, clear, file pick, and row inputs were disabled; one save call was recorded. The page was reloaded to abort the stub, so no demo data was written. |
| Merge commit persisted | NOT_RUN intentionally; freeze/clear only, per acceptance scope. |

Research:

| Check | Result |
| --- | --- |
| Tab switch | PASS: valuation → sentiment changed `aria-selected`; body re-rendered to the sentiment cards. |
| Chart metadata | PASS: `沪深300 / 日线 · 收盘点位（点） / 未复权价格 / 来源 网页演示 / 截至 2026-11-24`. |
| Chart render | PASS: canvas present, 245-point series at the default 1 年 period. |
| Period switch | PASS: `3月` became active and the chart series became 62 points; canvas stayed rendered. |
| Theme switch | PASS: `applyTheme('light')` and back to dark kept the canvas and 62-point series; geometry unchanged. |
| Missing `idx_points` empty message | NOT_RUN; demo always provides the index series. The `rs-empty` branch was not exercised. |
| AI guard / discipline save / evidence/reference IDs | NOT_RUN; unchanged Batch 2 contracts, not re-exercised in this acceptance. |

Daily report (stubbed status/invoke, noted):

| Check | Result |
| --- | --- |
| Empty cards | PASS: three cards, `未开启` / `暂无成功记录` / `还没有报告`; no reveal action. |
| Populated cards | PASS via injected `get_app_status`: `已开启` / `成功` / `2026-11-24` + `2026-11-24.md`; `在文件夹中显示` present. |
| Reveal | PASS: clicking `在文件夹中显示` invoked `reveal_report` with `{path: C:\Users\demo\AppData\Roaming\shisui\reports\2026-11-24.md}` (stubbed). |
| Toggle | PASS: clicking `关闭每日任务` invoked `set_daily_task {enabled:false}`, message `每日任务已关闭（演示：未写入系统计划任务）`, card refreshed to `未开启`. |
| Busy label | PASS: `立即生成` became `正在生成…`, disabled, `aria-busy=true`; message `正在生成报告（约 5–15 秒）…`. |
| Restore after success | PASS: button label returned to `立即生成`, `aria-busy` removed, message `已生成：…`. |
| Failure message | PASS via rejected `run_report_now`: `生成失败：…。可直接再次点击「立即生成」重试；已生成的报告不受影响。` with `.err` styling; button restored. |
| Real report generation / real schedule task | NOT_RUN; demo adapter rejects these commands, so status and commands were stubbed. |

Stub note: research used the real demo market fixture; the chart is real. Import used the demo adapter's file input and the real parser. Report populated/busy/reveal/toggle/failure states used injected `get_app_status` and stubbed `set_daily_task` / `reveal_report` / `run_report_now`; the stubs are not part of the product code.

## 6. Defects and known deferred items

No blocking Batch 2 target failures were found. The import 980 sticky-bar tight spot is documented above: only the last row's transparent 4 px bottom padding is intersected (3.66 px); no input, text, or control is covered.

Known deferred Task 9 review items (fixed later in the final-review wave; see section 9):

- `src/app.js:4814` comment still says `窄窗（<1100px）纵向堆叠`, while the actual breakpoint is `max-width: 860px` (`src/layout.css:836`, changed in `9fac5c0`).
- `src/app.js:4842` uses `style="color:var(--hold)"` for the `latest_write_error` note; `--hold` is not defined in the CSS token set, so that note does not receive the intended color.
- The report page does not show `report_count` even though app status carries it (settings still show it at `src/app.js:5985`).
- `.settings-status` (`src/layout.css:624`) has `white-space: pre-wrap` but no `overflow-wrap`; a long real backend error could overflow. No real backend error was injected, so this was not re-verified.

## 7. NOT_RUN

- Native OS file dialog (the demo `pick_holdings_file` picker) — NOT_RUN; automation attached the fixture with CDP `DOM.setFileInputFiles`.
- Real WebView2 / Tauri window, native chrome, tray/fullscreen, and real 125% / 150% Windows scaling or browser zoom — NOT_RUN; all evidence is headless Edge at DPR 1.
- Real `--serve` transport failure/recovery (token/HTTP errors, stopped server) — NOT_RUN.
- Live OCR screenshot path, per-row review, and reset — NOT_RUN; demo disables OCR (`截图 OCR 仅桌面版可用`).
- Real daily-report generation, real Windows scheduled task toggle, real report reveal/open-folder — NOT_RUN; stubbed in the demo.
- Research `idx_points` missing empty state, AI review command, discipline save, evidence/reference jump — NOT_RUN; unchanged contracts outside this acceptance pass.
- Import actual merge write — NOT_RUN intentionally; only the freeze UI was verified, then the stub was aborted.
- Real market outage/research error page — NOT_RUN; demo fixtures were healthy throughout.

## 8. Verdict

Batch 2 acceptance targets pass at 980×640, 1280×820, and 1440×900 in dark and light: import step/confirmation layout (including the 980 sticky-bar tight spot on content), research tabs plus first evidence row in the first screen with chart metadata verified after scroll, daily-report three-card grid and action row inside the pane, no horizontal overflow, and the requested clear/freeze/tab/period/theme/report toggle/reveal/busy behaviors. Task 10 itself changed no product code; the known Task 9 review nits were fixed in the final-review wave (section 9).

## 9. Final-review fix wave

Scope: only `src/app.js`, `src/layout.css`, `src/research.css` were eligible; the wave changed `src/app.js` and `src/layout.css`.

Fixes:

- Import merge notices now render before the sticky confirmation bar (`#import-notice` before `#import-confirm`); `scroll-margin-bottom: 80px` plus `scrollImportNotice()` keeps validation/save/conflict/reload messages above the bar. 64 px was measured insufficient (2.8 px overlap) because the sheet's 22 px bottom padding sits below the bar; 80 px leaves 12 px.
- Import step 3 becomes `current` while `importCommitPending`, with `syncImportSteps()` on merge start and finally.
- Empty confirmation bar is hidden (`:empty`), removing the 15 px hairline strip.
- Research sentiment hides `#idx-seg` when `idx_points` has fewer than 2 points; empty and single-point series show only the `.rs-empty` message and no live period controls.
- Chart “截至” uses the last `idx_points` date when present, falling back to `evalDate`.
- Workbench steps set `aria-current="step"` on exactly one current `<li>` in all three states (no snapshot / snapshot / report).
- Report stale comment corrected to 860 px; `latest_write_error` now uses `var(--orange)`; latest-report card shows `历史报告 N 份`; `.report-state-card .settings-status` wraps long error tokens.

Measurements (headless Edge, `file:///.../src/index.html` demo, 980×640, DPR 1):

| Check | Result |
| --- | --- |
| Merge validation error with preview at `scrollTop 0` | PASS: sheet auto-scrolled `0 → 97`; notice `479.66–499.80`; sticky bar top `511.80`; 12.00 px gap; notice inside sheet viewport and above bar. |
| Step 3 during stubbed pending save | PASS: steps 1–2 `done`, step 3 `current` + `aria-current="step"`; exactly one current; button `合并中…`; one `save_holdings_checked` call. |
| Empty confirmation bar | PASS: `display:none`, height 0 both on empty open and after `清空`. |
| Empty / single `idx_points` | PASS: no `#idx-seg` (0 buttons), no chart, `.rs-empty` message shown; metadata falls back to `evalDate`. |
| Chart date | PASS: meta `截至 2026-11-20` when the last point was mutated to 2026-11-20 while `evalDate` stayed 2026-11-24. |
| Workbench steps | PASS: exactly one `aria-current="step"` and one `data-state="current"` in no-snapshot, snapshot, and report states. |
| Report cards at 980 | PASS: three cards same top (`213.33 px` each, grid `274.88–498.30` with populated status), all inside pane; action row inside pane; no horizontal overflow (`scrollWidth 980 = innerWidth`). |
| Report meta/color/wrap | PASS: stubbed `report_count:4` shows `历史报告 4 份`; long `.settings-status` has `overflow-wrap:anywhere` (`scrollWidth 183 = clientWidth 183`); `latest_write_error` computed color `rgb(221,180,104)` equals `--orange`. |

Verification commands: `node --check src/app.js`; `node --test tests/layout-model.test.js` (7/7); `scripts/test.ps1` exit 0 `TEST_OK` (Rust 419 passed, 0 failed, 1 ignored; Node 125 passed: holdings 42, research 37, view-guard 9, ai-providers 11, web-import 19, layout 7). No page exceptions during the headless pass. Temporary harness/results live under git-ignored `target/task11-verify/`.
