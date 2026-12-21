# Product

<!-- impeccable:product-schema 1 -->

## Platform

web

## Stack

Existing Tauri 2 desktop app: Rust core, native HTML/CSS/JS, ECharts, NSIS packaging. No frontend framework migration in this redesign.

## Users

Primary user: a personal A-share investor managing their own portfolio. They open 拾穗 during the trading day and after close to check portfolio state, understand the market regime, review evidence gaps, and produce a research note for themselves.

## Product Purpose

拾穗 is a local-first A-share/ETF decision-support workbench. It turns holdings, market data, valuation evidence, technical observations, and imported financial statements into a scannable picture of what is known, what is missing, and what needs attention. Success means the investor can orient in seconds, trust the provenance of a number, and leave with a clear next question rather than a trading instruction.

## Positioning

A local-first evidence workbench rather than a signal feed: every market, portfolio, and financial fact is frozen into an evidence snapshot with date, source, status, and gap, and the product deliberately refuses buy/sell instructions, target prices, and return promises.

## Operating Context

- Daily use on a Windows desktop, often beside a broker or exchange page.
- Workflows: 总览 → 持仓 → 研判 → 研报; settings for AI, daily review, data/cache, update.
- Holdings are entered manually or imported; quotes are A-share/ETF symbols; valuation is index PE history; technical observations are experimental.
- Reports can be generated deterministically or with an OpenAI-compatible model, saved locally, exported, and re-imported.
- Financial statements are imported as JSON/CSV and validated locally.
- Updates are local-package based: a signed manifest and installer in the app data directory, not a remote service.

## Capabilities and Constraints

- Existing workflows and terminology must be preserved: 总览, 持仓, 研判, AI 额度, 设置, 研报工作台, 证据包, 财报.
- Data: Sina/Tencent kline, Eastmoney (including 10Y CGB public feed; ChinaBond not yet integrated), CSIndex, fund registry, local caches and SQLite.
- All analysis is descriptive; no trade execution, position sizing, target price, or return prediction.
- AI keys and holdings stay local; the UI must not expose stored keys.
- The app must work offline for cached data, local reports, and imported financials.
- No automatic agent, automatic PDF extraction, or backtesting in this scope.

## Brand Commitments

- Name: 拾穗 (Shisui), descriptor 持仓参谋.
- Voice: calm, precise, evidence-first; Chinese product language; no hype, no gamified trading cues.
- The product is a working tool, not a marketing surface.

## Evidence on Hand

- Working app at src/index.html, src/app.js, src/styles.css, src/update-ui.js.
- Existing screenshots under docs/design/before-*.png.
- Existing acceptance reports and packages under docs/acceptance/shisui/ and target/release dist *.
- No customer testimonials, market-performance claims, or external brand assets may be invented.

## Product Principles

1. Orientation before detail: the first screen answers “how is my portfolio, and what changed?”
2. Evidence over assertion: every number carries date, source, and status; gaps are first-class.
3. Calm density: pack useful information without visual noise, and keep the next action obvious.
4. Local trust: privacy, offline behavior, and reversible updates are part of the product, not settings trivia.
5. No advice theater: describe, contextualize, and stop.

## Accessibility & Inclusion

Keyboard access is part of the existing product (Enter/Esc, focus states). Preserve it and improve focus visibility, contrast, and reduced-motion behavior.
