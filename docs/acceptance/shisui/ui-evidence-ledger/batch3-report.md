# Batch 3 acceptance record — 拾穗 evidence-ledger

- Date: 2026-12-10
- Branch: `ui/evidence-ledger`
- Worktree: `D:\Desktop\code\just a demo\ashare-quant-tauri\.worktrees\evidence-ledger`
- Scope: Task 11 settings/data health/update sheet delivery; Task 12 UX documents and final acceptance. No `src/`, `src-tauri/`, installer, version, or release artifact changes in this acceptance pass.
- Evidence runtime: headless Microsoft Edge (`--headless=new`) over `file:///.../src/index.html`. Batch 1/2 screenshot reuse is called out explicitly below. Menu/settings/update evidence used a Tauri IPC shim (details in section 3). Node ran through `C:\Users\31948\.dsh\tools\node-shim\node.cmd`.

## 1. Commit range

Batch 3 implementation:

| Commit | Subject |
| --- | --- |
| `75fdca8` | `docs(plan): add evidence-ledger batch 3 plan` |
| `6375844` | `feat(ui): summarize data health and clarify update steps` |

The implementation range is `43d7f97..6375844` (Batch 2 acceptance base through Task 11). Task 12 adds this report, the Batch 3 screenshots, and the `UX-CONTRACT.md` / `DESIGN.md` corrections in the commit `docs(ui): align UX docs and record batch 3 acceptance` on top of `6375844`.

## 2. Test suite

Command:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/test.ps1 -NodePath "C:\Users\31948\.dsh\tools\node-shim\node.cmd"
```

Result: exit 0, `TEST_OK`.

| Area | Result |
| --- | --- |
| Version consistency / installer self-tests | passed (`check_versions`, task-migrate, updateview, uninstall manifest, retire-old, conflict, setup-flow, release-chain, release path guard) |
| Rust lint | `cargo clippy --offline --all-targets -- -D warnings` passed |
| Rust unit tests | 419 passed, 0 failed, 1 ignored (`finished in 68.76s`) |
| Node syntax checks | 11 frontend files passed |
| Node model tests | 125 passed, 0 failed: holdings 42, research 37, view-guard 9, ai-providers 11, web-import 19, layout 7 |

Log: `target/task12-test.log` (git-ignored; not committed).

## 3. Screenshot evidence

All new captures are under `screens/`. Every capture injected `*{transition:none!important;animation:none!important}`, used a fresh temporary Edge profile under `target/task12/`, and was taken at DPR 1. PNG dimensions were verified from the PNG headers; all 29 Batch 3 PNGs match their scenario size.

### 3.1 Runtime shim for settings and update states

The normal `file://` demo runtime returns the demo branches of `packHealthHtml`/`packStatusHtml` and cannot show the new data-health summary, the settings actions, or a real update sheet. Batch 3 booted the page with a `window.__TAURI__` shim so `bridge.js` selects the `tauri` runtime while `web-adapter.js` still provides demo holdings/market commands:

- Synthetic `get_data_health`: mode `mixed`, 4 sources (`available/stale/missing/insufficient_sample`), 2 gaps, Pack `pack-2026-11-24-a1b2c3`, as_of `2026-11-24`.
- Synthetic `get_app_status`: 110-character data directory, cache 11.8 MB, 3 reports, a latest report, task enabled.
- Synthetic `get_pack_status`: uninitialized.
- Synthetic `check_update`: current `1.4.0`, latest `1.4.1`, available, local package.
- Every other command delegates to the demo web adapter. This produces a `tauri` runtime with demo holdings/market data; it is not a real Tauri/WebView2 window.

### 3.2 New Batch 3 captures

Core matrix (3 sizes × 2 themes):

| Page / state | File pattern | 980×640 | 1280×820 | 1440×900 |
| --- | --- | --- | --- | --- |
| Settings · 数据健康 summary | `batch3-settings-health-{size}-{theme}.png` | dark / light | dark / light | dark / light |
| Settings · 数据健康 details open | `batch3-settings-health-details-{size}-{theme}.png` | dark / light | dark / light | dark / light |
| Update sheet (available) | `batch3-update-sheet-{size}-{theme}.png` | dark / light | dark / light | dark / light |
| Holdings detail | `batch3-holdings-detail-{size}-{theme}.png` | dark / light (modal) | dark / light (side panel) | dark / light (side panel) |

Additional captures:

| File | Purpose |
| --- | --- |
| `batch3-update-sheet-installing-980-dark.png` | Four-step flow in the installing state; step 4 current |
| `batch3-update-sheet-uptodate-980-dark.png` | Up-to-date body: step 1 current, open-directory/recheck/close actions |
| `batch3-holdings-form-980-dark.png` | Sticky sheet actions on the edit form; no field covered |
| `batch3-overview-1280-dark-dpr125.png` | CDP `deviceScaleFactor=1.25` simulation, 1600×1025 |
| `batch3-overview-1280-dark-dpr15.png` | CDP `deviceScaleFactor=1.5` simulation, 1920×1230 |

### 3.3 Reused Batch 1/2 captures

Batch 3 implementation changed only settings/update rendering plus the global `.sheet .sheet-actions` rule; the following page render paths did not change in Batch 3. Their existing same-size captures remain valid and are linked rather than duplicated:

| Page | Reused files | Source |
| --- | --- | --- |
| Overview (normal + market unavailable) | `screens/after-overview-{size}-{theme}.png`, `screens/after-overview-market-error-1280-dark.png` | Batch 1 |
| Holdings table | `screens/after-holdings-{size}-{theme}.png` | Batch 1 |
| Compass before/after pick | `screens/after-compass-before-{size}-{theme}.png`, `screens/after-compass-after-{size}-{theme}.png` | Batch 1 |
| Import empty / preview | `screens/batch2-import-empty-{size}-{theme}.png`, `screens/batch2-import-preview-{size}-{theme}.png` | Batch 2 |
| Import freeze / sticky-bar tight spot | `screens/batch2-import-merge-freeze-980-dark.png`, `screens/batch2-import-preview-bottom-980-dark.png` | Batch 2 |
| Research market / sentiment | `screens/batch2-research-market-{size}-{theme}.png`, `screens/batch2-research-sentiment-{size}-{theme}.png` | Batch 2 |
| Daily report | `screens/batch2-report-{size}-{theme}.png` | Batch 2 |
| Compact density / collapsed rail | `screens/after-holdings-980-dark-compact.png`, `screens/after-overview-980-dark-rail-collapsed.png`, `screens/batch2-report-980-dark-compact.png`, `screens/batch2-research-980-dark-rail-collapsed.png` | Batch 1/2 |

The holdings detail is the exception: the global sticky `.sheet .sheet-actions` rule changes its footer, so it was recaptured in Batch 3 (`batch3-holdings-detail-*`). No new comparison composites were committed; the existing same-size Batch 1/2 images plus this Batch 3 set are sufficient, and `target/ui-compare/` remains git-ignored.

## 4. Geometry

Measurements are viewport CSS pixels at DPR 1. Dark and light produced identical numbers unless noted.

### 4.1 Settings · data health

| Size | Left nav | Six sections | Summary | Details | Full path | Topbar/footer | Horizontal overflow |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 980×640 | 204 px | yes | `在线 + 本地 · 来源 4 项（可用 1） · 缺口 2 项 · Pack pack-2026-11-24-a1b2c3（as_of 2026-11-24）` | closed by default; `逐来源明细（4 项）`; 4 rows + gap note after opening | 414 px wide, 51.33 px high (~3 lines), scrollWidth=clientWidth=414 | both hidden | none |
| 1280×820 | 204 px | yes | same | same | 724 px wide, 34.22 px high (~2 lines), no ellipsis/overflow | both hidden | none |
| 1440×900 | 204 px | yes | same | same | no ellipsis/overflow | both hidden | none |

The summary has `role="status"`; the details `<summary>` is the only default-closed layer. The data directory uses `white-space:normal`, `overflow-wrap:anywhere`, `text-overflow:clip`, `user-select:text`. All measured states had `document.documentElement.scrollWidth === innerWidth` (980/1280/1440).

### 4.2 Update sheet

| Size | Flow | Actions | Sheet | Sticky bar | Max-scroll clearance | Overflow |
| --- | --- | --- | --- | --- | --- | --- |
| 980×640 | 1 检查 done, 2 确认版本 current, 3–4 next | `稍后`, `安装并重启` | 60.00–580.00; scrollHeight 546 / clientHeight 518 | 511.86–557.00; `position:sticky`; inside sheet | last status bottom 532.05 at initial scroll; at max scroll (28 px) gap 7.81 px | none |
| 1280×820 | 1 done, 2 current, 3–4 next | same | 135.91–684.09; no scroll (546/546) | 615.95–661.09; inside sheet | 8.00 px | none |
| 1440×900 | 1 done, 2 current, 3–4 next | same | 175.91–724.09; no scroll (546/546) | 655.95–701.09; inside sheet | 8.00 px | none |

The 980 sheet shows the known sticky-overlay tight spot at initial scroll: the last status block extends below the bar top, but the sheet is scrollable and the block clears the bar by 7.81 px at the bottom. No input or action is unreachable.

### 4.3 Holdings detail and sheet actions

| Size | Mode | Detail title top | Selected row top | Sheet scroll | Sticky bar |
| --- | --- | --- | --- | --- | --- |
| 980×640 | Modal sheet | 83.00 (title visible at top) | — | scrollTop 0; scrollHeight 1124 / clientHeight 518 | 511.86–557.00, inside sheet |
| 1280×820 | Right panel | 268.47 | 322.36 | panel scroll independent | — |
| 1440×900 | Right panel | 268.47 | 322.36 | panel scroll independent | — |

At 980 the edit form opens at `scrollTop=0`, title top 93.78, and the last input bottom 446.09 versus sticky bar top 501.06 (54.97 px gap); no form field is covered. Detail focus stays on `.sheet-close` and the page has no horizontal overflow.

### 4.4 Simulated DPR

| Simulation | CSS viewport | Screenshot | `devicePixelRatio` | scrollWidth / innerWidth |
| --- | --- | --- | --- | --- |
| 125% | 1280×820 | 1600×1025 | 1.25 | 1280 / 1280 |
| 150% | 1280×820 | 1920×1230 | 1.5 | 1280 / 1280 |

These are CDP emulation only. Real WebView2 125%/150% is `NOT_RUN` (section 7).

## 5. Behavior results

### 5.1 Keyboard (980×640, dark)

| Check | Result |
| --- | --- |
| Compass pick | PASS: 13 Tabs from the document body reached `#cp-pick-000300` (`查看四问`); Enter set `aria-pressed=true`, moved focus to `.cp-evidence-title` (`沪深300 · 四问证据`, top 177.50), inside the first screen. |
| Compass back | PASS: `返回指数列表` was visible after pick; focusing it and pressing Enter returned focus to `#cp-pick-000300` (`已选`) and scrolled the pane (scrollTop 259). |
| Holdings modal open/close | PASS: Enter on the first row button opened `#overlay.open #sheet` (title `沪深300ETF`, top 83, scrollTop 0, focus `.sheet-close`); Escape closed it and returned focus to the same `510300` row button. |
| Import confirm | PASS activation: Enter on `#btn-merge` started the merge, steps became 1–2 done / 3 current (`aria-current="step"`), text `合并中…`, merge/clear/file inputs disabled, one `save_holdings_checked` call. FAIL focus: active element became `BODY` while busy (see D1). |
| Daily report busy/failure | PASS activation and recovery: Enter on `立即生成` produced `正在生成…`, disabled, `aria-busy=true`, and the busy message; a rejected `run_report_now` produced the `.err` message and restored the button. FAIL focus: active element became `BODY` while busy; on failure the button was refocused (D1). |
| Update sheet | PASS: Enter on `#btn-update-badge` opened the sheet (focus `.sheet-close`), the four-step flow was present with actions inside the sheet; Tab reached `稍后` and `安装并重启` in 3 stops; Escape closed the sheet and returned focus to the badge. |

### 5.2 Settings and update states

- Data-health summary, folded per-source details, long path wrapping, copy button, and six sections were present at all three sizes. Copy success/failure behavior was already verified in the Task 11 acceptance record (`target/task11-verify/task11-results.json`).
- Update available: flow 1 done / 2 current / 3–4 next; `稍后` + `安装并重启`; sticky bar inside the sheet.
- Update installing: flow 1–3 done / 4 current; installing progress visible.
- Up-to-date: flow 1 current / 2–4 next; `打开更新目录` / `重新检查` / `关闭`.
- No page exceptions were recorded (`Runtime.exceptionThrown` empty).

## 6. Defects and deviations (not fixed; Task 12 is docs/acceptance only)

### D1 — Busy buttons lose keyboard focus to the document body

- Import merge: when `#btn-merge` is activated by Enter, the merge path sets `btn.disabled = true` (`src/app.js:2775`) and the active element falls to `BODY`; the user must Tab from the start of the document while the merge is pending. The freeze state itself is correct.
- Daily report: the generate handler disables `#btn-run-report` (`src/app.js:4928`) and sets `aria-busy=true`; while busy the active element is `BODY`. On failure the handler correctly restores focus to the button.
- This conflicts with the spec's “加载中按钮不失焦” accessibility expectation. No product change was made in this task.

### D2 — Settings has no in-page “返回工作台” button

Spec §11 asks for the current section plus `返回工作台` at the top of settings. The delivered settings surface has the six-section left nav and breadcrumb but no return button; leaving settings relies on the rail or global navigation. Not fixed.

### D3 — Research uses the legacy `.market-banner` for its page-level failure

Overview/holdings/compass use the shared `.page-status`; research still renders `.market-banner` (`src/app.js:544-554`) when `marketError` exists. The one-failure-per-page behavior is preserved, but the shared primitive is not used. Not fixed in this pass.

### D4 — 980 research tab target is not met

Batch 2 measured the research tabs at top 341.05 at 980×640; the spec target was ≤330. The first valuation evidence row starts at 468.89 and is still inside the 610 px pane, so the page remains usable. No Batch 3 source change affected this geometry.

### D5 — Demo page-head badge is only on compass

The spec's demo presentation describes a page-head `演示数据` chip. The delivered app shows the `演示数据` badge on the compass page head and the persistent footer chip `网页预览 · 演示数据` on every non-desktop page; other page heads rely on the footer chip. Not treated as blocking, recorded for completeness.

## 7. NOT_RUN

- Native OS file dialog (`pick_holdings_file`): NOT_RUN; the import fixture was attached with CDP `DOM.setFileInputFiles`.
- Real WebView2 / Tauri window, native chrome, tray/fullscreen, and real 125%/150% Windows scaling or browser zoom: NOT_RUN; only CDP `Emulation.setDeviceMetricsOverride` simulation was run.
- Real `--serve` transport failure/recovery (token/HTTP errors, stopped server): NOT_RUN.
- Real Windows scheduled task toggle, real report generation, and real `reveal_report` / open-folder behavior: NOT_RUN; report cards used the synthetic app status and the report command was explicitly rejected to exercise the failure path.
- Real update check, signature/ SHA-256 verification, prepare/install/restart: NOT_RUN; `check_update` returned a synthetic available update and no install was started.
- Real Rust `get_data_health` / `get_pack_status` / `get_app_status` payloads: NOT_RUN; settings/update evidence used the Tauri shim described in section 3.1.
- Real clipboard behavior: NOT_RUN in this pass (Task 11 verified simulated copy success/failure).
- Real OCR screenshot path, per-row manual review, and reset: NOT_RUN; demo disables OCR.
- Actual import merge write: NOT_RUN intentionally; the merge was frozen with a pending `save_holdings_checked`, then the page was reloaded to abort it. No demo data was written.
- Real market outage: NOT_RUN; demo fixtures were healthy, and the report failure was a stubbed `run_report_now` rejection.
- Live network market/update feeds and real native file-system side effects: NOT_RUN.

## 8. Verdict

Task 12 documents now match the delivered five-page shell, settings surface, page reading orders, primitives, and 980/1280 breakpoints. The final acceptance passes for the Batch 3 surfaces: settings data health at 980/1280/1440 in dark and light, folded details and long-path wrapping, update flow and sticky actions, holdings detail at 980 modal and ≥1280 side panel, and simulated DPR 125/150. The full suite is green (`TEST_OK`, Rust 419/1 ignored, Node 125). The remaining issues are recorded above: keyboard focus loss during import/report busy states (D1), missing settings return button (D2), research's legacy failure banner (D3), the 980 research tab budget miss (D4), and the compass-only demo badge (D5). No product code was modified by this acceptance task.
