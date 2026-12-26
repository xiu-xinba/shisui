use crate::core::research as R;
use serde_json::Value;
use sha2::{Digest, Sha256};

const MAX_PATH_ID_LEN: usize = 128;
const MAX_LOCAL_JSON_BYTES: u64 = 4 * 1024 * 1024;

fn read_bounded_json_file(path: &std::path::Path, limit: u64, label: &str) -> Result<String, String> {
    let meta = std::fs::symlink_metadata(path).map_err(|e| format!("读取{label}元信息失败：{e}"))?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x0400 != 0 {
            return Err(format!("{label}路径为重解析点/符号链接，拒绝读取"));
        }
    }
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Err(format!("{label}路径不是普通文件，拒绝读取"));
    }
    if meta.len() > limit {
        return Err(format!("{label}文件超过 {} 字节上限，拒绝读取", limit));
    }
    std::fs::read_to_string(path).map_err(|e| format!("读取{label}失败：{e}"))
}

fn reports_dir() -> std::path::PathBuf { crate::core::store::data_dir().join("reports").join("research") }
fn financials_dir() -> std::path::PathBuf { crate::core::store::data_dir().join("financials") }
fn exports_dir() -> std::path::PathBuf { crate::core::store::data_dir().join("exports") }

/// 本地派生文件 ID：前缀 + 时间戳 + 快照内容哈希；不直接使用导入的 snapshot.id 拼路径。
fn local_derived_id(prefix: &str, snapshot: &R::EvidenceSnapshot) -> Result<String, String> {
    let payload = serde_json::to_vec(snapshot).map_err(|e| format!("快照序列化失败：{e}"))?;
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let mut hasher = Sha256::new();
    hasher.update(payload);
    hasher.update(prefix.as_bytes());
    hasher.update(nanos.to_string().as_bytes());
    hasher.update(std::process::id().to_string().as_bytes());
    let digest = hasher.finalize();
    let hex: String = digest.iter().take(8).map(|b| format!("{b:02x}")).collect();
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S").to_string();
    Ok(format!("{prefix}-{stamp}-{hex}"))
}

/// 进入路径的 ID 只允许 ASCII 字母/数字/`-`/`_`；拒绝 `/`、`\`、`.`、盘符与越界。
fn validate_path_id(id: &str) -> Result<(), String> {
    let ok = !id.is_empty()
        && id.len() <= MAX_PATH_ID_LEN
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    if ok {
        Ok(())
    } else {
        Err("非法研报 id：只允许字母/数字/短横线/下划线，且长度不超过 128".into())
    }
}

fn assert_candidate_path_inside(dir: &std::path::Path, path: &std::path::Path, label: &str) -> Result<(), String> {
    let dir_canon = dir
        .canonicalize()
        .map_err(|e| format!("{label} 目录不可用：{e}"))?;
    let parent = path.parent().ok_or_else(|| format!("{label} 路径无效"))?;
    let parent_canon = parent
        .canonicalize()
        .map_err(|e| format!("{label} 路径不可用：{e}"))?;
    if !parent_canon.starts_with(&dir_canon) {
        return Err(format!("{label} 路径越界：{}", path.display()));
    }
    Ok(())
}

fn assert_written_path_inside(dir: &std::path::Path, path: &std::path::Path, label: &str) -> Result<(), String> {
    let dir_canon = dir
        .canonicalize()
        .map_err(|e| format!("{label} 目录不可用：{e}"))?;
    let written = path
        .canonicalize()
        .map_err(|e| format!("{label} 写入后不可访问：{e}"))?;
    if !written.starts_with(&dir_canon) {
        return Err(format!("{label} 路径越界：{}", written.display()));
    }
    Ok(())
}

/// 生成 / 保存 / 导出 / 导入共用的研报门槛：校验错误非空一律拒绝。
fn ensure_bundle_valid(bundle: &mut R::ResearchBundle) -> Result<(), String> {
    R::validate_report(&mut bundle.report, &bundle.snapshot);
    if bundle.report.validation_errors.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "研报校验未通过：{}",
            bundle.report.validation_errors.join("；")
        ))
    }
}

/// 生成入口的最终包装；AI/本地模板都必须经过同一门槛。
fn bundle_from_report(report: R::ResearchReport, snapshot: R::EvidenceSnapshot) -> Result<R::ResearchBundle, String> {
    let mut bundle = R::ResearchBundle { report, snapshot };
    ensure_bundle_valid(&mut bundle)?;
    Ok(bundle)
}

#[tauri::command]
pub fn build_research_snapshot(
    scope: String,
    market: Option<Value>,
    holdings: Option<Vec<Value>>,
    financial: Option<R::FinancialReport>,
) -> Result<R::EvidenceSnapshot, String> {
    if scope == "stock" {
        if let Some(ref f) = financial {
            let mut normalized_f = f.clone();
            R::normalize_financial(&mut normalized_f)?;
            if let Ok(mut series) = load_financial_series(&normalized_f.code) {
                if !series.reports.iter().any(|r| r.period == normalized_f.period) {
                    series.reports.push(normalized_f.clone());
                }
                if series.reports.len() >= 2 {
                    let default_eval = crate::core::data::now_cst().format("%Y-%m-%d").to_string();
                    let eval_date = market
                        .as_ref()
                        .and_then(|m| m.pointer("/review/eval_date").or_else(|| m.get("date")))
                        .and_then(|x| x.as_str())
                        .filter(|s| !s.trim().is_empty())
                        .or_else(|| (!normalized_f.disclosed_at.trim().is_empty()).then_some(normalized_f.disclosed_at.as_str()))
                        .unwrap_or(&default_eval);
                    let quote = market.as_ref().and_then(|m| m.get("quote"));
                    let mut snap = R::build_stock_series_snapshot(&series, eval_date, false, quote)?;
                    snap.pack_id = market
                        .as_ref()
                        .and_then(|m| m.get("pack_id"))
                        .and_then(|v| v.as_str())
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(ToOwned::to_owned);
                    snap.pack_hash = market
                        .as_ref()
                        .and_then(|m| m.get("pack_hash"))
                        .and_then(|v| v.as_str())
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(ToOwned::to_owned);
                    return Ok(snap);
                }
            }
        }
    }
    R::build_snapshot(&scope, market, holdings.unwrap_or_default(), financial)
}

fn strip_fence(text: &str) -> &str {
    let fence = "\u{60}\u{60}\u{60}";
    let t = text.trim();
    if t.starts_with(fence) {
        let body = t.trim_start_matches("\u{60}\u{60}\u{60}json").trim_start_matches("\u{60}\u{60}\u{60}JSON").trim_start_matches(fence);
        return body.trim_end_matches(fence).trim();
    }
    t
}

fn ai_report(text: &str, snapshot: &R::EvidenceSnapshot) -> Option<R::ResearchReport> {
    let raw = strip_fence(text);
    let start = raw.find('{')?;
    let end = raw.rfind('}')?;
    let slice = raw.get(start..=end)?;
    let v: Value = serde_json::from_str(slice).ok()?;
    let mut findings = Vec::new();
    if let Some(arr) = v.get("findings").and_then(|x| x.as_array()) {
        for f in arr {
            let text = f.get("text").and_then(|x| x.as_str()).unwrap_or("").trim().to_string();
            if text.is_empty() { continue; }
            let ids = f.get("evidence_ids").and_then(|x| x.as_array())
                .map(|a| a.iter().filter_map(|x| x.as_str()).map(|x| x.to_string()).collect())
                .unwrap_or_default();
            findings.push(R::ReportFinding { text, evidence_ids: ids });
        }
    }
    if findings.is_empty() { return None; }
    let strings = |key: &str| -> Vec<String> {
        v.get(key).and_then(|x| x.as_array())
            .map(|a| a.iter().filter_map(|x| x.as_str()).map(|x| x.to_string()).collect())
            .unwrap_or_default()
    };
    let mut report = R::ResearchReport {
        report_version: R::REPORT_VERSION.into(),
        snapshot_id: snapshot.id.clone(),
        scope: snapshot.scope.clone(),
        generated_at: chrono::Local::now().format("%Y-%m-%dT%H:%M:%S%:z").to_string(),
        mode: "ai".into(),
        title: v.get("title").and_then(|x| x.as_str()).unwrap_or("拾穗研报").to_string(),
        overview: v.get("overview").and_then(|x| x.as_str()).unwrap_or("").to_string(),
        findings,
        references: vec![],
        contradictions: strings("contradictions"),
        gaps: { let mut g = strings("gaps"); g.extend(snapshot.gaps.clone()); g.sort(); g.dedup(); g },
        checklist: strings("checklist"),
        disclaimer: "本报告只整理公开证据与缺口，不构成投资建议；不提供交易指令、价位或收益承诺。".into(),
        validation_errors: vec![],
        degradation_reason: None,
    };
    R::validate_report(&mut report, snapshot);
    Some(report)
}

fn degraded_report(snapshot: &R::EvidenceSnapshot, reason: String) -> R::ResearchReport {
    let mut report = R::deterministic_report(snapshot);
    report.mode = "ai_degraded".into();
    report.degradation_reason = Some(reason);
    report
}

/// AI 结果到研报的唯一降级路径；原因写入独立字段，不混入阻断性校验错误。
fn report_from_ai_result(ai: Result<String, String>, snapshot: &R::EvidenceSnapshot) -> R::ResearchReport {
    match ai {
        Ok(text) => ai_report(&text, snapshot).unwrap_or_else(|| {
            degraded_report(snapshot, "AI 返回不是合法研报结构，已降级为本地模板".into())
        }),
        Err(e) => degraded_report(snapshot, format!("AI 请求失败：{e}")),
    }
}

#[tauri::command]
pub async fn generate_research_report(snapshot: R::EvidenceSnapshot, scope: String) -> Result<R::ResearchBundle, String> {
    if scope != snapshot.scope { return Err("研报范围与快照范围不一致".into()); }
    let cfg = super::ai_providers::active_or_default();
    let report = if cfg.api_key.trim().is_empty() || cfg.base_url.trim().is_empty() || cfg.model.trim().is_empty() {
        R::deterministic_report(&snapshot)
    } else {
        let allowed: Vec<&str> = snapshot.items.iter().map(|i| i.id.as_str()).collect();
        let payload = serde_json::to_string(&snapshot).map_err(|e| e.to_string())?;
        let prompt = format!("你是拾穗研报助手。只解释下面的冻结证据，不得新增数据。允许引用 id：{}。返回严格 JSON：title,overview,findings:[{{text,evidence_ids}}],contradictions,gaps,checklist；禁止买入/卖出/加仓/减仓/目标价/收益预测/保证收益。证据：{}", allowed.join(", "), payload);
        let cfg2 = cfg.clone();
        let ai = tauri::async_runtime::spawn_blocking(move || crate::ai_request(&prompt, &cfg2.base_url, &cfg2.api_key, &cfg2.model)).await.map_err(|e| e.to_string())?;
        report_from_ai_result(ai, &snapshot)
    };
    bundle_from_report(report, snapshot)
}

#[tauri::command]
pub fn save_research_bundle(bundle: R::ResearchBundle) -> Result<String, String> {
    let mut bundle = bundle;
    ensure_bundle_valid(&mut bundle)?;
    let dir = reports_dir();
    let path = save_research_bundle_in(&dir, &mut bundle)?;
    Ok(path.to_string_lossy().to_string())
}

fn save_research_bundle_in(dir: &std::path::Path, bundle: &mut R::ResearchBundle) -> Result<std::path::PathBuf, String> {
    ensure_bundle_valid(bundle)?;
    std::fs::create_dir_all(dir).map_err(|e| format!("创建研报目录失败：{e}"))?;
    let id = local_derived_id("research", &bundle.snapshot)?;
    validate_path_id(&id)?;
    let path = dir.join(format!("{id}.json"));
    assert_candidate_path_inside(dir, &path, "研报")?;
    let json = serde_json::to_string_pretty(bundle).map_err(|e| e.to_string())?;
    crate::core::store::write_atomic(&path, json.as_bytes()).map_err(|e| format!("保存研报失败：{e:#}"))?;
    assert_written_path_inside(dir, &path, "研报")?;
    let md_path = dir.join(format!("{id}.md"));
    assert_candidate_path_inside(dir, &md_path, "研报")?;
    let md = R::report_markdown(&bundle.report, &bundle.snapshot);
    crate::core::store::write_atomic(&md_path, md.as_bytes())
        .map_err(|e| format!("保存研报 Markdown 失败：{e:#}"))?;
    assert_written_path_inside(dir, &md_path, "研报")?;
    Ok(path)
}

#[tauri::command]
pub fn list_research_reports() -> Result<Vec<Value>, String> {
    let dir = reports_dir();
    let mut out = Vec::new();
    if let Ok(rd) = std::fs::read_dir(&dir) {
        for e in rd.flatten() {
            let p = e.path();
            if p.extension().and_then(|x| x.to_str()) != Some("json") { continue; }
            if let Ok(text) = read_bounded_json_file(&p, MAX_LOCAL_JSON_BYTES, "研报") {
                if let Ok(b) = serde_json::from_str::<R::ResearchBundle>(&text) {
                    out.push(serde_json::json!({
                        "id": p.file_stem().and_then(|x| x.to_str()).unwrap_or(""),
                        "snapshot_id": b.snapshot.id,
                        "scope": b.report.scope,
                        "title": b.report.title,
                        "generated_at": b.report.generated_at,
                        "mode": b.report.mode,
                        "path": p.to_string_lossy()
                    }));
                }
            }
        }
    }
    out.sort_by(|a, b| b["generated_at"].as_str().cmp(&a["generated_at"].as_str()));
    Ok(out)
}

#[tauri::command]
pub fn load_research_bundle(id: String) -> Result<R::ResearchBundle, String> {
    load_research_bundle_in(&reports_dir(), &id)
}

fn load_research_bundle_in(dir: &std::path::Path, id: &str) -> Result<R::ResearchBundle, String> {
    validate_path_id(id)?;
    let path = dir.join(format!("{id}.json"));
    assert_candidate_path_inside(dir, &path, "研报")?;
    assert_written_path_inside(dir, &path, "研报")?;
    let text = read_bounded_json_file(&path, MAX_LOCAL_JSON_BYTES, "研报")?;
    serde_json::from_str(&text).map_err(|e| format!("研报解析失败：{e}"))
}

#[tauri::command]
pub fn export_research_bundle(bundle: R::ResearchBundle) -> Result<Vec<String>, String> {
    let mut bundle = bundle;
    ensure_bundle_valid(&mut bundle)?;
    let dir = exports_dir();
    let paths = export_research_bundle_in(&dir, &mut bundle)?;
    Ok(paths.into_iter().map(|p| p.to_string_lossy().to_string()).collect())
}

fn export_research_bundle_in(dir: &std::path::Path, bundle: &mut R::ResearchBundle) -> Result<Vec<std::path::PathBuf>, String> {
    ensure_bundle_valid(bundle)?;
    std::fs::create_dir_all(dir).map_err(|e| format!("创建导出目录失败：{e}"))?;
    let id = local_derived_id("report", &bundle.snapshot)?;
    validate_path_id(&id)?;
    let json_path = dir.join(format!("{id}.json"));
    let md_path = dir.join(format!("{id}.md"));
    assert_candidate_path_inside(dir, &json_path, "导出")?;
    assert_candidate_path_inside(dir, &md_path, "导出")?;
    let json = serde_json::to_string_pretty(bundle).map_err(|e| e.to_string())?;
    crate::core::store::write_atomic(&json_path, json.as_bytes()).map_err(|e| format!("导出 JSON 失败：{e:#}"))?;
    assert_written_path_inside(dir, &json_path, "导出")?;
    let md = R::report_markdown(&bundle.report, &bundle.snapshot);
    crate::core::store::write_atomic(&md_path, md.as_bytes()).map_err(|e| format!("导出 Markdown 失败：{e:#}"))?;
    assert_written_path_inside(dir, &md_path, "导出")?;
    Ok(vec![json_path, md_path])
}

#[tauri::command]
pub fn export_evidence_pack(snapshot: R::EvidenceSnapshot) -> Result<String, String> {
    let dir = exports_dir();
    let path = export_evidence_pack_in(&dir, &snapshot)?;
    Ok(path.to_string_lossy().to_string())
}

fn export_evidence_pack_in(dir: &std::path::Path, snapshot: &R::EvidenceSnapshot) -> Result<std::path::PathBuf, String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("创建导出目录失败：{e}"))?;
    let id = local_derived_id("evidence", snapshot)?;
    validate_path_id(&id)?;
    let path = dir.join(format!("{id}.json"));
    assert_candidate_path_inside(dir, &path, "证据包")?;
    let text = serde_json::to_string_pretty(snapshot).map_err(|e| e.to_string())?;
    crate::core::store::write_atomic(&path, text.as_bytes()).map_err(|e| format!("导出证据包失败：{e:#}"))?;
    assert_written_path_inside(dir, &path, "证据包")?;
    Ok(path)
}

#[tauri::command]
pub fn import_research_bundle(text: String) -> Result<R::ResearchBundle, String> {
    if text.len() > 4 * 1024 * 1024 { return Err("研报文件超过 4MB，拒绝导入".into()); }
    let mut bundle: R::ResearchBundle = serde_json::from_str(&text).map_err(|e| format!("研报 JSON 解析失败：{e}"))?;
    ensure_bundle_valid(&mut bundle).map_err(|e| format!("研报引用校验失败：{e}"))?;
    Ok(bundle)
}

#[tauri::command]
pub fn parse_financial_text(text: String, format: String) -> Result<Value, String> {
    if text.len() > 2 * 1024 * 1024 { return Err("财报文件超过 2MB，拒绝导入".into()); }
    let f = if format.eq_ignore_ascii_case("csv") { R::parse_financial_csv(&text)? } else { R::parse_financial_json(&text)? };
    let m = R::compute_financials(&f);
    Ok(serde_json::json!({ "report": f, "metrics": m }))
}

#[tauri::command]
pub fn save_financial_report(mut report: R::FinancialReport) -> Result<String, String> {
    let dir = financials_dir();
    let path = save_financial_report_in(&dir, &mut report)?;
    let mut db = crate::core::db::ShisuiDb::open()
        .map_err(|e| format!("财报文件已保存（{}），但打开数据库失败：{e}", path.display()))?;
    db.upsert_stock_financials(&[report], "manual_import")
        .map_err(|e| format!("财报文件已保存（{}），但写入数据库失败：{e}", path.display()))?;
    Ok(path.to_string_lossy().to_string())
}

pub async fn fetch_stock_financials(code: String, years: Option<u8>) -> Result<Value, String> {
    let res = tokio::task::spawn_blocking(move || {
        crate::core::financial_fetch::fetch_stock_financials(&code, years)
    })
    .await
    .map_err(|e| format!("财报拉取线程异常退出：{e}"))??;
    serde_json::to_value(res).map_err(|e| format!("序列化财报响应失败：{e}"))
}

fn save_financial_report_in(
    dir: &std::path::Path,
    report: &mut R::FinancialReport,
) -> Result<std::path::PathBuf, String> {
    R::normalize_financial(report)?;
    let file_id = format!("{}-{}", report.code, report.period);
    validate_path_id(&file_id)?;
    std::fs::create_dir_all(dir).map_err(|e| format!("创建财报目录失败：{e}"))?;
    let path = dir.join(format!("{file_id}.json"));
    assert_candidate_path_inside(dir, &path, "财报")?;
    let text = serde_json::to_string_pretty(report).map_err(|e| e.to_string())?;
    crate::core::store::write_atomic(&path, text.as_bytes())
        .map_err(|e| format!("保存财报失败：{e:#}"))?;
    assert_written_path_inside(dir, &path, "财报")?;
    Ok(path)
}

#[tauri::command]
pub fn list_financial_reports() -> Result<Vec<R::FinancialReport>, String> {
    let dir = financials_dir();
    let mut out = Vec::new();
    if let Ok(rd) = std::fs::read_dir(&dir) {
        for e in rd.flatten() {
            let p = e.path();
            if p.extension().and_then(|x| x.to_str()) != Some("json") { continue; }
            if let Ok(text) = read_bounded_json_file(&p, 2 * 1024 * 1024, "财报") {
                if let Ok(f) = serde_json::from_str::<R::FinancialReport>(&text) { out.push(f); }
            }
        }
    }
    out.sort_by(|a, b| b.period.cmp(&a.period));
    Ok(out)
}

/// 按股票代码加载并聚合全部已保存的多期财报序列（按 period 升序）。
pub fn load_financial_series_in(
    dir: &std::path::Path,
    code: &str,
) -> Result<R::FinancialSeries, String> {
    validate_path_id(code)?;
    let mut reports = Vec::new();
    if let Ok(rd) = std::fs::read_dir(dir) {
        for e in rd.flatten() {
            let p = e.path();
            if p.extension().and_then(|x| x.to_str()) != Some("json") {
                continue;
            }
            if let Ok(text) = read_bounded_json_file(&p, 2 * 1024 * 1024, "财报") {
                if let Ok(f) = serde_json::from_str::<R::FinancialReport>(&text) {
                    if f.code == code {
                        reports.push(f);
                    }
                }
            }
        }
    }
    reports.sort_by(|a, b| a.period.cmp(&b.period));
    let latest = reports.last();
    Ok(R::FinancialSeries {
        code: code.to_string(),
        name: latest.map(|r| r.company.clone()).unwrap_or_default(),
        industry: latest.and_then(|r| r.industry.clone()),
        is_financial_sector: latest.and_then(|r| r.is_financial_sector),
        reports,
    })
}

fn merge_financial_reports_prefer_newer(
    db_reports: Vec<R::FinancialReport>,
    file_reports: Vec<R::FinancialReport>,
) -> Vec<R::FinancialReport> {
    let mut by_period: std::collections::BTreeMap<String, R::FinancialReport> =
        std::collections::BTreeMap::new();
    for r in db_reports {
        by_period.insert(r.period.clone(), r);
    }
    for r in file_reports {
        match by_period.get(&r.period) {
            Some(existing) if !existing.disclosed_at.is_empty()
                && (r.disclosed_at.is_empty() || r.disclosed_at < existing.disclosed_at) => {}
            _ => {
                by_period.insert(r.period.clone(), r);
            }
        }
    }
    by_period.into_values().collect()
}

pub fn load_financial_series(code: &str) -> Result<R::FinancialSeries, String> {
    let mut file_series = load_financial_series_in(&financials_dir(), code)?;
    if let Ok(db) = crate::core::db::ShisuiDb::open() {
        if let Ok(db_series) = db.query_stock_financials(code, None) {
            if !db_series.reports.is_empty() {
                file_series.reports =
                    merge_financial_reports_prefer_newer(db_series.reports, file_series.reports);
                if let Some(last) = file_series.reports.last() {
                    if file_series.name.is_empty() {
                        file_series.name = last.company.clone();
                    }
                    if file_series.industry.is_none() {
                        file_series.industry = last.industry.clone();
                    }
                    if file_series.is_financial_sector.is_none() {
                        file_series.is_financial_sector = last.is_financial_sector;
                    }
                }
            }
        }
    }
    Ok(file_series)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn market_snapshot() -> R::EvidenceSnapshot {
        R::build_snapshot(
            "market",
            Some(serde_json::json!({
                "review": {"eval_date":"2026-11-20","pe":[{"index_code":"000300","name":"沪深300","pe":12.5,"pct":0.25,"status":"available","reason":"OK","as_of":"2026-11-20","sample":500,"window_start":"2021-11-20","window_end":"2026-11-20"}],"dividend_spread":{"value":0.5,"status":"available","reason":"OK","as_of":"2026-11-20"},"earnings_spread":{"value":7.5,"status":"available","reason":"OK","as_of":"2026-11-20"}},
                "temperature": 50.0,
                "adv": 2000,
                "dec": 2000,
                "vol_pct": 0.5,
                "spread20": 0.01
            })),
            vec![],
            None,
        )
        .expect("测试快照应可构建")
    }

    fn make_bundle() -> R::ResearchBundle {
        let snapshot = market_snapshot();
        R::ResearchBundle {
            report: R::deterministic_report(&snapshot),
            snapshot,
        }
    }

    fn first_evidence_id(snapshot: &R::EvidenceSnapshot) -> String {
        snapshot.items.first().expect("有证据").id.clone()
    }

    fn ai_ok_text(ids: &[&str], title: &str, checklist: &[&str]) -> String {
        serde_json::json!({
            "title": title,
            "overview": "基于冻结证据的摘要。",
            "findings": [{"text": "证据观察", "evidence_ids": ids}],
            "contradictions": [],
            "gaps": [],
            "checklist": checklist
        })
        .to_string()
    }

    fn scratch(tag: &str) -> std::path::PathBuf {
        let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target/test-tmp")
            .join(format!("research-cmd-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("创建研报测试目录");
        dir
    }

    fn assert_no_files(dir: &std::path::Path) {
        let count = std::fs::read_dir(dir).map(|rd| rd.flatten().count()).unwrap_or(0);
        assert_eq!(count, 0, "校验失败后不得写文件");
    }

    #[test]
    fn generate_gate_rejects_invalid_snapshot_id_and_banned_text() {
        let mut invalid_id = make_bundle();
        invalid_id.report.snapshot_id = "../evil".into();
        let err = bundle_from_report(invalid_id.report, invalid_id.snapshot).unwrap_err();
        assert!(err.contains("快照标识不匹配"), "{err}");

        let mut banned = make_bundle();
        banned.report.overview = "建议立即买入".into();
        let err = bundle_from_report(banned.report, banned.snapshot).unwrap_err();
        assert!(err.contains("包含禁止表述：买入"), "{err}");
    }

    #[test]
    fn generate_gate_rejects_invalid_ids_and_limited_findings() {
        let mut bad_refs = make_bundle();
        bad_refs.report.findings.insert(
            0,
            R::ReportFinding {
                text: "无效引用".into(),
                evidence_ids: vec!["../evil".into(), "not-in-snapshot".into()],
            },
        );
        let err = bundle_from_report(bad_refs.report, bad_refs.snapshot).unwrap_err();
        assert!(err.contains("无效引用"), "{err}");
        assert!(err.contains("缺少有效引用"), "{err}");

        let mut too_many = make_bundle();
        let valid_id = too_many.snapshot.items.first().expect("有证据").id.clone();
        too_many.report.findings.clear();
        for _ in 0..21 {
            too_many.report.findings.push(R::ReportFinding {
                text: "有效引用".into(),
                evidence_ids: vec![valid_id.clone()],
            });
        }
        let err = bundle_from_report(too_many.report, too_many.snapshot).unwrap_err();
        assert!(err.contains("发现条目过多"), "{err}");

        let mut too_long = make_bundle();
        let valid_id = too_long.snapshot.items.first().expect("有证据").id.clone();
        too_long.report.findings = vec![R::ReportFinding {
            text: "x".repeat(501),
            evidence_ids: vec![valid_id],
        }];
        let err = bundle_from_report(too_long.report, too_long.snapshot).unwrap_err();
        assert!(err.contains("发现条目过长"), "{err}");
    }

    #[test]
    fn ai_response_parses_and_saves_exports_through_gate() {
        let snapshot = market_snapshot();
        let valid = first_evidence_id(&snapshot);
        let text = ai_ok_text(&[valid.as_str()], "证据周报", &["核对数据日期"]);
        let report = ai_report(&text, &snapshot).expect("AI JSON 应解析");
        let mut bundle = bundle_from_report(report, snapshot).expect("合法 AI 研报应通过门槛");
        assert!(bundle.report.validation_errors.is_empty());
        assert_eq!(bundle.report.degradation_reason, None);

        let save_dir = scratch("ai-chain-save");
        let json_path = save_research_bundle_in(&save_dir, &mut bundle).expect("保存应成功");
        let saved: R::ResearchBundle =
            serde_json::from_str(&std::fs::read_to_string(&json_path).unwrap()).unwrap();
        assert_eq!(saved.report.title, "证据周报");
        assert_eq!(saved.report.validation_errors, Vec::<String>::new());
        assert_eq!(saved.report.degradation_reason, None);
        assert!(saved.report.findings[0].evidence_ids.contains(&valid));
        let md = std::fs::read_to_string(json_path.with_extension("md")).unwrap();
        assert!(md.contains("# 证据周报"), "{md}");
        assert!(md.contains("证据观察"), "{md}");
        assert!(md.contains("核对数据日期"), "{md}");
        assert!(!md.contains("## 校验错误"), "{md}");

        let export_dir = scratch("ai-chain-export");
        let paths = export_research_bundle_in(&export_dir, &mut bundle).expect("导出应成功");
        assert_eq!(paths.len(), 2);
        let exported: R::ResearchBundle =
            serde_json::from_str(&std::fs::read_to_string(&paths[0]).unwrap()).unwrap();
        assert_eq!(exported.report.title, "证据周报");
        assert!(std::fs::read_to_string(&paths[1]).unwrap().contains("# 证据周报"));
    }

    #[test]
    fn ai_mixed_reference_error_survives_all_gates() {
        let snapshot = market_snapshot();
        let valid = first_evidence_id(&snapshot);
        let text = ai_ok_text(&[valid.as_str(), "unknown-id"], "证据周报", &[]);
        let report = ai_report(&text, &snapshot).expect("结构合法");
        let first = report.validation_errors.clone();
        assert!(
            first.iter().any(|e| e.contains("无效引用") && e.contains("unknown-id")),
            "{first:?}"
        );
        assert!(!report.findings[0]
            .evidence_ids
            .iter()
            .any(|id| id == "unknown-id"));
        let mut again = report.clone();
        R::validate_report(&mut again, &snapshot);
        assert_eq!(again.validation_errors, first);

        let save_dir = scratch("ai-mixed-save");
        let mut bundle = R::ResearchBundle {
            report: report.clone(),
            snapshot: snapshot.clone(),
        };
        let save_err = save_research_bundle_in(&save_dir, &mut bundle).unwrap_err();
        assert!(save_err.contains("unknown-id"), "{save_err}");
        assert_no_files(&save_dir);

        let export_dir = scratch("ai-mixed-export");
        let mut bundle = R::ResearchBundle {
            report: report.clone(),
            snapshot: snapshot.clone(),
        };
        let export_err = export_research_bundle_in(&export_dir, &mut bundle).unwrap_err();
        assert!(export_err.contains("unknown-id"), "{export_err}");
        assert_no_files(&export_dir);

        let err = bundle_from_report(report, snapshot).unwrap_err();
        assert!(err.contains("无效引用"), "{err}");
        assert!(err.contains("unknown-id"), "{err}");
    }

    #[test]
    fn ai_parsed_title_and_checklist_violations_fail() {
        let snapshot = market_snapshot();
        let valid = first_evidence_id(&snapshot);
        for text in [
            ai_ok_text(&[valid.as_str()], "建议买入", &[]),
            ai_ok_text(&[valid.as_str()], "证据周报", &["目标价 4000"]),
        ] {
            let report = ai_report(&text, &snapshot).expect("结构合法");
            assert!(
                report
                    .validation_errors
                    .iter()
                    .any(|e| e.contains("包含禁止表述")),
                "{:?}",
                report.validation_errors
            );
            assert!(bundle_from_report(report, snapshot.clone()).is_err());
        }
    }

    #[test]
    fn title_checklist_and_scope_violations_are_rejected_by_all_entries() {
        let snapshot = market_snapshot();
        let valid = first_evidence_id(&snapshot);
        let base = ai_report(
            &ai_ok_text(&[valid.as_str()], "证据周报", &["核对数据日期"]),
            &snapshot,
        )
        .expect("基准研报");
        type Mut = fn(&mut R::ResearchReport);
        let cases: [(&str, Mut, &str); 3] = [
            ("title", |r| r.title = "建议买入".into(), "包含禁止表述：买入"),
            (
                "checklist",
                |r| r.checklist = vec!["目标价 4000".into()],
                "包含禁止表述：目标价",
            ),
            (
                "scope",
                |r| r.scope = "portfolio".into(),
                "范围与快照范围不一致",
            ),
        ];
        for (tag, mutate, expected) in cases {
            let mut generated = base.clone();
            mutate(&mut generated);
            let generate_err =
                bundle_from_report(generated, snapshot.clone()).unwrap_err();
            assert!(generate_err.contains(expected), "generate {tag}: {generate_err}");

            let save_dir = scratch(&format!("gate-save-{tag}"));
            let mut bundle = R::ResearchBundle {
                report: base.clone(),
                snapshot: snapshot.clone(),
            };
            mutate(&mut bundle.report);
            let save_err = save_research_bundle_in(&save_dir, &mut bundle).unwrap_err();
            assert!(save_err.contains(expected), "save {tag}: {save_err}");
            assert_no_files(&save_dir);

            let export_dir = scratch(&format!("gate-export-{tag}"));
            let mut bundle = R::ResearchBundle {
                report: base.clone(),
                snapshot: snapshot.clone(),
            };
            mutate(&mut bundle.report);
            let export_err = export_research_bundle_in(&export_dir, &mut bundle).unwrap_err();
            assert!(export_err.contains(expected), "export {tag}: {export_err}");
            assert_no_files(&export_dir);
        }
    }

    #[test]
    fn ai_timeout_and_format_error_reasons_survive_save_and_export() {
        let snapshot = market_snapshot();
        let cases = [
            (
                "timeout",
                report_from_ai_result(Err("timeout".into()), &snapshot),
            ),
            (
                "format",
                report_from_ai_result(Ok("not-json".into()), &snapshot),
            ),
        ];
        for (tag, report) in cases {
            assert_eq!(report.mode, "ai_degraded");
            assert!(
                report.validation_errors.is_empty(),
                "{tag}: {:?}",
                report.validation_errors
            );
            let reason = report.degradation_reason.clone().expect("降级原因");
            let mut bundle =
                bundle_from_report(report, snapshot.clone()).expect("降级模板应通过门槛");

            let save_dir = scratch(&format!("degraded-save-{tag}"));
            let json_path = save_research_bundle_in(&save_dir, &mut bundle).expect("保存应成功");
            let saved: R::ResearchBundle =
                serde_json::from_str(&std::fs::read_to_string(&json_path).unwrap()).unwrap();
            assert_eq!(saved.report.mode, "ai_degraded");
            assert_eq!(
                saved.report.degradation_reason.as_deref(),
                Some(reason.as_str())
            );
            assert!(saved.report.validation_errors.is_empty());
            let md = std::fs::read_to_string(json_path.with_extension("md")).unwrap();
            assert!(md.contains(&format!("降级原因：{reason}")), "{md}");

            let export_dir = scratch(&format!("degraded-export-{tag}"));
            let paths = export_research_bundle_in(&export_dir, &mut bundle).expect("导出应成功");
            let exported: R::ResearchBundle =
                serde_json::from_str(&std::fs::read_to_string(&paths[0]).unwrap()).unwrap();
            assert_eq!(
                exported.report.degradation_reason.as_deref(),
                Some(reason.as_str())
            );
            assert!(
                std::fs::read_to_string(&paths[1])
                    .unwrap()
                    .contains(&format!("降级原因：{reason}"))
            );
        }
    }

    type BundleMutator = fn(&mut R::ResearchBundle);

    #[test]
    fn save_and_export_reject_invalid_bundles_without_writing() {
        let mutators: [(&str, BundleMutator); 3] = [
            ("snapshot", |b: &mut R::ResearchBundle| { b.report.snapshot_id = "../evil".into(); }),
            ("banned", |b: &mut R::ResearchBundle| { b.report.overview = "目标价 10 元".into(); }),
            ("overlong", |b: &mut R::ResearchBundle| {
                let id = b.snapshot.items.first().expect("有证据").id.clone();
                b.report.findings = vec![R::ReportFinding { text: "x".repeat(501), evidence_ids: vec![id] }];
            }),
        ];
        for (tag, mutate) in mutators {
            let save_dir = scratch(&format!("save-{tag}"));
            let mut bundle = make_bundle();
            mutate(&mut bundle);
            assert!(save_research_bundle_in(&save_dir, &mut bundle).is_err(), "{tag} 应拒绝");
            assert_no_files(&save_dir);

            let export_dir = scratch(&format!("export-{tag}"));
            let mut bundle = make_bundle();
            mutate(&mut bundle);
            assert!(export_research_bundle_in(&export_dir, &mut bundle).is_err(), "{tag} 应拒绝");
            assert_no_files(&export_dir);
        }
    }

    #[test]
    fn markdown_contains_validation_errors_for_diagnostics() {
        let mut bundle = make_bundle();
        bundle.report.snapshot_id = "mismatch".into();
        R::validate_report(&mut bundle.report, &bundle.snapshot);
        assert!(!bundle.report.validation_errors.is_empty());
        let md = R::report_markdown(&bundle.report, &bundle.snapshot);
        assert!(md.contains("## 校验错误"));
        assert!(md.contains("快照标识不匹配"));
    }

    #[test]
    fn path_ids_reject_traversal_absolute_and_overlong_values() {
        for bad in [
            "../evil",
            "..\\evil",
            "C:\\evil",
            "nested/path",
            "nested\\path",
            "a/../b",
            "..",
            ".",
            &"a".repeat(MAX_PATH_ID_LEN + 1),
        ] {
            assert!(validate_path_id(bad).is_err(), "应拒绝：{bad}");
        }
        assert!(validate_path_id("research-20261128-0123456789abcdef").is_ok());
    }

    #[test]
    fn local_ids_are_derived_and_safe_even_for_hostile_snapshot_ids() {
        let mut snapshot = market_snapshot();
        snapshot.id = "../evil".into();
        let id = local_derived_id("research", &snapshot).expect("本地派生 ID 应成功");
        validate_path_id(&id).expect("派生 ID 必须可通过路径校验");
        assert_ne!(id, snapshot.id);
        assert!(!id.contains(snapshot.id.as_str()));
        assert!(!id.contains('/') && !id.contains('\\') && !id.contains(".."));
    }

    #[test]
    fn persistence_and_export_never_use_hostile_snapshot_ids_in_paths() {
        let mut bundle = make_bundle();
        bundle.snapshot.id = "../evil".into();
        bundle.report.snapshot_id = "../evil".into();

        let save_dir = scratch("safe-save");
        let path = save_research_bundle_in(&save_dir, &mut bundle).expect("保存应成功");
        let name = path.file_name().and_then(|n| n.to_str()).expect("文件名");
        assert!(!name.contains("../evil"));
        assert!(!name.contains('/') && !name.contains('\\') && !name.contains(".."));
        assert!(path.canonicalize().unwrap().starts_with(save_dir.canonicalize().unwrap()));

        let export_dir = scratch("safe-export");
        let paths = export_research_bundle_in(&export_dir, &mut bundle).expect("导出应成功");
        for path in paths {
            let name = path.file_name().and_then(|n| n.to_str()).expect("文件名");
            assert!(!name.contains("../evil"));
            assert!(!name.contains('/') && !name.contains('\\') && !name.contains(".."));
            assert!(path.canonicalize().unwrap().starts_with(export_dir.canonicalize().unwrap()));
        }

        let evidence_dir = scratch("safe-evidence");
        let path = export_evidence_pack_in(&evidence_dir, &bundle.snapshot).expect("证据导出应成功");
        let name = path.file_name().and_then(|n| n.to_str()).expect("文件名");
        assert!(!name.contains("../evil"));
        assert!(path.canonicalize().unwrap().starts_with(evidence_dir.canonicalize().unwrap()));
    }

    #[test]
    fn load_accepts_normal_local_id_and_rejects_hostile_id() {
        let dir = scratch("load");
        let mut bundle = make_bundle();
        let path = save_research_bundle_in(&dir, &mut bundle).expect("保存应成功");
        let id = path.file_stem().and_then(|n| n.to_str()).expect("保存 id").to_string();
        let loaded = load_research_bundle_in(&dir, &id).expect("正常本地报告应可加载");
        assert_eq!(loaded.snapshot.id, bundle.snapshot.id);

        for bad in ["../evil", "..\\evil", "C:\\evil", "nested/path"] {
            assert!(load_research_bundle_in(&dir, bad).is_err(), "应拒绝：{bad}");
        }
    }

    #[test]
    fn save_financial_report_in_rejects_traversal_and_rooted_code() {
        let parent = scratch("financial-guard");
        let dir = parent.join("financials");
        let base = R::parse_financial_json(
            r#"{"code":"600000","market":"SH","company":"示例","period":"2025-12-31","currency":"CNY","unit":"万元","scope":"consolidated","fields":{"revenue":{"value":100}}}"#,
        )
        .expect("测试财报应有效");

        for (tag, code, period) in [
            ("dotdot-code", "../ai_config", "2025-12-31"),
            ("backslash-period", "600000", "..\\evil"),
            ("rooted-code", "C:\\evil", "2025-12-31"),
        ] {
            let mut report = base.clone();
            report.code = code.into();
            report.period = period.into();
            assert!(
                save_financial_report_in(&dir, &mut report).is_err(),
                "{tag} 必须被拒绝"
            );
        }
        assert!(
            !parent.join("ai_config-2025-12-31.json").exists(),
            "不得写入目标目录外"
        );
        assert!(!parent.join("ai_config.json").exists(), "不得写入目标目录外");
        assert_no_files(&dir);

        let mut valid = base;
        let saved = save_financial_report_in(&dir, &mut valid).expect("合法财报应保存成功");
        assert!(saved
            .canonicalize()
            .unwrap()
            .starts_with(dir.canonicalize().unwrap()));

        let mut prev = R::parse_financial_json(
            r#"{"code":"600000","market":"SH","company":"示例","period":"2024-12-31","currency":"CNY","unit":"万元","scope":"consolidated","fields":{"revenue":{"value":80}}}"#,
        )
        .expect("上年财报");
        save_financial_report_in(&dir, &mut prev).expect("上年财报保存成功");
        let mut other = R::parse_financial_json(
            r#"{"code":"000001","market":"SZ","company":"他股","period":"2025-12-31","currency":"CNY","unit":"万元","scope":"consolidated","fields":{"revenue":{"value":50}}}"#,
        )
        .expect("他股财报");
        save_financial_report_in(&dir, &mut other).expect("他股财报保存成功");

        let series = load_financial_series_in(&dir, "600000").expect("多期序列加载");
        assert_eq!(series.code, "600000");
        assert_eq!(series.reports.len(), 2);
        assert_eq!(series.reports[0].period, "2024-12-31");
        assert_eq!(series.reports[1].period, "2025-12-31");
        let _ = std::fs::remove_dir_all(&parent);
    }

    #[test]
    fn merge_financial_reports_does_not_let_older_file_overwrite_newer_db_version() {
        let mut db_r = R::parse_financial_json(
            r#"{"code":"600000","market":"SH","company":"示例","period":"2025-12-31","disclosed_at":"2026-04-20","currency":"CNY","unit":"元","scope":"consolidated","fields":{"revenue":{"value":200}}}"#,
        )
        .unwrap();
        R::normalize_financial(&mut db_r).unwrap();
        let mut old_file_r = R::parse_financial_json(
            r#"{"code":"600000","market":"SH","company":"示例","period":"2025-12-31","disclosed_at":"2026-03-30","currency":"CNY","unit":"元","scope":"consolidated","fields":{"revenue":{"value":100}}}"#,
        )
        .unwrap();
        R::normalize_financial(&mut old_file_r).unwrap();
        let merged = merge_financial_reports_prefer_newer(vec![db_r], vec![old_file_r]);
        assert_eq!(merged.len(), 1);
        assert_eq!(merged[0].disclosed_at, "2026-04-20");
    }

    #[test]
    fn b38_save_and_export_return_clear_errors_without_corrupting_existing_files_on_write_failure() {
        let root = scratch("b38-write-fail");
        let ok_dir = root.join("ok");
        let snapshot = R::build_snapshot(
            "market",
            Some(serde_json::json!({
                "review": {
                    "eval_date": "2026-12-21",
                    "pe": [{
                        "index_code": "000300",
                        "name": "沪深300",
                        "pe": 12.2,
                        "pct": 0.30,
                        "status": "available",
                        "reason": "OK",
                        "as_of": "2026-12-21",
                        "sample": 500,
                        "window_start": "2016-12-21",
                        "window_end": "2026-12-21"
                    }],
                    "dividend_spread": {"status": "missing", "reason": "EMPTY"},
                    "earnings_spread": {"status": "missing", "reason": "EMPTY"}
                }
            })),
            vec![],
            None,
        )
        .unwrap();
        let report = R::deterministic_report(&snapshot);
        let mut bundle = bundle_from_report(report, snapshot).unwrap();

        let saved_json = save_research_bundle_in(&ok_dir, &mut bundle).expect("首次保存应成功");
        let saved_bytes = std::fs::read(&saved_json).unwrap();

        // 1) 目录本身被同名普通文件占用 → create_dir_all 失败，返回可读中文错误。
        let blocked_dir = root.join("not-a-dir");
        std::fs::write(&blocked_dir, b"occupied").unwrap();
        let err_save = save_research_bundle_in(&blocked_dir, &mut bundle).unwrap_err();
        assert!(err_save.contains("创建研报目录失败"), "{err_save}");
        let err_export = export_research_bundle_in(&blocked_dir, &mut bundle).unwrap_err();
        assert!(err_export.contains("创建导出目录失败"), "{err_export}");
        let err_pack = export_evidence_pack_in(&blocked_dir, &bundle.snapshot).unwrap_err();
        assert!(err_pack.contains("创建导出目录失败"), "{err_pack}");

        // 2) 目标文件被目录占用 → write_atomic 失败且不残留临时文件，已存原件保持完好。
        let target_as_dir = root.join("existing-dir-target.json");
        std::fs::create_dir_all(&target_as_dir).unwrap();
        assert!(
            crate::core::store::write_atomic(&target_as_dir, b"{}").is_err(),
            "目标路径为目录时原子写入必须报错"
        );
        let stray_temps: Vec<_> = std::fs::read_dir(&root)
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().ends_with(".tmp"))
            .collect();
        assert!(stray_temps.is_empty(), "写盘失败不得残留 .tmp 文件：{stray_temps:?}");

        assert_eq!(std::fs::read(&saved_json).unwrap(), saved_bytes, "已有研报不得被无关写盘失败破坏");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn ai_report_handles_closing_brace_before_opening_brace_without_panicking() {
        let snap = market_snapshot();
        // `}` 先于 `{` 出现时（start > end），不得发生切片 panic，应安全返回 None 触发降级。
        assert!(ai_report("} garbage {", &snap).is_none());
        assert!(ai_report("} no open brace", &snap).is_none());
        assert!(ai_report("no braces at all", &snap).is_none());
    }
}
