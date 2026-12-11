# 拾穗设计系统

<!-- impeccable:design-map -->
Map: src/assets/shisui-icon.png
Map: src-tauri/icons/
Map: src-tauri/icons/icon.png
Map: src/styles.css
Map: src/app.js
Map: src/layout.css
Map: src/research.css
Map: src/quota.css
Full: .impeccable/design-full.md (read a section when you need its detail)

Map: src/index.html
Map: PRODUCT.md

## Colors

Dark: ink #13110e, panel #191612, raised #211d18, bone #f0e7d6, muted #c8bca9, dim #9b8f7d, vermilion #c14b32, amber #d6a24a, jade #7d9d7e, slate #7898a8.
Light: bone #eee4d0, panel #f5ecdb, raised #e8dcc6, ink #1d1913, muted #4e4436, dim #736654, vermilion #a63a27.
Red-up / green-down is fixed. Vermilion is brand and current-selection; amber warns; jade is down; slate is informational. No accent as decoration.

## Typography

Display: Songti SC / STSong / SimSun, 600, tracking -0.02 to -0.025em. UI/data: Segoe UI Variable Text / Microsoft YaHei UI, 12-13px. Labels 9.5-11px, tracking .06-.14em. All numerals tabular. Page titles 34px (30px at ≤980, 28px at ≤680); section 16-22; body 13. No fluid clamp, no monospace costume.

## Shell and page order

- The shell is one rail + workspace: rail expanded 216px / collapsed 56px; workspace = topbar (breadcrumb + update badge), scrollable pane, footer (disclaimer, F11/Esc, runtime chip; version sits at the rail bottom). The footer carries no market-source text.
- Each content page reads top-to-bottom as: `.page-head` (title, badge, object count/description, page actions) → `.context-bar` (data date, provenance, mode, refresh) → one page-level status (if any) → page content. In demo mode every content page head carries a `演示数据` badge (deduped with other badges); settings shows one in its header. Settings is the exception: full-width `.settings-surface` with topbar/footer hidden, grouped section navigation, a page header, and a card-based work area; a visible `返回工作台` remains in the 224px header.
- Content page order in the rail: 总览 → 持仓 → 研判 → 罗盘 → 每日研判; settings is the final utility entry. The order is intentional: portfolio first, then per-instrument work, then market research, then index evidence, then the daily artifact.
- Reading order per page:
  1. 总览: ledger (market value / computable P&L / technical coverage) → focus list + market key evidence side by side → full market evidence → sources details.
  2. 持仓: compact ledger → table `hold-layout` (table + adjacent detail at ≥1280) → technical notes → collapsible portfolio review.
  3. 研判: single page status when market fails → summary strip → evidence tabs/body (chart metadata) → AI review → methodology note; 研报工作台: scope/actions → five steps → evidence/report grid. The workbench stays reachable during a market failure.
  4. 罗盘: page status/health line → index list + four-question evidence (`cp-work`) → walk-forward/decision log disclosures.
  5. 每日研判: three state cards → action row/status message.
  6. 设置: 224px grouped header with `返回工作台` + demo badge, six-section nav, page header + card-based work area; theme previews lead, independent settings use two-column cards, content centers at 1680px on wide screens; 数据健康 summary → folded per-source details; update sheet uses a four-step flow + sticky actions.

## Primitives

| Primitive | Role |
| --- | --- |
| `.page-head` | Title/badge/description/actions; 1px bottom rule; title 34px Songti; demo mode appends one `演示数据` badge and dedupes caller badges |
| `.context-bar` | `role="group"`; date, provenance, data mode, single refresh; source note only as hover annotation |
| `.page-status` | One page-level failure/loading/stale block: reason + affected + up to two recovery actions + folded diagnostics/copy; used by overview, holdings, research, compass |
| `.overview-ledger`, `.ledger-metrics`, `.ledger-metric` | 3–4 cell ruled ledger; tabular value, note line for date/coverage; `is-unavailable` dims values without faking zero |
| `.hold-layout.with-panel` | Split-workbench implementation for holdings: `minmax(0,1fr) 352px`, adjacent non-modal detail, independent scroll |
| `.cp-work` | Split-workbench implementation for compass: ≥1280 `minmax(340px,380px) minmax(0,1fr)` with sticky evidence; <1280 stacked, 2-column list, ≤860 1 column |
| `.import-steps` / `.import-confirm` | Three import steps; sticky bottom confirmation bar with source/date/counts and actions; hidden when empty |
| `.report-state-grid` | Three equal state cards (task / last run / latest report); 3 columns down to 860px, then stacked |
| `.health-summary` / `.health-details` | One readable data-health sentence; per-source rows folded by default; long paths wrap |
| `.settings-surface` | Full-width settings: 224px grouped section nav (header has `返回工作台` + demo badge) + page header and card work area centered at 1680px, both scroll independently |
| `.sheet` (`.sheet-head`/`.sheet-title` + body), `.sheet .sheet-actions` | Sheet head/body/sticky action row; Esc/guard/focus return unchanged |

The Batch 3 plan called the split pattern `.split-workbench`; in the shipped CSS it is realized by `.hold-layout.with-panel` and `.cp-work` rather than a single generic class. `.ledger` similarly ships as `.overview-ledger` + `.ledger-metrics`/`.ledger-metric`.

## Breakpoints and geometry

- **≥1280px (`window.innerWidth`)**: holdings detail docks to the right of the table; compass becomes list + sticky evidence panel; index list is 340–380px.
- **<1280px**: holdings detail falls back to a modal sheet; compass stacks and picking an index scrolls/focuses the four-question title with a visible `返回指数列表`.
- **≤1100px**: settings cards and shortcut grid collapse to one column; report/research grids keep their defined columns unless a narrower rule applies; acceptance sizes include 980×640.
- **≤860px**: settings navigation becomes a single scrollable row above the panel; theme previews remain three-up until ≤680px.
- **≤999px**: import preview/OCR side-by-side becomes one column.
- **≤860px**: overview work area, report cards, and compass list stack to one column; research grids collapse.
- **≤680px**: page title 28px, gutter 12px, ledger becomes a 2×2 grid, footer shortcut hint hides.

Acceptance budgets: holdings thead ≤340 and first row ≤375 at 980×640; wide detail title and selected row share the 1280×820 first screen; compass pick puts the evidence title inside 980×640. The research tabs are at 327.05 at 980×640 (≤330; follow-up from 341.05) with the first PE evidence row at 454.89 above the 610px pane bottom; the sentiment chart metadata is below the fold at 980/1280 and visible after scrolling. See `docs/acceptance/shisui/ui-evidence-ledger/batch3-report.md` for measured values and `NOT_RUN` items.

## Components

Buttons 2px radius, 1px hairline, 12px/600; primary solid vermilion; no glow. Busy actions keep focus: use `aria-disabled="true"` + `aria-busy="true"` (muted, still focusable) and an event guard instead of the `disabled` attribute; restore label/attributes in `finally`. Inputs 2px radius, ink ground, 2px focus ring. Chips/verdicts are 2px stamps. Tabs are underline tabs with vermilion current rule. Cards are flat 1px sections, 2px radius; tables are ruled rows. Sheets 2px radius with serif title. Date rail — 单栏可折叠：展开 216px / 折叠 56px；展开时小字年份 + 大号日号 + 月/周，折叠时只留日号与月/周；反映行情交易日。
