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

Dark (`:root`): `--bg #13110e`, `--surface #191612`, `--surface-2 #211d18`, `--surface-3 #2b251d`, `--sidebar-bg #0e0c0a`, `--label #f0e7d6`, `--label-2 #c8bca9`, `--label-3 #aa9d8a`, `--primary #a83d29` (`--primary-hover #b74632`, `--accent-ink #ef927d`), `--red #e48371`, `--green #92ae8b`, `--orange #ddb468`, `--blue #94b2bb` (`--teal: var(--blue)`).
Light (`[data-theme="light"]`): `--bg #eee4d0`, `--surface #f5ecdb`, `--surface-2 #e8dcc6`, `--surface-3 #dccdb2`, `--sidebar-bg #e6d8c0`, `--label #211a12`, `--label-2 #4e4436`, `--label-3 #6b5b47`, `--primary #9b3423` (`--primary-hover #822819`, `--accent-ink #912e20`), `--red #9f3021`, `--green #386743`, `--orange #7b4c13`, `--blue #315d6a` (`--teal: var(--blue)`).
Red-up (`--up: var(--red)`) / green-down (`--down: var(--green)`) is fixed. Vermilion (`--primary` / `--accent-ink`) is brand and current-selection; `--orange` warns; `--green` is down; `--blue` is informational. No accent as decoration.

## Typography

Four-role editorial typography (`src/styles.css`):
- Display & headings (`--serif`): `"Source Han Serif SC", "Noto Serif SC", "Noto Serif CJK SC", "Songti SC", "STZhongsong", "Sitka Heading", "Georgia", serif` (eliminating legacy bitmap `SimSun` and faux-bold `STSong`). Positive CJK micro-tracking (`+0.024em` page display, `+0.06em` brand seal, `+0.014em` section/card headings); optical weight `600` on dark / `650` on light.
- UI & reading (`--sans`): `"Noto Sans SC", "Source Han Sans SC", "Segoe UI Variable Text", "PingFang SC", "Microsoft YaHei UI", "Segoe UI", sans-serif`, `--font-body: 14px` (line-height `1.6`, tracking `0.008em` dark / `0.004em` light), `--font-aux: 12px`.
- Financial numerals (`--num`): `"Segoe UI Variable Display", "Segoe UI Variable Text", "Noto Sans SC", "Microsoft YaHei UI", sans-serif` with `tabular-nums lining-nums` (`tnum`/`lnum`) for ledgers, temperature ring, prices, P&L, and codes.
- Code & paths (`--mono`): `"Cascadia Mono", "Consolas", ui-monospace, monospace` reserved strictly for code, CLI commands, file paths, and raw logs/markdown.
- Scale: page titles `--font-title: 32px` (`29px` at ≤980, `26px` at ≤680); section `16–22px`; body `14px`; labels `10.5–12px`. No fluid clamp, no monospace costume.

## Shell and page order

- The shell is one rail + workspace: rail expanded 216px / collapsed 56px; workspace = topbar (breadcrumb + update badge), scrollable pane, footer (disclaimer, F11/Esc, runtime chip; version sits at the rail bottom). The footer carries no market-source text.
- Each content page reads top-to-bottom as: `.page-head` (title, badge, object count/description, page actions) → `.context-bar` (data date, provenance, mode, refresh) → one page-level status (if any) → page content. In demo mode every content page head carries a `演示数据` badge (deduped with other badges); settings shows one in its header. Settings is the exception: full-width `.settings-surface` with main rail/topbar/footer hidden, grouped section navigation, a page header, and a card-based work area; a visible `返回工作台` remains in the 252px header.
- Content page order in the rail: 总览 → 持仓 → 研判 → 罗盘 → 每日研判 → 私人投顾; settings is the final utility entry. The order is intentional: portfolio first, then per-instrument work, then market research, then index evidence, then the daily report artifact, then the dedicated private-advisor agent workbench.
- Reading order per page:
  1. 总览: ledger (market value / computable P&L / technical coverage) → focus list + market key evidence side by side → full market evidence → sources details.
  2. 持仓: compact ledger → table `hold-layout` (table + adjacent detail at ≥1280) → technical notes → collapsible portfolio review.
  3. 研判: five workspace tabs (`市场研判` / `研报工作台` / `沪深300研究` / `上证50研究` / `海外观察`); single page status when market fails → summary strip → evidence tabs/body (chart metadata) → AI review → methodology note; 研报工作台: scope/actions → five steps → evidence/report grid; 沪深300研究、上证50研究与海外观察: readonly evidence cards with isolated manual sync / desktop-only CSV form. The workbench and readonly research tabs stay reachable during a market failure.
  4. 罗盘: page status/health line → index list + four-question evidence (`cp-work`) → walk-forward/decision log disclosures.
  5. 每日研判: top AI report generation bar (engine pill + style selector + generate/facts buttons + live streaming strip + folded 16:10 task status cards) → full-width report reader (`深度研报 / 纯底账 / 原始 Markdown` anchor switch + copy/export + one-click jump to 私人投顾 with report context).
  6. 私人投顾: dedicated VS Code Agent-style full-height workbench (`.advisor-workbench`): left 276px session rail (`+ 新对话` + persistent history list + engine/style/privacy footer) + right full-height conversation stage (centered 860px message thread, 2×2 quick-ask cards on empty state, fixed bottom composer); ≤980px collapses the session rail into a top session bar.
  7. 设置: full-window surface (hiding main sidebar rail, topbar & footer), 252px grouped header with `返回工作台` + demo badge, 3 groups (偏好与行为 / 服务与数据 / 帮助与系统) covering 7 clean typographic (icon-free) sections (including `投顾引擎与画像` under 服务与数据), page header + card-based work area; theme previews lead, independent settings use two-column cards, content centers at 1680px on wide screens; 数据健康 summary → folded per-source details; update sheet uses a four-step flow (`ol.update-steps-bar`) + sticky actions.

## Primitives

| Primitive | Role |
| --- | --- |
| `.page-head` | Title/badge/description/actions; 1px bottom rule; title `--font-title: 32px` Songti (`29px` at ≤980, `26px` at ≤680); demo mode appends one `演示数据` badge and dedupes caller badges |
| `.context-bar` | `role="group"`; date, provenance, data mode, single refresh; source note only as hover annotation |
| `.page-status` | One page-level failure/loading/stale block: reason + affected + up to two recovery actions + folded diagnostics/copy; used by overview, holdings, research, compass |
| `.overview-ledger`, `.ledger-metrics`, `.ledger-metric` | 3–4 cell ruled ledger; tabular value, note line for date/coverage; `is-unavailable` dims values without faking zero |
| `.hold-layout.with-panel` | Split-workbench implementation for holdings: `minmax(0,1fr) 352px`, adjacent non-modal detail, independent scroll |
| `.cp-work` | Split-workbench implementation for compass: ≥1280 `minmax(340px,380px) minmax(0,1fr)` with sticky evidence; <1280 stacked, 2-column list, ≤860 1 column |
| `.import-steps` / `.import-confirm` | Three import steps; sticky bottom confirmation bar with source/date/counts and actions; hidden when empty |
| `.report-state-grid` | Three equal state cards (task / last run / latest report); 3 columns down to 860px, then stacked |
| `.advisor-workbench` | Dedicated full-height Private Advisor workbench: 276px session rail + full-height centered 860px chat stream & fixed composer; ≤980px collapses rail into top bar |
| `.health-summary` / `.health-details` | One readable data-health sentence; per-source rows folded by default; long paths wrap |
| `.cc-subtabs` / `.cc-app-switcher` / `.cc-engine-stage` / `.cc-style-master-detail` | CC Switch-inspired Settings →「投顾引擎与画像」workbench: top 3-tab strip (`CLI 引擎` / `投资者画像与隐私` / `顾问风格库`), horizontal 4-engine AppSwitcher pill bar, single focused engine stage with hairline config rows (zero nested cards), and Master-Detail style library |
| `.settings-surface` | Full-width settings: 252px grouped section nav (header has `返回工作台` + demo badge) + page header and card work area centered at 1680px, both scroll independently |
| `.sheet` (`.sheet-head`/`.sheet-title` + body), `.sheet .sheet-actions` | Sheet head/body/sticky action row; Esc/guard/focus return unchanged |

The Batch 3 plan called the split pattern `.split-workbench`; in the shipped CSS it is realized by `.hold-layout.with-panel` and `.cp-work` rather than a single generic class. `.ledger` similarly ships as `.overview-ledger` + `.ledger-metrics`/`.ledger-metric`.

## Breakpoints and geometry

- **≥1280px (`window.innerWidth`)**: holdings detail docks to the right of the table; compass becomes list + sticky evidence panel; index list is 340–380px.
- **<1280px**: holdings detail falls back to a modal sheet; compass stacks and picking an index scrolls/focuses the four-question title with a visible `返回指数列表`.
- **≤1100px**: settings cards, shortcut grid, AI provider layout, `.cc-config-rows`, and `.cc-style-master-detail` collapse to one column (`.cc-app-switcher` wraps to 2×2, then 1 column at ≤720px); `.rs-grid.three` collapses to 2 columns; `.overview-work` narrows its right column to 300px; acceptance sizes include 980×640.
- **≤999px**: import preview/OCR side-by-side (`.import-work.two-col`) becomes one column.
- **≤980px**: `--font-title` steps to `29px`; `.rs-grid`, `.rs-grid.three`, `.workbench-grid`, and `.quota-grid` stack to one column.
- **≤860px**: settings navigation becomes a single horizontal scrollable row above the panel; `.overview-work`, `.report-state-grid`, `.cp-list`, `.cp-q-grid`, and `.cp-log-form` stack to one column; theme previews remain three-up until ≤680px.
- **≤680px**: `--font-title` steps to `26px`, gutter 12px, ledger becomes a 2-column grid (third metric spans full row in `.overview-ledger`), `.theme-grid` stacks to one column, footer shortcut hint hides.

Acceptance budgets: holdings thead ≤340 and first row ≤375 at 980×640; wide detail title and selected row share the 1280×820 first screen; compass pick puts the evidence title inside 980×640. The research tabs are at 327.05 at 980×640 (≤330; follow-up from 341.05) with the first PE evidence row at 454.89 above the 610px pane bottom; the sentiment chart metadata is below the fold at 980/1280 and visible after scrolling. See `docs/acceptance/shisui/ui-evidence-ledger/batch3-report.md` for measured values and `NOT_RUN` items.

## Components

Buttons 2px radius (`--radius-control`), 1px hairline, 13px/600 (`.btn-sm` 12px); primary solid vermilion; no glow. Busy actions keep focus: use `aria-disabled="true"` + `aria-busy="true"` (muted, still focusable) and an event guard instead of the `disabled` attribute; restore label/attributes in `finally`. Inputs 2px radius (`--radius-control`), ink ground, 2px focus ring. Chips/verdicts are 2px stamps (`--radius-pill` / `--radius-control`: 2px). Tabs are underline tabs with vermilion current rule. Cards/panels are flat 1px sections, 2px radius (`--radius-card` / `--radius-panel`: 2px); tables are ruled rows. Sheets 2px radius (`--radius-panel`) with serif title. Date rail — 单栏可折叠：展开 216px / 折叠 56px（手动 `#rail-toggle` 切换，不随窗口宽度自动折叠）；展开时统一单行 `YYYY年MM月DD日 周X`（`--sans` 12px / 500 / `--label-2`），折叠时隐藏年份、两行 10px 展示 `MM月DD日` / `周X`；反映行情交易日。
