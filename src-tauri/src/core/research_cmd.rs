use crate::core::research as R;
use serde_json::Value;

fn reports_dir() -> std::path::PathBuf { crate::core::store::data_dir().join("reports").join("research") }
fn financials_dir() -> std::path::PathBuf { crate::core::store::data_dir().join("financials") }
fn exports_dir() -> std::path::PathBuf { crate::core::store::data_dir().join("exports") }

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
    let v: Value = serde_json::from_str(&raw[start..=end]).ok()?;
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
    };
    R::validate_report(&mut report, snapshot);
    Some(report)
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
        match ai {
            Ok(text) => ai_report(&text, &snapshot).unwrap_or_else(|| {
                let mut r = R::deterministic_report(&snapshot);
                r.mode = "ai_degraded".into();
                r.validation_errors.push("AI 返回不是合法研报结构，已降级为本地模板".into());
                r
            }),
            Err(e) => {
                let mut r = R::deterministic_report(&snapshot);
                r.mode = "ai_degraded".into();
                r.validation_errors.push(format!("AI 请求失败：{e}"));
                r
            }
        }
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
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
    let id = format!("{}-{}", bundle.snapshot.id, stamp);
    let path = dir.join(format!("{id}.json"));
    let json = serde_json::to_string_pretty(bundle).map_err(|e| e.to_string())?;
    crate::core::store::write_atomic(&path, json.as_bytes()).map_err(|e| format!("保存研报失败：{e:#}"))?;
    let md = R::report_markdown(&bundle.report, &bundle.snapshot);
    let _ = crate::core::store::write_atomic(&dir.join(format!("{id}.md")), md.as_bytes());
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
            if let Ok(text) = std::fs::read_to_string(&p) {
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
    if id.contains('/') || id.contains('\\') || id.contains("..") { return Err("非法研报 id".into()); }
    let path = reports_dir().join(format!("{id}.json"));
    let text = std::fs::read_to_string(&path).map_err(|e| format!("读取研报失败：{e}"))?;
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
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
    let base = format!("shisui-report-{}-{}", bundle.snapshot.id, stamp);
    let json_path = dir.join(format!("{base}.json"));
    let md_path = dir.join(format!("{base}.md"));
    let json = serde_json::to_string_pretty(bundle).map_err(|e| e.to_string())?;
    crate::core::store::write_atomic(&json_path, json.as_bytes()).map_err(|e| format!("导出 JSON 失败：{e:#}"))?;
    let md = R::report_markdown(&bundle.report, &bundle.snapshot);
    crate::core::store::write_atomic(&md_path, md.as_bytes()).map_err(|e| format!("导出 Markdown 失败：{e:#}"))?;
    Ok(vec![json_path, md_path])
}

#[tauri::command]
pub fn export_evidence_pack(snapshot: R::EvidenceSnapshot) -> Result<String, String> {
    let dir = exports_dir();
    std::fs::create_dir_all(&dir).map_err(|e| format!("创建导出目录失败：{e}"))?;
    let path = dir.join(format!("shisui-evidence-{}.json", snapshot.id));
    let text = serde_json::to_string_pretty(&snapshot).map_err(|e| e.to_string())?;
    crate::core::store::write_atomic(&path, text.as_bytes()).map_err(|e| format!("导出证据包失败：{e:#}"))?;
    Ok(path.to_string_lossy().to_string())
}

#[tauri::command]
pub fn import_research_bundle(text: String) -> Result<R::ResearchBundle, String> {
    if text.len() > 4 * 1024 * 1024 { return Err("研报文件超过 4MB，拒绝导入".into()); }
    let mut bundle: R::ResearchBundle = serde_json::from_str(&text).map_err(|e| format!("研报 JSON 解析失败：{e}"))?;
    R::validate_report(&mut bundle.report, &bundle.snapshot);
    if !bundle.report.validation_errors.is_empty() {
        return Err(format!("研报引用校验失败：{}", bundle.report.validation_errors.join("；")));
    }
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
pub fn save_financial_report(report: R::FinancialReport) -> Result<String, String> {
    let dir = financials_dir();
    std::fs::create_dir_all(&dir).map_err(|e| format!("创建财报目录失败：{e}"))?;
    let path = dir.join(format!("{}-{}.json", report.code, report.period));
    let text = serde_json::to_string_pretty(&report).map_err(|e| e.to_string())?;
    crate::core::store::write_atomic(&path, text.as_bytes()).map_err(|e| format!("保存财报失败：{e:#}"))?;
    Ok(path.to_string_lossy().to_string())
}

#[tauri::command]
pub fn list_financial_reports() -> Result<Vec<R::FinancialReport>, String> {
    let dir = financials_dir();
    let mut out = Vec::new();
    if let Ok(rd) = std::fs::read_dir(&dir) {
        for e in rd.flatten() {
            let p = e.path();
            if p.extension().and_then(|x| x.to_str()) != Some("json") { continue; }
            if let Ok(text) = std::fs::read_to_string(&p) {
                if let Ok(f) = serde_json::from_str::<R::FinancialReport>(&text) { out.push(f); }
            }
        }
    }
    out.sort_by(|a, b| b.period.cmp(&a.period));
    Ok(out)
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
}
