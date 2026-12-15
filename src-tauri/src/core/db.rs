//! Phase 2：嵌入式 SQLite 本地数据底座（`<data_dir>/shisui.db`）。
//!
//! 轻配置仍留 JSON；核心时序与多期财报入 SQLite（WAL 模式、幂等迁移、UPSERT 增量同步）。
//! 严禁以 0 填缺失值：缺失字段一律存 `NULL` 并映射为 `Option::None`。

use crate::core::pack::{self, PackRow};
use crate::core::research::{FinancialReport, FinancialSeries, FinancialValue, FINANCIAL_VERSION};
use crate::core::data::IndexPoint;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

const CURRENT_SCHEMA_VERSION: i64 = 2;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct IndexValuationRow {
    pub index_code: String,
    pub trade_date: String,
    pub pe: Option<f64>,
    pub pb: Option<f64>,
    pub dividend_yield: Option<f64>,
    pub source: String,
    pub fetched_at: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MacroSeriesRow {
    pub indicator: String,
    pub trade_date: String,
    pub value: Option<f64>,
    pub disclosed_at: Option<String>,
    pub source: String,
    pub meta_json: Option<String>,
    pub fetched_at: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct EtfDailyNavRow {
    pub fund_code: String,
    pub trade_date: String,
    pub close: Option<f64>,
    pub amount_yi: Option<f64>,
    pub unit_nav: Option<f64>,
    pub acc_nav: Option<f64>,
    pub is_dividend_day: Option<bool>,
    pub premium_pct: Option<f64>,
    pub source: String,
    pub fetched_at: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SyncWatermark {
    pub dataset: String,
    pub symbol: String,
    pub last_trade_date: Option<String>,
    pub last_sync_at: Option<String>,
    pub active_source: Option<String>,
    pub consecutive_failures: i64,
    pub last_error: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PackImportReport {
    pub pack_id: String,
    pub rows_imported: usize,
    pub datasets: Vec<String>,
    pub skipped_datasets: Vec<String>,
}

pub type IndexValuationPoint = (String, Option<f64>, Option<f64>, Option<f64>);
pub type MacroPointInput<'a> = (&'a str, Option<f64>, Option<&'a str>, Option<&'a str>);

pub struct ShisuiDb {
    conn: Connection,
    data_dir: PathBuf,
}

pub fn db_path_at(data_dir: &Path) -> PathBuf {
    data_dir.join("shisui.db")
}

fn now_iso() -> String {
    crate::core::data::now_cst()
        .format("%Y-%m-%dT%H:%M:%S%:z")
        .to_string()
}

fn opt_finite(v: Option<f64>) -> Option<f64> {
    v.filter(|x| x.is_finite())
}

impl ShisuiDb {
    pub fn open() -> Result<Self, String> {
        Self::open_at(&super::store::data_dir())
    }

    pub fn open_at(data_dir: &Path) -> Result<Self, String> {
        if let Err(e) = std::fs::create_dir_all(data_dir) {
            return Err(format!("创建数据库目录失败：{}：{e}", data_dir.display()));
        }
        let path = db_path_at(data_dir);
        let conn = Connection::open(&path)
            .map_err(|e| format!("打开 SQLite 数据库失败：{}：{e}", path.display()))?;
        conn.execute_batch(
            "
            PRAGMA journal_mode = WAL;
            PRAGMA synchronous = NORMAL;
            PRAGMA foreign_keys = ON;
            PRAGMA busy_timeout = 5000;
            ",
        )
        .map_err(|e| format!("初始化 SQLite PRAGMA 失败：{e}"))?;
        let mut db = Self {
            conn,
            data_dir: data_dir.to_path_buf(),
        };
        db.migrate()?;
        Ok(db)
    }

    #[cfg(test)]
    pub fn journal_mode(&self) -> Result<String, String> {
        self.conn
            .query_row("PRAGMA journal_mode;", [], |row| row.get::<_, String>(0))
            .map_err(|e| format!("查询 journal_mode 失败：{e}"))
    }

    pub fn migrate(&mut self) -> Result<(), String> {
        self.conn
            .execute_batch(
                "CREATE TABLE IF NOT EXISTS schema_migrations (
                    version INTEGER PRIMARY KEY,
                    applied_at TEXT NOT NULL
                );",
            )
            .map_err(|e| format!("创建 schema_migrations 失败：{e}"))?;

        let applied: i64 = self
            .conn
            .query_row(
                "SELECT COALESCE(MAX(version), 0) FROM schema_migrations;",
                [],
                |row| row.get(0),
            )
            .map_err(|e| format!("读取 schema 版本失败：{e}"))?;
        if applied > CURRENT_SCHEMA_VERSION {
            return Err(format!(
                "DATABASE_SCHEMA_TOO_NEW: 数据库 schema v{applied} 高于当前程序支持的 v{CURRENT_SCHEMA_VERSION}；请升级程序，勿用旧版写入。"
            ));
        }
        let had_existing_schema = applied >= 1;

        if applied < 1 {
            let tx = self
                .conn
                .transaction()
                .map_err(|e| format!("开启迁移事务失败：{e}"))?;
            tx.execute_batch(
                "
                CREATE TABLE IF NOT EXISTS index_daily (
                    symbol TEXT NOT NULL,
                    trade_date TEXT NOT NULL,
                    open REAL,
                    high REAL,
                    low REAL,
                    close REAL,
                    volume REAL,
                    amount_yi REAL,
                    price_basis TEXT,
                    source TEXT NOT NULL,
                    fetched_at TEXT NOT NULL,
                    PRIMARY KEY (symbol, trade_date)
                );

                CREATE TABLE IF NOT EXISTS index_valuation (
                    index_code TEXT NOT NULL,
                    trade_date TEXT NOT NULL,
                    pe REAL,
                    pb REAL,
                    dividend_yield REAL,
                    source TEXT NOT NULL,
                    fetched_at TEXT NOT NULL,
                    PRIMARY KEY (index_code, trade_date)
                );

                CREATE TABLE IF NOT EXISTS macro_series (
                    indicator TEXT NOT NULL,
                    trade_date TEXT NOT NULL,
                    value REAL,
                    disclosed_at TEXT,
                    source TEXT NOT NULL,
                    meta_json TEXT,
                    fetched_at TEXT NOT NULL,
                    PRIMARY KEY (indicator, trade_date)
                );

                CREATE TABLE IF NOT EXISTS etf_daily_nav (
                    fund_code TEXT NOT NULL,
                    trade_date TEXT NOT NULL,
                    close REAL,
                    amount_yi REAL,
                    unit_nav REAL,
                    acc_nav REAL,
                    is_dividend_day INTEGER,
                    premium_pct REAL,
                    source TEXT NOT NULL,
                    fetched_at TEXT NOT NULL,
                    PRIMARY KEY (fund_code, trade_date)
                );

                CREATE TABLE IF NOT EXISTS stock_financials (
                    stock_code TEXT NOT NULL,
                    period_end TEXT NOT NULL,
                    report_type TEXT NOT NULL,
                    disclosed_at TEXT NOT NULL,
                    industry TEXT,
                    is_financial_sector INTEGER,
                    revenue REAL,
                    net_profit REAL,
                    ocf REAL,
                    capex REAL,
                    equity REAL,
                    total_liabilities REAL,
                    total_shares REAL,
                    dividend_per_share REAL,
                    roe REAL,
                    source TEXT NOT NULL,
                    fetched_at TEXT NOT NULL,
                    PRIMARY KEY (stock_code, period_end, report_type)
                );
                CREATE INDEX IF NOT EXISTS idx_stock_financials_disclosed
                    ON stock_financials(stock_code, disclosed_at);

                CREATE TABLE IF NOT EXISTS sync_watermark (
                    dataset TEXT NOT NULL,
                    symbol TEXT NOT NULL,
                    last_trade_date TEXT,
                    last_sync_at TEXT,
                    active_source TEXT,
                    consecutive_failures INTEGER NOT NULL DEFAULT 0,
                    last_error TEXT,
                    PRIMARY KEY (dataset, symbol)
                );

                CREATE TABLE IF NOT EXISTS portfolio_ledger (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    code TEXT NOT NULL,
                    trade_date TEXT NOT NULL,
                    action TEXT NOT NULL,
                    shares REAL,
                    price REAL,
                    fee REAL,
                    cash_delta REAL,
                    note TEXT,
                    created_at TEXT NOT NULL
                );
                CREATE INDEX IF NOT EXISTS idx_portfolio_ledger_code_date
                    ON portfolio_ledger(code, trade_date);
                ",
            )
            .map_err(|e| format!("执行 v1 DDL 迁移失败：{e}"))?;
            tx.execute(
                "INSERT OR IGNORE INTO schema_migrations(version, applied_at) VALUES(1, ?1);",
                params![now_iso()],
            )
            .map_err(|e| format!("写入 schema_migrations v1 失败：{e}"))?;
            tx.commit()
                .map_err(|e| format!("提交 v1 迁移事务失败：{e}"))?;
        }

        if applied < 2 {
            // 新库（applied=0）刚建完 v1，无需备份；已有 v1 用户库必须先有一致快照。
            if had_existing_schema {
                self.backup_before_v2()?;
            }
            self.migrate_v2()?;
        }
        Ok(())
    }

    /// v1→v2：单文件一致快照；失败即中止迁移（备份失败时不得继续改写用户库）。
    fn backup_before_v2(&self) -> Result<(), String> {
        let backup = self.data_dir.join("shisui.db.pre-v2.bak");
        if backup.exists() {
            let usable = backup.is_file()
                && std::fs::metadata(&backup).map(|m| m.len() > 0).unwrap_or(false);
            if !usable {
                return Err(format!(
                    "v1→v2 迁移前备份失败：{} 已存在但不是可用的备份文件；已中止迁移",
                    backup.display()
                ));
            }
            return Ok(());
        }
        let backup_text = backup.to_string_lossy().to_string();
        self.conn
            .execute("VACUUM INTO ?1;", params![backup_text])
            .map_err(|e| format!("v1→v2 迁移前 VACUUM INTO 备份失败（已中止迁移）：{e}"))?;
        Ok(())
    }

    /// v2 迁移：stock_financials 主键 (stock_code, period_end)，同期间去重，整行可覆盖。
    fn migrate_v2(&mut self) -> Result<(), String> {
        #[derive(Clone)]
        struct LegacyRow {
            rowid: i64,
            stock_code: String,
            period_end: String,
            disclosed_at: String,
            industry: Option<String>,
            is_financial_sector: Option<i64>,
            revenue: Option<f64>,
            net_profit: Option<f64>,
            ocf: Option<f64>,
            capex: Option<f64>,
            equity: Option<f64>,
            total_liabilities: Option<f64>,
            total_shares: Option<f64>,
            dividend_per_share: Option<f64>,
            roe: Option<f64>,
            source: String,
            fetched_at: String,
        }

        let tx = self
            .conn
            .transaction()
            .map_err(|e| format!("v2 迁移开启事务失败：{e}"))?;
        let rows: Vec<LegacyRow> = {
            let mut stmt = tx
                .prepare(
                    "SELECT rowid, stock_code, period_end, disclosed_at, industry, is_financial_sector,
                            revenue, net_profit, ocf, capex, equity, total_liabilities,
                            total_shares, dividend_per_share, roe, source, fetched_at
                     FROM stock_financials;",
                )
                .map_err(|e| format!("v2 迁移读取旧 stock_financials 失败：{e}"))?;
            let mapped = stmt
                .query_map([], |r| {
                    Ok(LegacyRow {
                        rowid: r.get(0)?,
                        stock_code: r.get(1)?,
                        period_end: r.get(2)?,
                        disclosed_at: r.get(3)?,
                        industry: r.get(4)?,
                        is_financial_sector: r.get(5)?,
                        revenue: r.get(6)?,
                        net_profit: r.get(7)?,
                        ocf: r.get(8)?,
                        capex: r.get(9)?,
                        equity: r.get(10)?,
                        total_liabilities: r.get(11)?,
                        total_shares: r.get(12)?,
                        dividend_per_share: r.get(13)?,
                        roe: r.get(14)?,
                        source: r.get(15)?,
                        fetched_at: r.get(16)?,
                    })
                })
                .map_err(|e| format!("v2 迁移查询旧 stock_financials 失败：{e}"))?;
            mapped
                .collect::<rusqlite::Result<Vec<_>>>()
                .map_err(|e| format!("v2 迁移读取旧 stock_financials 行失败：{e}"))?
        };

        tx.execute_batch(
            "
            CREATE TABLE stock_financials_v2 (
                stock_code TEXT NOT NULL,
                period_end TEXT NOT NULL,
                report_type TEXT NOT NULL CHECK(report_type IN ('annual', 'semi', 'q1', 'q3', 'interim')),
                disclosed_at TEXT NOT NULL DEFAULT '',
                industry TEXT,
                is_financial_sector INTEGER,
                revenue REAL,
                net_profit REAL,
                ocf REAL,
                capex REAL,
                equity REAL,
                total_liabilities REAL,
                total_shares REAL,
                dividend_per_share REAL,
                roe REAL,
                source TEXT NOT NULL,
                fetched_at TEXT NOT NULL,
                PRIMARY KEY (stock_code, period_end)
            );",
        )
        .map_err(|e| format!("v2 迁移创建 stock_financials_v2 失败：{e}"))?;

        // 同一 (stock_code, period_end) 只保留披露版本最新的一行：有效披露日优先于空串，
        // 其次按 disclosed_at、fetched_at、rowid 取最大；旧中文 report_type 不参与胜者选择。
        let rank = |r: &LegacyRow| -> (bool, String, String, i64) {
            (
                !r.disclosed_at.is_empty(),
                r.disclosed_at.clone(),
                r.fetched_at.clone(),
                r.rowid,
            )
        };
        let mut winners: BTreeMap<(String, String), LegacyRow> = BTreeMap::new();
        for row in rows {
            let key = (row.stock_code.clone(), row.period_end.clone());
            match winners.get(&key) {
                Some(prev) if rank(prev) > rank(&row) => {}
                _ => {
                    winners.insert(key, row);
                }
            }
        }

        {
            let mut insert = tx
                .prepare(
                    "INSERT INTO stock_financials_v2 (
                        stock_code, period_end, report_type, disclosed_at, industry, is_financial_sector,
                        revenue, net_profit, ocf, capex, equity, total_liabilities,
                        total_shares, dividend_per_share, roe, source, fetched_at
                     ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17);",
                )
                .map_err(|e| format!("v2 迁移准备插入 stock_financials_v2 失败：{e}"))?;
            for row in winners.values() {
                let report_type = infer_report_type(&row.period_end);
                let mut disclosed_at = row.disclosed_at.clone();
                if disclosed_at == row.period_end {
                    // v1 的 Pack 导入会把缺失披露日回填为报告期末；来源标记已被覆盖，
                    // 无法逐行识别，因此迁移时保守清空，交给 PIV 查询与 live 警告。
                    disclosed_at.clear();
                }
                insert
                    .execute(params![
                        row.stock_code,
                        row.period_end,
                        report_type,
                        disclosed_at,
                        row.industry,
                        row.is_financial_sector,
                        row.revenue,
                        row.net_profit,
                        row.ocf,
                        row.capex,
                        row.equity,
                        row.total_liabilities,
                        row.total_shares,
                        row.dividend_per_share,
                        row.roe,
                        row.source,
                        row.fetched_at,
                    ])
                    .map_err(|e| format!("v2 迁移写入 stock_financials_v2 失败：{e}"))?;
            }
        }
        let migrated: i64 = tx
            .query_row("SELECT COUNT(*) FROM stock_financials_v2;", [], |r| r.get(0))
            .map_err(|e| format!("v2 迁移校验行数失败：{e}"))?;
        if migrated as usize != winners.len() {
            return Err(format!(
                "v2 迁移校验失败：写入 {} 行，期望 {} 行",
                migrated,
                winners.len()
            ));
        }
        tx.execute_batch(
            "DROP TABLE stock_financials;
             ALTER TABLE stock_financials_v2 RENAME TO stock_financials;
             CREATE INDEX IF NOT EXISTS idx_stock_financials_disclosed
                 ON stock_financials(stock_code, disclosed_at);",
        )
        .map_err(|e| format!("v2 迁移替换 stock_financials 表/索引失败：{e}"))?;
        tx.execute(
            "INSERT OR IGNORE INTO schema_migrations(version, applied_at) VALUES(2, ?1);",
            params![now_iso()],
        )
        .map_err(|e| format!("v2 迁移写入 schema_migrations 失败：{e}"))?;
        tx.commit()
            .map_err(|e| format!("v2 迁移提交事务失败：{e}"))?;
        Ok(())
    }



    pub fn is_empty_watermark(&self) -> Result<bool, String> {
        let count: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM sync_watermark;", [], |r| r.get(0))
            .map_err(|e| format!("查询 sync_watermark 失败：{e}"))?;
        Ok(count == 0)
    }

    pub fn upsert_index_daily(
        &mut self,
        symbol: &str,
        rows: &[IndexPoint],
        price_basis: Option<&str>,
        source: &str,
    ) -> Result<usize, String> {
        if rows.is_empty() {
            return Ok(0);
        }
        let fetched_at = now_iso();
        let tx = self
            .conn
            .transaction()
            .map_err(|e| format!("开启 index_daily 事务失败：{e}"))?;
        let mut count = 0usize;
        {
            let mut stmt = tx
                .prepare(
                    "INSERT INTO index_daily
                        (symbol, trade_date, open, high, low, close, volume, amount_yi, price_basis, source, fetched_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
                     ON CONFLICT(symbol, trade_date) DO UPDATE SET
                        open = COALESCE(excluded.open, index_daily.open),
                        high = COALESCE(excluded.high, index_daily.high),
                        low = COALESCE(excluded.low, index_daily.low),
                        close = COALESCE(excluded.close, index_daily.close),
                        volume = COALESCE(excluded.volume, index_daily.volume),
                        amount_yi = COALESCE(excluded.amount_yi, index_daily.amount_yi),
                        price_basis = COALESCE(excluded.price_basis, index_daily.price_basis),
                        source = excluded.source,
                        fetched_at = excluded.fetched_at;",
                )
                .map_err(|e| format!("准备 index_daily UPSERT 失败：{e}"))?;
            for p in rows {
                let date = crate::core::data::normalize_date(&p.date);
                if date.len() != 10 {
                    continue;
                }
                let close = p.close.is_finite().then_some(p.close).filter(|v| *v > 0.0);
                let vol = p.volume.is_finite().then_some(p.volume).filter(|v| *v >= 0.0);
                let row_source = p.provider.as_deref().unwrap_or(source);
                stmt.execute(params![
                    symbol,
                    date,
                    opt_finite(p.open),
                    opt_finite(p.high),
                    opt_finite(p.low),
                    close,
                    vol,
                    opt_finite(p.amount_yi),
                    price_basis,
                    row_source,
                    fetched_at
                ])
                .map_err(|e| format!("写入 index_daily 失败：{e}"))?;
                count += 1;
            }
        }
        tx.commit().map_err(|e| format!("提交 index_daily 事务失败：{e}"))?;
        Ok(count)
    }

    pub fn query_index_daily(
        &self,
        symbol: &str,
        limit_desc: Option<usize>,
    ) -> Result<Vec<IndexPoint>, String> {
        let sql = if limit_desc.is_some() {
            "SELECT trade_date, open, high, low, close, volume, amount_yi, source
             FROM index_daily
             WHERE symbol = ?1
             ORDER BY trade_date DESC
             LIMIT ?2;"
        } else {
            "SELECT trade_date, open, high, low, close, volume, amount_yi, source
             FROM index_daily
             WHERE symbol = ?1
             ORDER BY trade_date ASC;"
        };
        let mut stmt = self.conn.prepare(sql).map_err(|e| format!("准备查询 index_daily 失败：{e}"))?;
        let map_row = |r: &rusqlite::Row<'_>| -> rusqlite::Result<IndexPoint> {
            let close: Option<f64> = r.get(4)?;
            let volume: Option<f64> = r.get(5)?;
            Ok(IndexPoint {
                date: r.get(0)?,
                open: r.get(1)?,
                high: r.get(2)?,
                low: r.get(3)?,
                close: close.unwrap_or(f64::NAN),
                volume: volume.unwrap_or(f64::NAN),
                change_pct: None,
                amount_yi: r.get(6)?,
                provider: r.get::<_, Option<String>>(7)?,
                fallback_reason: None,
            })
        };
        let mut out = Vec::new();
        if let Some(lim) = limit_desc {
            let rows = stmt
                .query_map(params![symbol, lim as i64], map_row)
                .map_err(|e| format!("查询 index_daily 失败：{e}"))?;
            for r in rows {
                let p = r.map_err(|e| format!("读取 index_daily 行失败：{e}"))?;
                if p.close.is_finite() && p.close > 0.0 {
                    out.push(IndexPoint {
                        volume: if p.volume.is_finite() { p.volume } else { 0.0 },
                        ..p
                    });
                }
            }
            out.reverse();
        } else {
            let rows = stmt
                .query_map(params![symbol], map_row)
                .map_err(|e| format!("查询 index_daily 失败：{e}"))?;
            for r in rows {
                let p = r.map_err(|e| format!("读取 index_daily 行失败：{e}"))?;
                if p.close.is_finite() && p.close > 0.0 {
                    out.push(IndexPoint {
                        volume: if p.volume.is_finite() { p.volume } else { 0.0 },
                        ..p
                    });
                }
            }
        }
        Ok(out)
    }

    pub fn upsert_index_valuation(
        &mut self,
        index_code: &str,
        rows: &[IndexValuationPoint],
        source: &str,
    ) -> Result<usize, String> {
        if rows.is_empty() {
            return Ok(0);
        }
        let fetched_at = now_iso();
        let tx = self
            .conn
            .transaction()
            .map_err(|e| format!("开启 index_valuation 事务失败：{e}"))?;
        let mut count = 0usize;
        {
            let mut stmt = tx
                .prepare(
                    "INSERT INTO index_valuation
                        (index_code, trade_date, pe, pb, dividend_yield, source, fetched_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                     ON CONFLICT(index_code, trade_date) DO UPDATE SET
                        pe = COALESCE(excluded.pe, index_valuation.pe),
                        pb = COALESCE(excluded.pb, index_valuation.pb),
                        dividend_yield = COALESCE(excluded.dividend_yield, index_valuation.dividend_yield),
                        source = excluded.source,
                        fetched_at = excluded.fetched_at;",
                )
                .map_err(|e| format!("准备 index_valuation UPSERT 失败：{e}"))?;
            for (raw_date, pe, pb, dy) in rows {
                let date = crate::core::data::normalize_date(raw_date);
                if date.len() != 10 {
                    continue;
                }
                let pe_v = opt_finite(*pe).filter(|v| *v > 0.0);
                let pb_v = opt_finite(*pb).filter(|v| *v > 0.0);
                let dy_v = opt_finite(*dy).filter(|v| *v >= 0.0);
                if pe_v.is_none() && pb_v.is_none() && dy_v.is_none() {
                    continue;
                }
                stmt.execute(params![index_code, date, pe_v, pb_v, dy_v, source, fetched_at])
                    .map_err(|e| format!("写入 index_valuation 失败：{e}"))?;
                count += 1;
            }
        }
        tx.commit().map_err(|e| format!("提交 index_valuation 事务失败：{e}"))?;
        Ok(count)
    }

    pub fn query_index_valuation(
        &self,
        index_code: &str,
    ) -> Result<Vec<IndexValuationRow>, String> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT index_code, trade_date, pe, pb, dividend_yield, source, fetched_at
                 FROM index_valuation
                 WHERE index_code = ?1
                 ORDER BY trade_date ASC;",
            )
            .map_err(|e| format!("准备查询 index_valuation 失败：{e}"))?;
        let rows = stmt
            .query_map(params![index_code], |r| {
                Ok(IndexValuationRow {
                    index_code: r.get(0)?,
                    trade_date: r.get(1)?,
                    pe: r.get(2)?,
                    pb: r.get(3)?,
                    dividend_yield: r.get(4)?,
                    source: r.get(5)?,
                    fetched_at: r.get(6)?,
                })
            })
            .map_err(|e| format!("查询 index_valuation 失败：{e}"))?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|e| format!("读取 index_valuation 行失败：{e}"))
    }

    pub fn upsert_macro_series(
        &mut self,
        indicator: &str,
        rows: &[MacroPointInput<'_>],
        source: &str,
    ) -> Result<usize, String> {
        if rows.is_empty() {
            return Ok(0);
        }
        let fetched_at = now_iso();
        let tx = self
            .conn
            .transaction()
            .map_err(|e| format!("开启 macro_series 事务失败：{e}"))?;
        let mut count = 0usize;
        {
            let mut stmt = tx
                .prepare(
                    "INSERT INTO macro_series
                        (indicator, trade_date, value, disclosed_at, source, meta_json, fetched_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                     ON CONFLICT(indicator, trade_date) DO UPDATE SET
                        value = excluded.value,
                        disclosed_at = COALESCE(excluded.disclosed_at, macro_series.disclosed_at),
                        source = excluded.source,
                        meta_json = COALESCE(excluded.meta_json, macro_series.meta_json),
                        fetched_at = excluded.fetched_at;",
                )
                .map_err(|e| format!("准备 macro_series UPSERT 失败：{e}"))?;
            for (raw_date, val, disclosed_at, meta_json) in rows {
                let date = crate::core::data::normalize_date(raw_date);
                if date.len() != 10 {
                    continue;
                }
                let disc = disclosed_at
                    .map(crate::core::data::normalize_date)
                    .filter(|d| d.len() == 10);
                stmt.execute(params![
                    indicator,
                    date,
                    opt_finite(*val),
                    disc,
                    source,
                    *meta_json,
                    fetched_at
                ])
                .map_err(|e| format!("写入 macro_series 失败：{e}"))?;
                count += 1;
            }
        }
        tx.commit().map_err(|e| format!("提交 macro_series 事务失败：{e}"))?;
        Ok(count)
    }

    pub fn query_macro_series(
        &self,
        indicator: &str,
        eval_date_opt: Option<&str>,
    ) -> Result<Vec<MacroSeriesRow>, String> {
        let mut stmt = if eval_date_opt.is_some() {
            self.conn
                .prepare(
                    "SELECT indicator, trade_date, value, disclosed_at, source, meta_json, fetched_at
                     FROM macro_series
                     WHERE indicator = ?1
                       AND trade_date <= ?2
                       AND (disclosed_at IS NULL OR disclosed_at <= ?2)
                     ORDER BY trade_date ASC;",
                )
        } else {
            self.conn
                .prepare(
                    "SELECT indicator, trade_date, value, disclosed_at, source, meta_json, fetched_at
                     FROM macro_series
                     WHERE indicator = ?1
                     ORDER BY trade_date ASC;",
                )
        }
        .map_err(|e| format!("准备查询 macro_series 失败：{e}"))?;
        let map_row = |r: &rusqlite::Row<'_>| -> rusqlite::Result<MacroSeriesRow> {
            Ok(MacroSeriesRow {
                indicator: r.get(0)?,
                trade_date: r.get(1)?,
                value: r.get(2)?,
                disclosed_at: r.get(3)?,
                source: r.get(4)?,
                meta_json: r.get(5)?,
                fetched_at: r.get(6)?,
            })
        };
        if let Some(eval_d) = eval_date_opt {
            let rows = stmt
                .query_map(params![indicator, eval_d], map_row)
                .map_err(|e| format!("查询 macro_series 失败：{e}"))?;
            rows.collect::<Result<Vec<_>, _>>()
                .map_err(|e| format!("读取 macro_series 行失败：{e}"))
        } else {
            let rows = stmt
                .query_map(params![indicator], map_row)
                .map_err(|e| format!("查询 macro_series 失败：{e}"))?;
            rows.collect::<Result<Vec<_>, _>>()
                .map_err(|e| format!("读取 macro_series 行失败：{e}"))
        }
    }

    pub fn upsert_etf_daily_nav(
        &mut self,
        fund_code: &str,
        rows: &[EtfDailyNavRow],
        source: &str,
    ) -> Result<usize, String> {
        if rows.is_empty() {
            return Ok(0);
        }
        let fetched_at = now_iso();
        let tx = self
            .conn
            .transaction()
            .map_err(|e| format!("开启 etf_daily_nav 事务失败：{e}"))?;
        let mut count = 0usize;
        {
            let mut stmt = tx
                .prepare(
                    "INSERT INTO etf_daily_nav
                        (fund_code, trade_date, close, amount_yi, unit_nav, acc_nav, is_dividend_day, premium_pct, source, fetched_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
                     ON CONFLICT(fund_code, trade_date) DO UPDATE SET
                        close = COALESCE(excluded.close, etf_daily_nav.close),
                        amount_yi = COALESCE(excluded.amount_yi, etf_daily_nav.amount_yi),
                        unit_nav = COALESCE(excluded.unit_nav, etf_daily_nav.unit_nav),
                        acc_nav = COALESCE(excluded.acc_nav, etf_daily_nav.acc_nav),
                        is_dividend_day = COALESCE(excluded.is_dividend_day, etf_daily_nav.is_dividend_day),
                        premium_pct = COALESCE(excluded.premium_pct, etf_daily_nav.premium_pct),
                        source = excluded.source,
                        fetched_at = excluded.fetched_at;",
                )
                .map_err(|e| format!("准备 etf_daily_nav UPSERT 失败：{e}"))?;
            for r in rows {
                let date = crate::core::data::normalize_date(&r.trade_date);
                if date.len() != 10 {
                    continue;
                }
                let div_int: Option<i64> = r.is_dividend_day.map(|b| if b { 1 } else { 0 });
                let row_source = if r.source.trim().is_empty() {
                    source
                } else {
                    r.source.as_str()
                };
                stmt.execute(params![
                    fund_code,
                    date,
                    opt_finite(r.close),
                    opt_finite(r.amount_yi),
                    opt_finite(r.unit_nav),
                    opt_finite(r.acc_nav),
                    div_int,
                    opt_finite(r.premium_pct),
                    row_source,
                    fetched_at
                ])
                .map_err(|e| format!("写入 etf_daily_nav 失败：{e}"))?;
                count += 1;
            }
        }
        tx.commit().map_err(|e| format!("提交 etf_daily_nav 事务失败：{e}"))?;
        Ok(count)
    }

    pub fn query_etf_daily_nav(&self, fund_code: &str) -> Result<Vec<EtfDailyNavRow>, String> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT fund_code, trade_date, close, amount_yi, unit_nav, acc_nav, is_dividend_day, premium_pct, source, fetched_at
                 FROM etf_daily_nav
                 WHERE fund_code = ?1
                 ORDER BY trade_date ASC;",
            )
            .map_err(|e| format!("准备查询 etf_daily_nav 失败：{e}"))?;
        let rows = stmt
            .query_map(params![fund_code], |r| {
                let div_i: Option<i64> = r.get(6)?;
                Ok(EtfDailyNavRow {
                    fund_code: r.get(0)?,
                    trade_date: r.get(1)?,
                    close: r.get(2)?,
                    amount_yi: r.get(3)?,
                    unit_nav: r.get(4)?,
                    acc_nav: r.get(5)?,
                    is_dividend_day: div_i.map(|v| v != 0),
                    premium_pct: r.get(7)?,
                    source: r.get(8)?,
                    fetched_at: r.get(9)?,
                })
            })
            .map_err(|e| format!("查询 etf_daily_nav 失败：{e}"))?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|e| format!("读取 etf_daily_nav 行失败：{e}"))
    }

    pub fn upsert_stock_financials(
        &mut self,
        reports: &[FinancialReport],
        source: &str,
    ) -> Result<usize, String> {
        if reports.is_empty() {
            return Ok(0);
        }
        let fetched_at = now_iso();
        let tx = self
            .conn
            .transaction()
            .map_err(|e| format!("开启 stock_financials 事务失败：{e}"))?;
        let mut count = 0usize;
        {
            let mut stmt = tx
                .prepare(
                    "INSERT INTO stock_financials (
                        stock_code, period_end, report_type, disclosed_at, industry, is_financial_sector,
                        revenue, net_profit, ocf, capex, equity, total_liabilities,
                        total_shares, dividend_per_share, roe, source, fetched_at
                     ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17)
                     ON CONFLICT(stock_code, period_end) DO UPDATE SET
                        report_type = excluded.report_type,
                        disclosed_at = excluded.disclosed_at,
                        industry = excluded.industry,
                        is_financial_sector = excluded.is_financial_sector,
                        revenue = excluded.revenue,
                        net_profit = excluded.net_profit,
                        ocf = excluded.ocf,
                        capex = excluded.capex,
                        equity = excluded.equity,
                        total_liabilities = excluded.total_liabilities,
                        total_shares = excluded.total_shares,
                        dividend_per_share = excluded.dividend_per_share,
                        roe = excluded.roe,
                        source = excluded.source,
                        fetched_at = excluded.fetched_at;",
                )
                .map_err(|e| format!("准备 stock_financials UPSERT 失败：{e}"))?;

            for r in reports {
                if r.code.trim().is_empty() || r.period.trim().is_empty() {
                    continue;
                }
                // report_type 只是按报告期推导的规范枚举，不信任调用方/中文标签；
                // 同期间的修订值通过整行覆盖进入，不再成为额外主键版本。
                let report_type = infer_report_type(r.period.trim());
                let fval = |k: &str| r.fields.get(k).and_then(|v| v.value).filter(|x| x.is_finite());
                let is_fin: Option<i64> = r.is_financial_sector.map(|b| if b { 1 } else { 0 });
                let total_shares = opt_finite(r.total_shares).or_else(|| fval("total_shares"));
                let dps = fval("dividend_per_share").or_else(|| {
                    match (opt_finite(r.dividend_cash), total_shares) {
                        (Some(dc), Some(sh)) if sh > 0.0 => Some(dc / sh),
                        _ => None,
                    }
                });
                let roe = opt_finite(r.roe).or_else(|| fval("roe"));
                stmt.execute(params![
                    r.code.trim(),
                    r.period.trim(),
                    report_type,
                    r.disclosed_at.trim(),
                    r.industry.as_deref(),
                    is_fin,
                    fval("revenue"),
                    fval("net_profit"),
                    fval("operating_cash_flow"),
                    fval("capex"),
                    fval("equity"),
                    fval("total_liabilities"),
                    total_shares,
                    dps,
                    roe,
                    source,
                    fetched_at
                ])
                .map_err(|e| format!("写入 stock_financials 失败：{e}"))?;
                count += 1;
            }
        }
        tx.commit()
            .map_err(|e| format!("提交 stock_financials 事务失败：{e}"))?;
        Ok(count)
    }

    /// 严格时间点查询个股财报：当 `eval_date_opt` 为 `Some` 时强制 `disclosed_at <= eval_date`（严防未来函数）。
    pub fn query_stock_financials(
        &self,
        stock_code: &str,
        eval_date_opt: Option<&str>,
    ) -> Result<FinancialSeries, String> {
        let mut stmt = if eval_date_opt.is_some() {
            self.conn
                .prepare(
                    "SELECT stock_code, period_end, report_type, disclosed_at, industry, is_financial_sector,
                            revenue, net_profit, ocf, capex, equity, total_liabilities,
                            total_shares, dividend_per_share, roe, source
                     FROM stock_financials
                     WHERE stock_code = ?1 AND disclosed_at != '' AND disclosed_at <= ?2
                     ORDER BY period_end ASC, disclosed_at DESC;",
                )
        } else {
            self.conn
                .prepare(
                    "SELECT stock_code, period_end, report_type, disclosed_at, industry, is_financial_sector,
                            revenue, net_profit, ocf, capex, equity, total_liabilities,
                            total_shares, dividend_per_share, roe, source
                     FROM stock_financials
                     WHERE stock_code = ?1
                     ORDER BY period_end ASC, disclosed_at DESC;",
                )
        }
        .map_err(|e| format!("准备查询 stock_financials 失败：{e}"))?;

        let map_row = |r: &rusqlite::Row<'_>| -> rusqlite::Result<FinancialReport> {
            let code: String = r.get(0)?;
            let period: String = r.get(1)?;
            let report_type: String = r.get(2)?;
            let disclosed_at: String = r.get(3)?;
            let industry: Option<String> = r.get(4)?;
            let is_fin_i: Option<i64> = r.get(5)?;
            let is_financial_sector = is_fin_i.map(|v| v != 0);
            let revenue: Option<f64> = r.get(6)?;
            let net_profit: Option<f64> = r.get(7)?;
            let ocf: Option<f64> = r.get(8)?;
            let capex: Option<f64> = r.get(9)?;
            let equity: Option<f64> = r.get(10)?;
            let total_liabilities: Option<f64> = r.get(11)?;
            let total_shares: Option<f64> = r.get(12)?;
            let dividend_per_share: Option<f64> = r.get(13)?;
            let roe: Option<f64> = r.get(14)?;
            let source: String = r.get(15)?;

            let mut fields = BTreeMap::new();
            let mut put = |k: &str, v: Option<f64>| {
                if let Some(val) = v.filter(|x| x.is_finite()) {
                    fields.insert(
                        k.to_string(),
                        FinancialValue {
                            value: Some(val),
                            raw: format!("{val}"),
                            page: None,
                        },
                    );
                }
            };
            put("revenue", revenue);
            put("net_profit", net_profit);
            put("operating_cash_flow", ocf);
            put("capex", capex);
            put("equity", equity);
            put("total_liabilities", total_liabilities);
            put("total_shares", total_shares);
            put("dividend_per_share", dividend_per_share);
            put("roe", roe);

            let dividend_cash = match (dividend_per_share, total_shares) {
                (Some(dps), Some(sh)) if dps.is_finite() && sh.is_finite() => Some(dps * sh),
                _ => None,
            };

            Ok(FinancialReport {
                version: FINANCIAL_VERSION.to_string(),
                code,
                market: String::new(),
                company: String::new(),
                period,
                disclosed_at,
                report_version: report_type,
                currency: "CNY".to_string(),
                unit: "元".to_string(),
                scope: "consolidated".to_string(),
                announcement_url: source,
                normalized: true,
                industry,
                is_financial_sector,
                roe,
                dividend_cash,
                total_shares,
                fields,
                notes: Vec::new(),
            })
        };

        let reports: Vec<FinancialReport> = if let Some(eval_d) = eval_date_opt {
            stmt.query_map(params![stock_code, eval_d], map_row)
                .map_err(|e| format!("查询 stock_financials 失败：{e}"))?
                .collect::<Result<Vec<_>, _>>()
                .map_err(|e| format!("读取 stock_financials 失败：{e}"))?
        } else {
            stmt.query_map(params![stock_code], map_row)
                .map_err(|e| format!("查询 stock_financials 失败：{e}"))?
                .collect::<Result<Vec<_>, _>>()
                .map_err(|e| format!("读取 stock_financials 失败：{e}"))?
        };

        let industry = reports.last().and_then(|r| r.industry.clone());
        let is_financial_sector = reports.last().and_then(|r| r.is_financial_sector);
        Ok(FinancialSeries {
            code: stock_code.to_string(),
            name: String::new(),
            industry,
            is_financial_sector,
            reports,
        })
    }

    pub fn get_watermark(&self, dataset: &str, symbol: &str) -> Result<Option<SyncWatermark>, String> {
        self.conn
            .query_row(
                "SELECT dataset, symbol, last_trade_date, last_sync_at, active_source, consecutive_failures, last_error
                 FROM sync_watermark
                 WHERE dataset = ?1 AND symbol = ?2;",
                params![dataset, symbol],
                |r| {
                    Ok(SyncWatermark {
                        dataset: r.get(0)?,
                        symbol: r.get(1)?,
                        last_trade_date: r.get(2)?,
                        last_sync_at: r.get(3)?,
                        active_source: r.get(4)?,
                        consecutive_failures: r.get(5)?,
                        last_error: r.get(6)?,
                    })
                },
            )
            .optional()
            .map_err(|e| format!("读取 sync_watermark 失败：{e}"))
    }

    pub fn record_sync_success(
        &mut self,
        dataset: &str,
        symbol: &str,
        last_trade_date: Option<&str>,
        active_source: &str,
    ) -> Result<(), String> {
        self.conn
            .execute(
                "INSERT INTO sync_watermark
                    (dataset, symbol, last_trade_date, last_sync_at, active_source, consecutive_failures, last_error)
                 VALUES (?1, ?2, ?3, ?4, ?5, 0, NULL)
                 ON CONFLICT(dataset, symbol) DO UPDATE SET
                    last_trade_date = COALESCE(excluded.last_trade_date, sync_watermark.last_trade_date),
                    last_sync_at = excluded.last_sync_at,
                    active_source = excluded.active_source,
                    consecutive_failures = 0,
                    last_error = NULL;",
                params![dataset, symbol, last_trade_date, now_iso(), active_source],
            )
            .map_err(|e| format!("更新 sync_watermark 成功态失败：{e}"))?;
        Ok(())
    }

    pub fn record_sync_failure(
        &mut self,
        dataset: &str,
        symbol: &str,
        active_source: &str,
        err: &str,
    ) -> Result<(), String> {
        let short_err: String = err.chars().take(400).collect();
        self.conn
            .execute(
                "INSERT INTO sync_watermark
                    (dataset, symbol, last_trade_date, last_sync_at, active_source, consecutive_failures, last_error)
                 VALUES (?1, ?2, NULL, ?3, ?4, 1, ?5)
                 ON CONFLICT(dataset, symbol) DO UPDATE SET
                    last_sync_at = excluded.last_sync_at,
                    active_source = excluded.active_source,
                    consecutive_failures = sync_watermark.consecutive_failures + 1,
                    last_error = excluded.last_error;",
                params![dataset, symbol, now_iso(), active_source, short_err],
            )
            .map_err(|e| format!("更新 sync_watermark 失败态失败：{e}"))?;
        Ok(())
    }

    pub fn list_watermarks(&self) -> Result<Vec<SyncWatermark>, String> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT dataset, symbol, last_trade_date, last_sync_at, active_source, consecutive_failures, last_error
                 FROM sync_watermark
                 ORDER BY dataset ASC, symbol ASC;",
            )
            .map_err(|e| format!("准备查询 list_watermarks 失败：{e}"))?;
        let rows = stmt
            .query_map([], |r| {
                Ok(SyncWatermark {
                    dataset: r.get(0)?,
                    symbol: r.get(1)?,
                    last_trade_date: r.get(2)?,
                    last_sync_at: r.get(3)?,
                    active_source: r.get(4)?,
                    consecutive_failures: r.get(5)?,
                    last_error: r.get(6)?,
                })
            })
            .map_err(|e| format!("查询 list_watermarks 失败：{e}"))?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|e| format!("读取 sync_watermark 行失败：{e}"))
    }
}

pub(crate) fn infer_report_type(period: &str) -> &'static str {
    if period.ends_with("-12-31") {
        "annual"
    } else if period.ends_with("-06-30") {
        "semi"
    } else if period.ends_with("-03-31") {
        "q1"
    } else if period.ends_with("-09-30") {
        "q3"
    } else {
        "interim"
    }
}

fn json_f64(row: &PackRow, key: &str) -> Option<f64> {
    row.data
        .get(key)
        .and_then(|v| v.as_f64())
        .filter(|x| x.is_finite())
}

fn json_str(row: &PackRow, key: &str) -> Option<String> {
    row.data
        .get(key)
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn json_bool(row: &PackRow, key: &str) -> Option<bool> {
    row.data.get(key).and_then(|v| v.as_bool())
}

fn validate_stock_financial_disclosed_at(row: &PackRow, period_end: &str) -> Result<(), String> {
    let context = format!(
        "dataset={} symbol={} period_end={period_end}",
        row.dataset, row.symbol
    );
    let raw = row
        .data
        .get("disclosed_at")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let Some(raw) = raw else {
        return Err(format!(
            "PACK_STOCK_FINANCIALS_DISCLOSED_AT_INVALID: {context} reason=missing"
        ));
    };
    let Ok(disclosed) = chrono::NaiveDate::parse_from_str(raw, "%Y-%m-%d") else {
        return Err(format!(
            "PACK_STOCK_FINANCIALS_DISCLOSED_AT_INVALID: {context} disclosed_at={raw:?} reason=invalid_iso_date"
        ));
    };
    let Ok(period) = chrono::NaiveDate::parse_from_str(period_end, "%Y-%m-%d") else {
        return Err(format!(
            "PACK_STOCK_FINANCIALS_DISCLOSED_AT_INVALID: {context} reason=invalid_period_end"
        ));
    };
    if disclosed < period {
        return Err(format!(
            "PACK_STOCK_FINANCIALS_DISCLOSED_AT_INVALID: {context} disclosed_at={raw} reason=earlier_than_period_end"
        ));
    }
    Ok(())
}

/// Pack v1 → SQLite 离线底库事务导入（全量 UPSERT，重复导入幂等无重复行）。
pub fn import_pack_to_db(pack_dir: &Path, db: &mut ShisuiDb) -> Result<PackImportReport, String> {
    let (manifest, files) = pack::load_pack_from_dir(pack_dir)?;
    // Pack 是不可分割的快照：任一 StockFinancials 的披露日缺失/非法/早于报告期都整包拒绝，
    // 不开启事务、不回填成报告期末（否则会引入前视偏差）。
    for rows in files.values() {
        for row in rows.iter().filter(|r| r.dataset == "StockFinancials") {
            let date = crate::core::data::normalize_date(&row.date);
            if date.len() != 10 {
                continue;
            }
            validate_stock_financial_disclosed_at(row, &date)?;
        }
    }
    let fetched_at = now_iso();
    let tx = db
        .conn
        .transaction()
        .map_err(|e| format!("开启 Pack 导入事务失败：{e}"))?;

    let mut rows_imported = 0usize;
    let mut datasets_set = std::collections::BTreeSet::new();
    let mut skipped_set = std::collections::BTreeSet::new();
    let mut watermarks: BTreeMap<(String, String), (String, String)> = BTreeMap::new();

    for rows in files.values() {
        for row in rows {
            let date = crate::core::data::normalize_date(&row.date);
            if date.len() != 10 {
                continue;
            }
            match row.dataset.as_str() {
                "IndexDaily" => {
                    let close = json_f64(row, "close").filter(|v| *v > 0.0);
                    let volume = json_f64(row, "volume").filter(|v| *v >= 0.0);
                    tx.execute(
                        "INSERT INTO index_daily
                            (symbol, trade_date, open, high, low, close, volume, amount_yi, price_basis, source, fetched_at)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
                         ON CONFLICT(symbol, trade_date) DO UPDATE SET
                            open = COALESCE(excluded.open, index_daily.open),
                            high = COALESCE(excluded.high, index_daily.high),
                            low = COALESCE(excluded.low, index_daily.low),
                            close = COALESCE(excluded.close, index_daily.close),
                            volume = COALESCE(excluded.volume, index_daily.volume),
                            amount_yi = COALESCE(excluded.amount_yi, index_daily.amount_yi),
                            price_basis = COALESCE(excluded.price_basis, index_daily.price_basis),
                            source = excluded.source,
                            fetched_at = excluded.fetched_at;",
                        params![
                            row.symbol,
                            date,
                            json_f64(row, "open"),
                            json_f64(row, "high"),
                            json_f64(row, "low"),
                            close,
                            volume,
                            json_f64(row, "amount_yi"),
                            json_str(row, "price_basis"),
                            row.source,
                            fetched_at
                        ],
                    )
                    .map_err(|e| format!("Pack 导入 index_daily 失败：{e}"))?;
                    rows_imported += 1;
                    datasets_set.insert(row.dataset.clone());
                }
                "IndexPe" | "IndexPb" | "IndexDividend" | "IndexValuation" => {
                    let pe = json_f64(row, "pe").filter(|v| *v > 0.0);
                    let pb = json_f64(row, "pb").filter(|v| *v > 0.0);
                    let dy = json_f64(row, "dividend_yield").filter(|v| *v >= 0.0);
                    tx.execute(
                        "INSERT INTO index_valuation
                            (index_code, trade_date, pe, pb, dividend_yield, source, fetched_at)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                         ON CONFLICT(index_code, trade_date) DO UPDATE SET
                            pe = COALESCE(excluded.pe, index_valuation.pe),
                            pb = COALESCE(excluded.pb, index_valuation.pb),
                            dividend_yield = COALESCE(excluded.dividend_yield, index_valuation.dividend_yield),
                            source = excluded.source,
                            fetched_at = excluded.fetched_at;",
                        params![row.symbol, date, pe, pb, dy, row.source, fetched_at],
                    )
                    .map_err(|e| format!("Pack 导入 index_valuation 失败：{e}"))?;
                    rows_imported += 1;
                    datasets_set.insert(row.dataset.clone());
                }
                "Bond10" | "Breadth" | "Margin" | "AhPremium" => {
                    let (indicator, value, disclosed_at, meta_json) = match row.dataset.as_str() {
                        "Bond10" => ("bond_10y", json_f64(row, "yield"), None, None),
                        "Breadth" => {
                            let adv = json_f64(row, "adv");
                            let dec = json_f64(row, "dec");
                            let ratio = match (adv, dec) {
                                (Some(a), Some(d)) if a + d > 0.0 => Some(a / (a + d)),
                                _ => json_f64(row, "value"),
                            };
                            (
                                "breadth_adv_ratio",
                                ratio,
                                None,
                                serde_json::to_string(&row.data).ok(),
                            )
                        }
                        "Margin" => (
                            "margin_pct_float",
                            json_f64(row, "pct_float"),
                            json_str(row, "as_of"),
                            serde_json::to_string(&row.data).ok(),
                        ),
                        "AhPremium" => ("ah_premium", json_f64(row, "value"), None, None),
                        _ => unreachable!(),
                    };
                    tx.execute(
                        "INSERT INTO macro_series
                            (indicator, trade_date, value, disclosed_at, source, meta_json, fetched_at)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                         ON CONFLICT(indicator, trade_date) DO UPDATE SET
                            value = excluded.value,
                            disclosed_at = COALESCE(excluded.disclosed_at, macro_series.disclosed_at),
                            source = excluded.source,
                            meta_json = COALESCE(excluded.meta_json, macro_series.meta_json),
                            fetched_at = excluded.fetched_at;",
                        params![
                            indicator,
                            date,
                            value,
                            disclosed_at,
                            row.source,
                            meta_json,
                            fetched_at
                        ],
                    )
                    .map_err(|e| format!("Pack 导入 macro_series 失败：{e}"))?;
                    rows_imported += 1;
                    datasets_set.insert(row.dataset.clone());
                }
                "EtfDaily" | "EtfNav" => {
                    let close = json_f64(row, "close").filter(|v| *v > 0.0);
                    let amount_yi = json_f64(row, "amount_yi").filter(|v| *v >= 0.0);
                    let unit_nav = json_f64(row, "unit_nav").filter(|v| *v > 0.0);
                    let acc_nav = json_f64(row, "acc_nav").filter(|v| *v > 0.0);
                    let div_flag = json_bool(row, "is_dividend_day").map(|b| if b { 1i64 } else { 0 });
                    let prem = json_f64(row, "premium_pct");
                    tx.execute(
                        "INSERT INTO etf_daily_nav
                            (fund_code, trade_date, close, amount_yi, unit_nav, acc_nav, is_dividend_day, premium_pct, source, fetched_at)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
                         ON CONFLICT(fund_code, trade_date) DO UPDATE SET
                            close = COALESCE(excluded.close, etf_daily_nav.close),
                            amount_yi = COALESCE(excluded.amount_yi, etf_daily_nav.amount_yi),
                            unit_nav = COALESCE(excluded.unit_nav, etf_daily_nav.unit_nav),
                            acc_nav = COALESCE(excluded.acc_nav, etf_daily_nav.acc_nav),
                            is_dividend_day = COALESCE(excluded.is_dividend_day, etf_daily_nav.is_dividend_day),
                            premium_pct = COALESCE(excluded.premium_pct, etf_daily_nav.premium_pct),
                            source = excluded.source,
                            fetched_at = excluded.fetched_at;",
                        params![
                            row.symbol,
                            date,
                            close,
                            amount_yi,
                            unit_nav,
                            acc_nav,
                            div_flag,
                            prem,
                            row.source,
                            fetched_at
                        ],
                    )
                    .map_err(|e| format!("Pack 导入 etf_daily_nav 失败：{e}"))?;
                    rows_imported += 1;
                    datasets_set.insert(row.dataset.clone());
                }
                "StockFinancials" => {
                    validate_stock_financial_disclosed_at(row, &date)?;
                    let disclosed_at = json_str(row, "disclosed_at").ok_or_else(|| {
                        format!(
                            "PACK_STOCK_FINANCIALS_DISCLOSED_AT_INVALID: dataset={} symbol={} period_end={date} reason=missing",
                            row.dataset, row.symbol
                        )
                    })?;
                    let report_type = infer_report_type(&date);
                    let is_fin = json_bool(row, "is_financial_sector").map(|b| if b { 1i64 } else { 0 });
                    tx.execute(
                        "INSERT INTO stock_financials (
                            stock_code, period_end, report_type, disclosed_at, industry, is_financial_sector,
                            revenue, net_profit, ocf, capex, equity, total_liabilities,
                            total_shares, dividend_per_share, roe, source, fetched_at
                         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17)
                         ON CONFLICT(stock_code, period_end) DO UPDATE SET
                            report_type = excluded.report_type,
                            disclosed_at = excluded.disclosed_at,
                            industry = excluded.industry,
                            is_financial_sector = excluded.is_financial_sector,
                            revenue = excluded.revenue,
                            net_profit = excluded.net_profit,
                            ocf = excluded.ocf,
                            capex = excluded.capex,
                            equity = excluded.equity,
                            total_liabilities = excluded.total_liabilities,
                            total_shares = excluded.total_shares,
                            dividend_per_share = excluded.dividend_per_share,
                            roe = excluded.roe,
                            source = excluded.source,
                            fetched_at = excluded.fetched_at;",
                        params![
                            row.symbol,
                            date,
                            report_type,
                            disclosed_at,
                            json_str(row, "industry"),
                            is_fin,
                            json_f64(row, "revenue"),
                            json_f64(row, "net_profit"),
                            json_f64(row, "ocf"),
                            json_f64(row, "capex"),
                            json_f64(row, "equity"),
                            json_f64(row, "total_liabilities"),
                            json_f64(row, "total_shares"),
                            json_f64(row, "dividend_per_share"),
                            json_f64(row, "roe"),
                            row.source,
                            fetched_at
                        ],
                    )
                    .map_err(|e| format!("Pack 导入 stock_financials 失败：{e}"))?;
                    rows_imported += 1;
                    datasets_set.insert(row.dataset.clone());
                }
                other => {
                    skipped_set.insert(other.to_string());
                    continue;
                }
            }
            let entry = watermarks
                .entry((row.dataset.clone(), row.symbol.clone()))
                .or_insert_with(|| (date.clone(), row.source.clone()));
            if date > entry.0 {
                entry.0 = date;
                entry.1 = row.source.clone();
            }
        }
    }

    for ((dataset, symbol), (last_date, source)) in watermarks {
        tx.execute(
            "INSERT INTO sync_watermark
                (dataset, symbol, last_trade_date, last_sync_at, active_source, consecutive_failures, last_error)
             VALUES (?1, ?2, ?3, ?4, ?5, 0, NULL)
             ON CONFLICT(dataset, symbol) DO UPDATE SET
                last_trade_date = CASE
                    WHEN sync_watermark.last_trade_date IS NULL THEN excluded.last_trade_date
                    WHEN excluded.last_trade_date > sync_watermark.last_trade_date THEN excluded.last_trade_date
                    ELSE sync_watermark.last_trade_date
                END,
                last_sync_at = excluded.last_sync_at,
                active_source = excluded.active_source,
                consecutive_failures = 0,
                last_error = NULL;",
            params![dataset, symbol, last_date, fetched_at, format!("pack:{source}")],
        )
        .map_err(|e| format!("Pack 导入更新 sync_watermark 失败：{e}"))?;
    }

    tx.commit().map_err(|e| format!("提交 Pack 导入事务失败：{e}"))?;
    Ok(PackImportReport {
        pack_id: manifest.pack_id,
        rows_imported,
        datasets: datasets_set.into_iter().collect(),
        skipped_datasets: skipped_set.into_iter().collect(),
    })
}

/// 冷启动空库自动播种：若 `shisui.db` 尚无水位线记录，则从 `<data_dir>/pack` 或可执行文件旁 `seed_pack` 自动导入。
pub fn maybe_seed_db_at(data_dir: &Path) -> Option<PackImportReport> {
    let mut db = ShisuiDb::open_at(data_dir).ok()?;
    if !db.is_empty_watermark().unwrap_or(false) {
        return None;
    }
    let mut candidates = vec![data_dir.join("pack")];
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("seed_pack"));
        }
    }
    for dir in candidates {
        if dir.is_dir() {
            if let Ok(report) = import_pack_to_db(&dir, &mut db) {
                return Some(report);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::pack::{build_pack, PackBuildSpec, PackFileInput};
    use serde_json::{json, Map, Value};

    struct TempDir(PathBuf);
    impl TempDir {
        fn new(tag: &str) -> Self {
            let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("target/test-tmp")
                .join(format!("db-{}-{tag}", std::process::id()));
            let _ = std::fs::remove_dir_all(&p);
            std::fs::create_dir_all(&p).unwrap();
            Self(p)
        }
    }
    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn row_obj(pairs: &[(&str, Value)]) -> Map<String, Value> {
        let mut m = Map::new();
        for (k, v) in pairs {
            m.insert((*k).to_string(), v.clone());
        }
        m
    }

    fn simple_financial(
        period: &str,
        disclosed: &str,
        net_profit: Option<f64>,
        revenue: Option<f64>,
        report_version: &str,
    ) -> FinancialReport {
        let mut fields = BTreeMap::new();
        for (key, value) in [("net_profit", net_profit), ("revenue", revenue)] {
            if let Some(v) = value {
                fields.insert(
                    key.to_string(),
                    FinancialValue {
                        value: Some(v),
                        raw: v.to_string(),
                        page: None,
                    },
                );
            }
        }
        FinancialReport {
            version: FINANCIAL_VERSION.into(),
            code: "600519".into(),
            market: "SH".into(),
            company: "示例公司".into(),
            period: period.into(),
            disclosed_at: disclosed.into(),
            report_version: report_version.into(),
            currency: "CNY".into(),
            unit: "元".into(),
            scope: "consolidated".into(),
            announcement_url: "eastmoney:F10".into(),
            normalized: true,
            industry: Some("白酒".into()),
            is_financial_sector: Some(false),
            roe: None,
            dividend_cash: None,
            total_shares: None,
            fields,
            notes: vec![],
        }
    }

    /// 用旧版 v1 DDL 建一个已有数据的库，供迁移测试使用。
    /// 包含同一报告期的中文/英文 report_type 多行、较新披露版本和一条旧 Pack 回填行（披露日 == 期末）。
    fn seed_v1_financial_db(dir: &TempDir) {
        let conn = Connection::open(dir.0.join("shisui.db")).unwrap();
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             CREATE TABLE schema_migrations (version INTEGER PRIMARY KEY, applied_at TEXT NOT NULL);
             INSERT INTO schema_migrations(version, applied_at) VALUES(1, '2026-12-14T00:00:00+08:00');
             CREATE TABLE stock_financials (
                 stock_code TEXT NOT NULL,
                 period_end TEXT NOT NULL,
                 report_type TEXT NOT NULL,
                 disclosed_at TEXT NOT NULL,
                 industry TEXT,
                 is_financial_sector INTEGER,
                 revenue REAL,
                 net_profit REAL,
                 ocf REAL,
                 capex REAL,
                 equity REAL,
                 total_liabilities REAL,
                 total_shares REAL,
                 dividend_per_share REAL,
                 roe REAL,
                 source TEXT NOT NULL,
                 fetched_at TEXT NOT NULL,
                 PRIMARY KEY (stock_code, period_end, report_type)
             );
             CREATE INDEX idx_stock_financials_disclosed ON stock_financials(stock_code, disclosed_at);",
        )
        .unwrap();
        let insert = |period: &str, report_type: &str, disclosed: &str, net: f64, fetched: &str| {
            conn.execute(
                "INSERT INTO stock_financials (stock_code, period_end, report_type, disclosed_at, industry, is_financial_sector, revenue, net_profit, ocf, capex, equity, total_liabilities, total_shares, dividend_per_share, roe, source, fetched_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17)",
                params![
                    "600519",
                    period,
                    report_type,
                    disclosed,
                    "白酒",
                    0i64,
                    None::<f64>,
                    net,
                    None::<f64>,
                    None::<f64>,
                    None::<f64>,
                    None::<f64>,
                    None::<f64>,
                    None::<f64>,
                    None::<f64>,
                    "eastmoney_f10",
                    fetched,
                ],
            )
            .unwrap();
        };
        insert("2024-12-31", "annual", "2025-04-03", 100.0, "2025-04-03T12:00:00+08:00");
        insert("2024-12-31", "年报", "2025-04-10", 110.0, "2025-04-10T12:00:00+08:00");
        insert("2025-09-30", "q3", "2025-10-20", 200.0, "2025-10-20T12:00:00+08:00");
        insert("2025-09-30", "三季报", "2025-10-30", 210.0, "2025-10-30T12:00:00+08:00");
        // 旧 Pack 的 disclosed_at 被回填为报告期末，v2 迁移必须保守置空。
        insert("2023-12-31", "annual", "2023-12-31", 300.0, "2024-04-01T12:00:00+08:00");
    }

    #[test]
    fn db_opens_wal_and_migrations_are_idempotent() {
        let dir = TempDir::new("wal");
        let mut db = ShisuiDb::open_at(&dir.0).expect("open_at");
        assert!(dir.0.join("shisui.db").is_file());
        assert_eq!(db.journal_mode().unwrap().to_ascii_lowercase(), "wal");
        db.migrate().expect("idempotent migrate 1");
        db.migrate().expect("idempotent migrate 2");

        for table in [
            "index_daily",
            "index_valuation",
            "macro_series",
            "etf_daily_nav",
            "stock_financials",
            "sync_watermark",
            "portfolio_ledger",
            "schema_migrations",
        ] {
            let exists: i64 = db
                .conn
                .query_row(
                    "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name=?1;",
                    params![table],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(exists, 1, "缺少表 {table}");
        }
    }

    #[test]
    fn pack_import_is_transactional_idempotent_and_preserves_nulls() {
        let dir = TempDir::new("pack-import");
        let pack_spec = PackBuildSpec {
            as_of: "2026-12-11".into(),
            scope: "core".into(),
            parent: None,
            gaps: vec![],
            files: vec![
                PackFileInput {
                    dataset: "IndexDaily".into(),
                    symbol: "sh000300".into(),
                    source: "csindex".into(),
                    provider: Some("csindex".into()),
                    fallback_reason: None,
                    conflict_checked: false,
                    rows: vec![
                        PackRow {
                            dataset: "IndexDaily".into(),
                            symbol: "sh000300".into(),
                            date: "2026-12-10".into(),
                            source: "csindex".into(),
                            as_of: "2026-12-10".into(),
                            stale: false,
                            reason: None,
                            data: row_obj(&[("close", json!(3990.0)), ("volume", json!(1000.0))]),
                        },
                        PackRow {
                            dataset: "IndexDaily".into(),
                            symbol: "sh000300".into(),
                            date: "2026-12-11".into(),
                            source: "csindex".into(),
                            as_of: "2026-12-11".into(),
                            stale: false,
                            reason: None,
                            // 故意缺失 amount_yi，必须保持 NULL，不能填 0.0
                            data: row_obj(&[("close", json!(4000.0)), ("volume", json!(1200.0))]),
                        },
                    ],
                },
                PackFileInput {
                    dataset: "Bond10".into(),
                    symbol: "10y".into(),
                    source: "eastmoney".into(),
                    provider: None,
                    fallback_reason: None,
                    conflict_checked: true,
                    rows: vec![PackRow {
                        dataset: "Bond10".into(),
                        symbol: "10y".into(),
                        date: "2026-12-11".into(),
                        source: "eastmoney".into(),
                        as_of: "2026-12-11".into(),
                        stale: false,
                        reason: None,
                        data: row_obj(&[("yield", json!(1.72))]),
                    }],
                },
            ],
        };
        build_pack(&dir.0, &pack_spec).expect("build_pack");

        let mut db = ShisuiDb::open_at(&dir.0).unwrap();
        let rep1 = import_pack_to_db(&dir.0, &mut db).expect("first import");
        assert_eq!(rep1.rows_imported, 3);
        let rep2 = import_pack_to_db(&dir.0, &mut db).expect("second UPSERT import");
        assert_eq!(rep2.rows_imported, 3);

        let points = db.query_index_daily("sh000300", None).unwrap();
        assert_eq!(points.len(), 2, "重复导入不得产生重复行");
        assert!(points[1].amount_yi.is_none(), "缺失成交额必须保持 NULL");

        let macro_rows = db.query_macro_series("bond_10y", None).unwrap();
        assert_eq!(macro_rows.len(), 1);
        assert_eq!(macro_rows[0].value, Some(1.72));
    }

    #[test]
    fn stock_financials_query_strictly_excludes_future_disclosed_at_and_keeps_nulls() {
        let dir = TempDir::new("fin-as-of");
        let mut db = ShisuiDb::open_at(&dir.0).unwrap();

        let make_report = |period: &str, disclosed_at: &str, rev: f64, ocf: Option<f64>| {
            let mut fields = BTreeMap::new();
            fields.insert(
                "revenue".into(),
                FinancialValue {
                    value: Some(rev),
                    raw: rev.to_string(),
                    page: None,
                },
            );
            if let Some(o) = ocf {
                fields.insert(
                    "operating_cash_flow".into(),
                    FinancialValue {
                        value: Some(o),
                        raw: o.to_string(),
                        page: None,
                    },
                );
            }
            FinancialReport {
                version: FINANCIAL_VERSION.into(),
                code: "600519".into(),
                market: "SH".into(),
                company: "贵州茅台".into(),
                period: period.into(),
                disclosed_at: disclosed_at.into(),
                report_version: "annual".into(),
                currency: "CNY".into(),
                unit: "元".into(),
                scope: "consolidated".into(),
                announcement_url: String::new(),
                normalized: true,
                industry: Some("白酒".into()),
                is_financial_sector: Some(false),
                roe: Some(0.28),
                dividend_cash: None,
                total_shares: Some(1_256_000_000.0),
                fields,
                notes: vec![],
            }
        };

        let r2024 = make_report("2024-12-31", "2025-04-02", 170_000_000_000.0, None);
        let r2025 = make_report("2025-12-31", "2026-04-03", 185_000_000_000.0, Some(92_000_000_000.0));
        db.upsert_stock_financials(&[r2024, r2025], "eastmoney_f10")
            .unwrap();

        // eval_date = 2026-03-01：2025 年报披露日为 2026-04-03 > 2026-03-01，必须被严格剔除！
        let point_in_time = db.query_stock_financials("600519", Some("2026-03-01")).unwrap();
        assert_eq!(point_in_time.reports.len(), 1);
        assert_eq!(point_in_time.reports[0].period, "2024-12-31");
        assert!(
            !point_in_time.reports[0].fields.contains_key("operating_cash_flow"),
            "NULL OCF 不得变成 0"
        );

        let full = db.query_stock_financials("600519", Some("2026-05-01")).unwrap();
        assert_eq!(full.reports.len(), 2);
    }

    #[test]
    fn pack_import_rejects_stock_financials_invalid_disclosed_at() {
        let make_spec = |disclosed: Option<Value>| -> PackBuildSpec {
            let mut pairs = vec![("net_profit", json!(100.0))];
            if let Some(v) = disclosed {
                pairs.push(("disclosed_at", v));
            }
            let mut files = vec![PackFileInput {
                dataset: "IndexDaily".into(),
                symbol: "sh000300".into(),
                source: "csindex".into(),
                provider: Some("csindex".into()),
                fallback_reason: None,
                conflict_checked: false,
                rows: vec![PackRow {
                    dataset: "IndexDaily".into(),
                    symbol: "sh000300".into(),
                    date: "2026-12-10".into(),
                    source: "csindex".into(),
                    as_of: "2026-12-10".into(),
                    stale: false,
                    reason: None,
                    data: row_obj(&[("close", json!(3990.0)), ("volume", json!(1000.0))]),
                }],
            }];
            files.push(PackFileInput {
                dataset: "StockFinancials".into(),
                symbol: "600519".into(),
                source: "eastmoney_f10".into(),
                provider: Some("eastmoney_f10".into()),
                fallback_reason: None,
                conflict_checked: false,
                rows: vec![PackRow {
                    dataset: "StockFinancials".into(),
                    symbol: "600519".into(),
                    date: "2025-12-31".into(),
                    source: "eastmoney_f10".into(),
                    as_of: "2026-04-03".into(),
                    stale: false,
                    reason: None,
                    data: row_obj(&pairs),
                }],
            });
            PackBuildSpec {
                as_of: "2026-12-11".into(),
                scope: "core".into(),
                parent: None,
                gaps: vec![],
                files,
            }
        };

        for (tag, disclosed) in [
            ("missing", None),
            ("invalid", Some(json!("2025-02-30"))),
            ("early", Some(json!("2025-12-30"))),
        ] {
            let dir = TempDir::new(&format!("pack-fin-{tag}"));
            build_pack(&dir.0, &make_spec(disclosed)).expect("build_pack");
            let mut db = ShisuiDb::open_at(&dir.0).unwrap();
            let err = import_pack_to_db(&dir.0, &mut db)
                .expect_err("非法 disclosed_at 必须整包拒绝");
            assert!(
                err.contains("PACK_STOCK_FINANCIALS_DISCLOSED_AT_INVALID"),
                "{tag}: {err}"
            );
            assert!(err.contains("600519"), "{tag}: {err}");
            assert!(
                db.query_index_daily("sh000300", None).unwrap().is_empty(),
                "{tag}: 整包拒绝时不得导入 IndexDaily"
            );
            assert!(
                db.query_stock_financials("600519", None)
                    .unwrap()
                    .reports
                    .is_empty(),
                "{tag}: 整包拒绝时不得导入财报"
            );
        }

        let dir = TempDir::new("pack-fin-valid");
        build_pack(&dir.0, &make_spec(Some(json!("2026-04-03")))).expect("build_pack valid");
        let mut db = ShisuiDb::open_at(&dir.0).unwrap();
        let report = import_pack_to_db(&dir.0, &mut db).expect("合法 Pack 应导入");
        assert_eq!(report.rows_imported, 2);
        let series = db
            .query_stock_financials("600519", Some("2026-05-01"))
            .unwrap();
        assert_eq!(series.reports.len(), 1);
        assert_eq!(series.reports[0].disclosed_at, "2026-04-03");
    }

    #[test]
    fn v1_to_v2_migration_dedupes_canonicalizes_and_clears_backfilled_disclosure() {
        let dir = TempDir::new("v2-migrate");
        seed_v1_financial_db(&dir);
        let mut db = ShisuiDb::open_at(&dir.0).expect("v1 -> v2 migration should succeed");

        // 备份是迁移前的一致快照：仍是 v1、包含 5 行旧数据。
        let backup = dir.0.join("shisui.db.pre-v2.bak");
        assert!(backup.is_file(), "v1 -> v2 前必须生成一致备份");
        {
            let bconn = Connection::open(&backup).unwrap();
            let old_count: i64 = bconn
                .query_row("SELECT COUNT(*) FROM stock_financials;", [], |r| r.get(0))
                .unwrap();
            assert_eq!(old_count, 5);
            let old_version: i64 = bconn
                .query_row("SELECT MAX(version) FROM schema_migrations;", [], |r| r.get(0))
                .unwrap();
            assert_eq!(old_version, 1);
        }

        let mut stmt = db
            .conn
            .prepare("PRAGMA table_info(stock_financials);")
            .unwrap();
        let mut pk_cols: Vec<(i64, String)> = stmt
            .query_map([], |r| Ok((r.get::<_, i64>("pk")?, r.get::<_, String>("name")?)))
            .unwrap()
            .map(|r| r.unwrap())
            .filter(|(pk, _)| *pk > 0)
            .collect();
        pk_cols.sort_by_key(|(pk, _)| *pk);
        assert_eq!(
            pk_cols.iter().map(|(_, name)| name.as_str()).collect::<Vec<_>>(),
            vec!["stock_code", "period_end"]
        );
        drop(stmt);

        let mut stmt = db
            .conn
            .prepare("SELECT period_end, report_type, disclosed_at, net_profit FROM stock_financials ORDER BY period_end ASC;")
            .unwrap();
        let rows: Vec<(String, String, String, Option<f64>)> = stmt
            .query_map([], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
            })
            .unwrap()
            .map(|r| r.unwrap())
            .collect();
        assert_eq!(
            rows,
            vec![
                ("2023-12-31".to_string(), "annual".to_string(), String::new(), Some(300.0)),
                ("2024-12-31".to_string(), "annual".to_string(), "2025-04-10".to_string(), Some(110.0)),
                ("2025-09-30".to_string(), "q3".to_string(), "2025-10-30".to_string(), Some(210.0)),
            ]
        );
        drop(stmt);

        let idx_count: i64 = db
            .conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type='index' AND name='idx_stock_financials_disclosed' AND tbl_name='stock_financials';",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(idx_count, 1, "披露日查询索引必须重建");
        let integrity: String = db
            .conn
            .query_row("PRAGMA integrity_check;", [], |r| r.get(0))
            .unwrap();
        assert_eq!(integrity, "ok");
        db.migrate().expect("repeat migrate must be idempotent");
        db.migrate().expect("repeat migrate must be idempotent");
        let versions: Vec<i64> = {
            let mut stmt = db
                .conn
                .prepare("SELECT version FROM schema_migrations ORDER BY version ASC;")
                .unwrap();
            let rows = stmt.query_map([], |r| r.get(0)).unwrap();
            rows.map(|r| r.unwrap()).collect()
        };
        assert_eq!(versions, vec![1, 2]);

        let series = db.query_stock_financials("600519", None).unwrap();
        assert_eq!(series.reports.len(), 3);
        let suspicious = series.reports.iter().find(|r| r.period == "2023-12-31").unwrap();
        assert_eq!(suspicious.disclosed_at, "", "旧 Pack 回填行必须保守置空");
        assert!(db
            .query_stock_financials("600519", Some("2026-01-01"))
            .unwrap()
            .reports
            .iter()
            .all(|r| r.period != "2023-12-31"));
    }

    #[test]
    fn v2_migration_failure_keeps_v1_untouched_and_backup_exists() {
        let dir = TempDir::new("v2-failure");
        seed_v1_financial_db(&dir);
        {
            let conn = Connection::open(dir.0.join("shisui.db")).unwrap();
            conn.execute_batch("CREATE TABLE stock_financials_v2 (blocker TEXT);")
                .unwrap();
        }
        let err = ShisuiDb::open_at(&dir.0)
            .err()
            .expect("v2 migration must fail when stock_financials_v2 cannot be created");
        assert!(err.contains("v2") || err.contains("stock_financials_v2"), "{err}");

        let conn = Connection::open(dir.0.join("shisui.db")).unwrap();
        let rows: i64 = conn
            .query_row("SELECT COUNT(*) FROM stock_financials;", [], |r| r.get(0))
            .unwrap();
        assert_eq!(rows, 5, "失败的迁移不得改动旧表数据");
        let version: i64 = conn
            .query_row("SELECT MAX(version) FROM schema_migrations;", [], |r| r.get(0))
            .unwrap();
        assert_eq!(version, 1, "失败的迁移不得写入 version=2");
        let mut stmt = conn.prepare("PRAGMA table_info(stock_financials);").unwrap();
        let pk_cols: Vec<i64> = stmt
            .query_map([], |r| r.get::<_, i64>("pk"))
            .unwrap()
            .map(|r| r.unwrap())
            .filter(|pk| *pk > 0)
            .collect();
        assert_eq!(pk_cols.len(), 3, "失败后旧表仍是 v1 三列主键");
        assert!(dir.0.join("shisui.db.pre-v2.bak").is_file());
    }

    #[test]
    fn v2_migration_aborts_when_backup_path_is_not_a_file() {
        let dir = TempDir::new("v2-backup-fail");
        seed_v1_financial_db(&dir);
        std::fs::create_dir(dir.0.join("shisui.db.pre-v2.bak")).unwrap();
        let err = ShisuiDb::open_at(&dir.0)
            .err()
            .expect("unusable backup path must abort migration");
        assert!(err.contains("备份"), "{err}");
        let conn = Connection::open(dir.0.join("shisui.db")).unwrap();
        let rows: i64 = conn
            .query_row("SELECT COUNT(*) FROM stock_financials;", [], |r| r.get(0))
            .unwrap();
        assert_eq!(rows, 5, "备份失败时不得迁移旧表");
        let version: i64 = conn
            .query_row("SELECT MAX(version) FROM schema_migrations;", [], |r| r.get(0))
            .unwrap();
        assert_eq!(version, 1);
    }

    #[test]
    fn newer_schema_than_binary_is_rejected() {
        let dir = TempDir::new("schema-too-new");
        {
            let conn = Connection::open(dir.0.join("shisui.db")).unwrap();
            conn.execute_batch(
                "CREATE TABLE schema_migrations (version INTEGER PRIMARY KEY, applied_at TEXT NOT NULL);
                 INSERT INTO schema_migrations(version, applied_at) VALUES(99, '2099-01-01T00:00:00+08:00');",
            )
            .unwrap();
        }
        let err = ShisuiDb::open_at(&dir.0)
            .err()
            .expect("schema newer than binary must error");
        assert!(err.contains("DATABASE_SCHEMA_TOO_NEW"), "{err}");
    }

    #[test]
    fn stock_financials_upsert_replaces_whole_row_and_canonicalizes_report_type() {
        let dir = TempDir::new("fin-upsert");
        let mut db = ShisuiDb::open_at(&dir.0).unwrap();
        let first = simple_financial("2024-12-31", "2025-04-03", Some(100.0), Some(500.0), "annual");
        let interim = simple_financial("2025-09-30", "2025-10-30", Some(50.0), None, "三季报");
        assert_eq!(
            db.upsert_stock_financials(&[first, interim], "eastmoney_f10").unwrap(),
            2
        );
        let second = simple_financial("2024-12-31", "2025-04-10", None, Some(600.0), "annual");
        db.upsert_stock_financials(&[second], "eastmoney_f10").unwrap();

        let series = db.query_stock_financials("600519", None).unwrap();
        assert_eq!(series.reports.len(), 2, "同一报告期只能保留一行");
        let annual = series.reports.iter().find(|r| r.period == "2024-12-31").unwrap();
        assert_eq!(annual.report_version, "annual");
        assert_eq!(annual.disclosed_at, "2025-04-10");
        assert_eq!(
            annual.fields.get("revenue").and_then(|v| v.value),
            Some(600.0)
        );
        assert!(
            !annual.fields.contains_key("net_profit"),
            "整行覆盖：新版本缺失字段不得通过 COALESCE 残留旧值"
        );
        let q3 = series.reports.iter().find(|r| r.period == "2025-09-30").unwrap();
        assert_eq!(q3.report_version, "q3", "中文标签不得成为 report_type");
    }
}
