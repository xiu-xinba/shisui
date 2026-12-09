# Batch 1 acceptance record — 拾穗 evidence-ledger

- Date: 2026-12-09 (updated after fixes `25ed2bc` and `b7ed538`)
- Branch: `ui/evidence-ledger`
- Worktree: `D:\Desktop\code\just a demo\ashare-quant-tauri\.worktrees\evidence-ledger`
- Scope: Task 1–5 product changes plus this Task 6 verification record. Batch 2–3 (import three-step, research/daily-report workbench, settings/sheets) is out of scope.
- Runtime used for evidence: headless Microsoft Edge (`--headless=new`) over `file:///.../src/index.html` (demo fixtures, `网页预览 · 演示数据`). Node is not on PATH; the suite and harness were run with `C:\Users\31948\.dsh\tools\node-shim\node.cmd`.

## 1. Commit range

Base: `8cccc10` — `docs(plan): record the 1.4.0.7 release and S7-S9 order`
Batch 1 HEAD at first record: `c053d6e` — `docs(plan): gate compass evidence focus on pick intent`
Current HEAD for this updated record: `b7ed538` — `fix(ui): keep form first-field focus while detail opens at top`

`8cccc10..c053d6e` contains 22 commits: 5 task commits, 7 fix commits, and 10 spec/plan commits. Two post-acceptance fix commits (`25ed2bc`, `b7ed538`) address the 980 detail-modal focus defect recorded in the first version of this report; both are re-verified below.

### Task commits (six, including this acceptance record)

| Task | Commit | Subject |
| --- | --- | --- |
| Task 1 | `4c2d13d` | feat(ui): add shared page status and metric semantics |
| Task 2 | `e93c0dc` | feat(ui): add one context bar and one page status |
| Task 3 | `0b277d1` | feat(ui): re-order overview around portfolio and evidence |
| Task 4 | `7cdac81` | feat(ui): put the holdings ledger and selected detail first |
| Task 5 | `af0998f` | feat(ui): put compass questions next to the index list |
| Task 6 | `83f09fe` | test(ui): record evidence-ledger batch 1 acceptance |

### Fix rounds inside the range

| Task | Commit | Subject |
| --- | --- | --- |
| Task 2 | `bac9545` | fix(ui): fix context bar sync, focus return, and path redaction |
| Task 3 | `d7e7e5f` | fix(ui): keep overview side-by-side at 980 and guard missing costs |
| Task 3 | `78e21ea` | fix(ui): fit market evidence title inside 980 first screen |
| Task 3 | `933ff7d` | fix(ui): cap overview focus list at four items |
| Task 4 | `90cb764` | fix(ui): keep holdings table budget with compact page status |
| Task 4 | `2931b20` | fix(ui): keep holdings diagnostics expandable within table budget |
| Task 5 | `498a41c` | fix(ui): keep compass focus on the intended control |

### Post-acceptance fix commits

| Commit | Subject | Re-verified behavior |
| --- | --- | --- |
| `25ed2bc` | fix(ui): open detail modal at the top with top-close focus | `focusFirstInSheet` resets `sheetEl.scrollTop = 0` and focuses `.sheet-close` for sheets without an input |
| `b7ed538` | fix(ui): keep form first-field focus while detail opens at top | add/edit sheets still focus the first visible input (`#hf-code` for the holding form) while resetting the sheet to the top; details keep `.sheet-close` focus |

### Spec/plan commits in the range

`9438b5a`, `02dc6a1`, `0b0df8a`, `0d5b4b4`, `1f5b0b2`, `cba7470`, `8aedf87`, `ca4cb0c`, `2b505ca`, `c053d6e`.

## 2. Test suite

The full suite was run once for the original acceptance record and was not re-run for this post-fix documentation update; the two focus commits are UI focus/scroll changes verified with headless CDP (section 8).

Command:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/test.ps1 -NodePath "C:\Users\31948\.dsh\tools\node-shim\node.cmd"
```

Result: exit 0, `TEST_OK`.

| Area | Result |
| --- | --- |
| Version consistency / installer self-tests | passed (`check_versions`, task-migrate, updateview, uninstall manifest, retire-old, conflict, setup-flow, release-chain, release path guard) |
| Rust lint | `cargo clippy --offline --all-targets -- -D warnings` passed |
| Rust unit tests | 419 passed, 0 failed, 1 ignored |
| Node syntax checks | 11 frontend files passed |
| Node model tests | 124 passed, 0 failed: holdings 42, research 37, web-import 19, ai-providers 11, view-guard 9, layout 6 |

Log: `target/task6/test.log` (git-ignored; not committed).

## 3. Screenshot evidence

All PNGs are under `screens/`. Every capture was taken after injecting `*{transition:none!important;animation:none!important}`. Dimensions were verified from the PNG headers.

Core matrix (3 sizes × 2 themes):

| Page | File pattern | 980×640 | 1280×820 | 1440×900 |
| --- | --- | --- | --- | --- |
| Overview | `after-overview-{size}-{theme}.png` | dark / light | dark / light | dark / light |
| Holdings | `after-holdings-{size}-{theme}.png` | dark / light | dark / light | dark / light |
| Holdings + detail | `after-holdings-detail-{size}-{theme}.png` | dark / light (modal, top view) | dark / light (side panel) | dark / light (side panel) |
| Compass before selection | `after-compass-before-{size}-{theme}.png` | dark / light | dark / light | dark / light |
| Compass after selecting `000300` | `after-compass-after-{size}-{theme}.png` | dark / light | dark / light | dark / light |

Additional captures:

| File | Purpose |
| --- | --- |
| `after-overview-market-error-1280-dark.png` | demo `fetch_market` rejected; one page-status, retry/data actions |
| `after-overview-1280-dark-dpr125.png` | CDP `deviceScaleFactor=1.25` simulation |
| `after-overview-1280-dark-dpr150.png` | CDP `deviceScaleFactor=1.5` simulation |
| `after-holdings-980-dark-compact.png` | optional compact density |
| `after-overview-980-dark-rail-collapsed.png` | optional collapsed rail |

## 4. Geometry vs targets

Measurements are viewport coordinates (`getBoundingClientRect`), CSS pixels, DPR 1. Dark and light produced identical numbers. Pane bottom is the active `.pane` rect bottom (below it is the workspace footer).

| Size | Pane bottom | Holdings thead top | Holdings first row top | Visible table rows | Target | Verdict |
| --- | --- | --- | --- | --- | --- | --- |
| 980×640 | 610 | 281.72 | 317.72 | 3 / 5 | thead ≤340, first row ≤375 | PASS (58.28 / 57.28 px margin) |
| 1280×820 | 790 | 286.36 | 322.36 | 5 / 5 | table ≥5 rows | PASS |
| 1440×900 | 870 | 286.36 | 322.36 | 5 / 5 | table ≥5 rows | PASS |

Wide detail (≥1280; `.dp-title` and `tr.is-selected`):

| Size | Detail title top | Selected row top | Selected rows | Target | Verdict |
| --- | --- | --- | --- | --- | --- |
| 1280×820 | 268.47 | 322.36 | 1 | both < innerHeight (820) | PASS |
| 1440×900 | 268.47 | 322.36 | 1 | both < innerHeight (900) | PASS |

Compass:

| Size | State | Index panel rect | Evidence panel rect | `.cp-evidence-title` top | Focus after pick | Verdict |
| --- | --- | --- | --- | --- | --- | --- |
| 980×640 | before | top 261.08, 238–948 | top 628.72, 238–948 | absent | — | list in first screen; evidence below fold (expected before pick) |
| 980×640 | after `000300` | top −309.92, 238–948 (scrolled) | top 57.72, 238–948 | 177.50 | `.cp-evidence-title` | PASS: title in first screen (<640), focus moved |
| 1280×820 | before | 265.72, 248–628 (380 wide) | 265.72, 640–1238 | absent | — | list and placeholder coexist |
| 1280×820 | after `000300` | 265.72, 248–628 | 265.72, 640–1238 | 380.80 | none (wide windows intentionally keep pick focus) | PASS: list and four questions coexist side by side |
| 1440×900 | after `000300` | 265.72, 248–628 | 265.72, 640–1398 (758 wide) | 385.50 | none | PASS |

Horizontal overflow: `document.documentElement.scrollWidth` equalled `innerWidth` at every measurement: 980/980, 1280/1280, 1440/1440. No horizontal scrollbar in dark or light.

## 5. Status, theme, size, optional checks

- Duplicate status: in the healthy demo state each active page had 0 `.page-status` blocks (overview, holdings, compass) and 0 `.market-banner` elements — there is no second market-error source. With `fetch_market` rejected, the overview had exactly 1 `.page-status`, 0 `.market-banner`, text “行情刷新失败，当前显示 2026-11-24 的数据…”, and both recovery actions (`重试行情`, `数据与缓存`). Holdings renders its status inside `.hold-status`, compass directly after the page head; neither duplicates it.
- Theme: dark and light both captured at all three sizes. `data-theme` was confirmed as `dark`/`light`; geometry was unchanged between themes. Light darks the same surfaces correctly (see light screenshots).
- Sizes: 980 uses the holdings modal and single-column compass; 1280/1440 use the side detail panel and two-column compass (index panel 380 px, measured inside the 360–400 px spec range).
- Compact density (optional, 980 dark): thead 275.72, first row 311.72, no overflow; `after-holdings-980-dark-compact.png`.
- Rail collapsed (optional, 980 dark): `#app[data-rail=collapsed]`, no overflow, pane bottom 610; `after-overview-980-dark-rail-collapsed.png`.

## 6. Keyboard smoke (980×640, dark)

| Check | Result |
| --- | --- |
| Tab to a compass pick | PASS: 12 Tabs from the document body; sequence crossed 7 nav items, rail toggle, context refresh, `数据与缓存`, `重新读取`, landing on `#cp-pick-000300` (“查看四问”). |
| Enter on the compass pick | PASS: pick became “已选” (`aria-pressed=true`); focus moved to `.cp-evidence-title` (“沪深300 · 四问证据”), top 177.5 (< 640). |
| Back to index list | PASS: activating `返回指数列表` (`[data-compass-back]`) returned focus to `#cp-pick-000300` (“已选”) and scrolled the pane back (scrollTop 259). |
| Holdings modal open | PASS: Enter on the first row button (`data-hold-code=510300`) opened `#overlay.open #sheet` with title “沪深300ETF”; after the focus fix the sheet opens at `scrollTop=0`, the title top is 83, and focus is on the top-close button (`.sheet-close`). |
| Holdings modal close | PASS: Escape closed the overlay (open count 0) and returned focus to the same `510300` row button. |

## 7. Windows scaling simulation

- CDP `Emulation.setDeviceMetricsOverride` with `deviceScaleFactor=1.25` at 1280×820: `devicePixelRatio=1.25`, CSS viewport 1280×820, scrollWidth 1280, no overflow; screenshot 1600×1025.
- Same with `deviceScaleFactor=1.5`: DPR 1.5, CSS viewport 1280×820, scrollWidth 1280, no overflow; screenshot 1920×1230.
- This only simulates DPI. Real WebView2 125%/150% OS scaling or browser zoom was not run (see NOT_RUN).

## 8. Defects found and resolution

### D1 — 980 detail modal opened scrolled to the bottom (fixed)

- Original symptom (first record): at 980×640, opening a holding detail modal scrolled `#sheet` to `scrollTop=595`; `.sheet-title` top was −512, so the instrument name and top facts were off-screen. The original bottom-scrolled screenshots have been replaced by fresh top-view captures.
- Cause: the old `focusFirstInSheet` focused the first non-`.sheet-close` focusable element. In the detail sheet the only such element was the bottom `#hd-edit` button, so the browser scrolled the sheet to that button.
- Fix: `25ed2bc` resets `sheetEl.scrollTop = 0` and focuses the top `.sheet-close` button; `b7ed538` preserves form behavior by focusing the first visible input when one exists. Current implementation: `src/app.js:6672-6681` (`focusFirstInSheet`). Both commits were reviewed clean.
- Re-verification after the fixes (980×640, dark and light): opening the first holding detail yields `#sheet.scrollTop=0`, `.sheet-title` top 83 (“沪深300ETF”), focus on `.sheet-close`, overlay open. `after-holdings-detail-980-dark.png` and `after-holdings-detail-980-light.png` are recaptured top views; the temporary `-top` duplicate was removed.
- Form regression check: the add sheet opens at `scrollTop=0`, title “添加持仓” at top 99.28, and focus lands on `#hf-code`, so add/edit forms still focus their first field.
- Regression status: D1 predates Batch 1 (present at base `8cccc10`) and is now fixed by the two post-acceptance commits above.

No Batch 1 target failures or other defects remain. Task 6 itself did not modify `src/`; D1 was resolved by `25ed2bc` and `b7ed538`.

## 9. NOT_RUN

- Native import file-dialog automation (OS picker) — NOT_RUN; demo `pick_holdings_file` path not exercised.
- Real WebView2 / Tauri window at 125% or 150% Windows scaling or actual browser zoom — NOT_RUN; only CDP DPR simulation above.
- Real `--serve` transport failure/recovery (token/HTTP errors, server stopped) — NOT_RUN.
- Real WebView2 runtime, native window chrome, tray/fullscreen behavior — NOT_RUN; all evidence is headless Edge `file://`.
- Real network market feed; the overview market-error state was simulated by rejecting `fetch_market` in the demo adapter — simulated, not a live outage.
- Batch 2–3 surfaces (import three-step, research workbench, daily report, settings sheets) — out of Batch 1 scope.

## 10. Verdict

Batch 1 acceptance targets pass at 980×640, 1280×820 and 1440×900 in dark and light: holdings table budget, wide detail coexistence, compass list/evidence coexistence, narrow compass title-after-pick, single status source, keyboard focus behavior, and no horizontal overflow. The one pre-existing narrow-window modal scroll defect (D1) is fixed by `25ed2bc` and `b7ed538`, and the 980 detail screenshots were recaptured at the top; add/edit forms still focus `#hf-code`.

## 11. Final-review fix wave (2026-12-09)

Scope: `src/app.js`, `src/layout-model.js`, `src/layout.css`, `tests/layout-model.test.js`, this note. No `src-tauri/`, installer, version, or other-page product semantics changed.

### Fixes

- Compass page status is now an addressable `#compass-page-status` container; `renderCompassHealth()` and `setStatus()` refresh it, so a stale/error status appears and then clears after a successful retry.
- Context bar is factual in every state: date (+ `刷新中…` while loading), provenance built from unique non-empty `state.market.sources[].source` (first 3 + `等 N 项`), and `data_mode` (`offline`/`mixed` also shows Pack `as_of`). `source_note` is only a hover annotation. No “显示上次数据 · 点刷新重试” copy remains.
- `compassHealthHtml()` no longer repeats the market-error sentence; only the page status carries the failure string.
- Overview “市场关键证据” restored a compact risk line (first 2 rules + `其余 N 项`, full text in `title`; empty rules show “各风险规则均未触发，市场处于常规波动区间。” in one line).
- `metricKind` treats `""`, booleans, `null`, `NaN` as `missing`; real `0`/`"0"` stays `zero`.
- Walk-forward summary chip shows `读取中…` while `walkforwardLoading`.
- `pageStatusHtml` puts `role="status"`/`aria-live` on the text line only; unknown action tokens (`retry-pack`) render no button.
- Context bar uses `role="group"` with its `aria-label`.
- Unavailable overview caps local holdings at 4, uses the same `打开 … 详情` aria-label, and adds `在持仓查看其余 N 项`.
- Diagnostic copy redaction preserves suffix text after a drive-letter path and also redacts UNC `\\server\share` paths.

### New checks (headless Edge, demo `file://`)

| Check | Result |
| --- | --- |
| Demo context bar (980/1280) | `数据 2026-11-24` · `网页演示` · `在线`; `role=group` |
| Provenance edge cases | 4 unique sources → `甲方 · 乙方 · 丙方 等 4 项`; no sources → `来源未标注`; no market → `未读取`; offline + Pack → `离线（本地数据） · Pack as_of 2026-11-01` |
| Compass stale/error | exactly 1 `.page-status`; `行情刷新失败` appears exactly once in the active pane; context bar and health line contain no failure/retry copy |
| Compass retry success | `#compass-page-status .page-status` count 0; context bar unchanged; failure string count 0 |
| Overview risk line (980) | single line, height 23.59; 3 rules → first 2 + `其余 1 项`, full title; market evidence title 584.77–608.16 (pane bottom 610) |
| Overview risk line (1280) | single line, height 23.59; market evidence title 622.02–645.41 (pane bottom 790) |
| Unavailable overview | 4 focus buttons, first `aria-label="打开 沪深300ETF（510300）详情"`, `在持仓查看其余 1 项` |
| Page status DOM | root has no role; `.page-status-main` has `role=status` + `aria-live=polite`; `retry-pack` primary yields no extra button |
| Redaction | `…C:\Users\demo user\data\pack.json: 系统找不到…` → `…[本地路径]: 系统找不到…`; UNC → `[本地路径]: 拒绝访问` |
| Walk-forward chip | loading `读取中…`, idle `未运行` |
| Unchanged geometry | 980 holdings thead 281.72 / first row 317.72; 980 compass title after pick 177.50; 1280 compass columns `380px 598px`, title 380.80 |

### Suite

`powershell -NoProfile -ExecutionPolicy Bypass -File scripts/test.ps1 -NodePath "C:\Users\31948\.dsh\tools\node-shim\node.cmd"` → exit 0, `TEST_OK`. Rust 419 passed / 0 failed / 1 ignored; 11 frontend syntax checks passed; Node model tests 125 passed (holdings 42, research 37, view-guard 9, ai-providers 11, web-import 19, layout 7). Log: `target/task6/wave-test.log` (git-ignored).
