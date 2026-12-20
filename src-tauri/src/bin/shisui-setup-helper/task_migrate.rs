//! Native task migration (schtasks XML read/modify/register), replacing task_migrate.ps1.
use std::fs;
use std::process::Command;
use std::os::windows::process::CommandExt;

use quick_xml::escape::unescape;
use quick_xml::events::{BytesEnd, BytesStart, BytesText, Event};
use quick_xml::{Reader, Writer};

use crate::winutil::random_hex;
use crate::Opts;

const TASK_NAME: &str = "Shisui Daily Report";
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MigrationResult {
    pub changed: bool,
    pub matched: bool,
    pub first_command: String,
    pub first_arguments: String,
    pub first_enabled: String,
}

fn local_start(e: &BytesStart<'_>) -> String {
    e.local_name().as_ref().to_string()
}

fn local_end(e: &BytesEnd<'_>) -> String {
    e.local_name().as_ref().to_string()
}

fn decode_xml(bytes: &[u8]) -> String {
    if bytes.starts_with(&[0xFF, 0xFE]) {
        let u: Vec<u16> = bytes[2..].as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
        return String::from_utf16_lossy(&u);
    }
    if bytes.starts_with(&[0xFE, 0xFF]) {
        let u: Vec<u16> = bytes[2..].as_chunks::<2>().0.iter().map(|c| u16::from_be_bytes(*c)).collect();
        return String::from_utf16_lossy(&u);
    }
    if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        return String::from_utf8_lossy(&bytes[3..]).into_owned();
    }
    match std::str::from_utf8(bytes) {
        Ok(s) => s.to_string(),
        Err(_) => {
            let (cow, _, _) = encoding_rs::GBK.decode(bytes);
            cow.into_owned()
        }
    }
}

fn write_xml_utf16(path: &std::path::Path, xml: &str) -> Result<(), String> {
    let mut bytes = vec![0xFFu8, 0xFEu8];
    for u in xml.encode_utf16() { bytes.extend_from_slice(&u.to_le_bytes()); }
    fs::write(path, bytes).map_err(|e| format!("写入迁移 XML 失败：{e}"))
}

fn parse_events(xml: &str) -> Result<Vec<Event<'static>>, String> {
    let mut reader = Reader::from_str(xml);
    let mut out = Vec::new();
    loop {
        match reader.read_event() {
            Ok(Event::Eof) => break,
            Ok(ev) => out.push(ev.into_owned()),
            Err(e) => return Err(format!("XML 解析失败：{e}")),
        }
    }
    Ok(out)
}

fn serialize_events(events: &[Event<'static>]) -> Result<String, String> {
    let mut writer = Writer::new(Vec::new());
    for ev in events {
        if matches!(ev, Event::Decl(_)) { continue; }
        writer.write_event(ev.clone()).map_err(|e| format!("XML 序列化失败：{e}"))?;
    }
    let body = String::from_utf8(writer.into_inner()).map_err(|e| format!("XML 编码失败：{e}"))?;
    Ok(format!("<?xml version=\"1.0\" encoding=\"UTF-16\"?>\r\n{body}"))
}

fn command_leaf(command: &str) -> String {
    let mut text = command.trim();
    if text.len() >= 2 && text.starts_with('"') && text.ends_with('"') {
        text = text[1..text.len() - 1].trim();
    }
    text.rsplit(['\\', '/']).next().unwrap_or("").to_string()
}

fn is_our_leaf(leaf: &str) -> bool {
    leaf.eq_ignore_ascii_case("Shisui.exe") || leaf.eq_ignore_ascii_case("CangMou.exe")
}

fn event_text(ev: &Event<'static>) -> Option<String> {
    match ev {
        Event::Text(e) => {
            let raw = e.xml10_content().into_owned();
            Some(unescape(&raw).map(|c| c.into_owned()).unwrap_or(raw))
        }
        Event::GeneralRef(e) => {
            let name = e.as_ref();
            match name {
                "amp" => Some("&".to_string()),
                "lt" => Some("<".to_string()),
                "gt" => Some(">".to_string()),
                "quot" => Some("\"".to_string()),
                "apos" => Some("'".to_string()),
                _ => {
                    if let Some(hex) = name.strip_prefix("#x").or_else(|| name.strip_prefix("#X")) {
                        u32::from_str_radix(hex, 16).ok().and_then(char::from_u32).map(|c| c.to_string())
                    } else if let Some(dec) = name.strip_prefix('#') {
                        dec.parse::<u32>().ok().and_then(char::from_u32).map(|c| c.to_string())
                    } else {
                        Some(format!("&{name};"))
                    }
                }
            }
        }
        Event::CData(e) => Some(e.as_ref().to_string()),
        _ => None,
    }
}

struct Block {
    start: usize,
    end: usize, // exclusive
    empty_element: bool,
    text: String,
    text_indices: Vec<usize>,
}

fn find_child_blocks(events: &[Event<'static>], exec_start: usize, exec_end: usize) -> (Option<Block>, Option<Block>) {
    let mut command = None;
    let mut arguments = None;
    let mut depth = 0usize;
    let mut k = exec_start + 1;
    while k < exec_end {
        match &events[k] {
            Event::Start(e) if depth == 0 => {
                let name = local_start(e);
                if name == "Command" || name == "Arguments" {
                    let mut j = k + 1;
                    let mut inner = 0usize;
                    while j < exec_end {
                        match &events[j] {
                            Event::Start(_) => inner += 1,
                            Event::End(_) => {
                                if inner == 0 { break; }
                                inner -= 1;
                            }
                            _ => {}
                        }
                        j += 1;
                    }
                    let mut text = String::new();
                    let mut text_indices = Vec::new();
                    for (idx, ev) in events.iter().enumerate().take(j.min(exec_end)).skip(k + 1) {
                        if let Some(t) = event_text(ev) {
                            text.push_str(&t);
                            text_indices.push(idx);
                        }
                    }
                    let block = Block { start: k, end: j + 1, empty_element: false, text, text_indices };
                    if name == "Command" { command = Some(block); } else { arguments = Some(block); }
                    k = j + 1;
                    continue;
                }
                depth += 1;
            }
            Event::Empty(e) if depth == 0 => {
                let name = local_start(e);
                if name == "Command" || name == "Arguments" {
                    let block = Block { start: k, end: k + 1, empty_element: true, text: String::new(), text_indices: Vec::new() };
                    if name == "Command" { command = Some(block); } else { arguments = Some(block); }
                }
            }
            Event::Start(_) => depth += 1,
            Event::End(_) if depth > 0 => depth -= 1,
            Event::End(_) => {}
            _ => {}
        }
        k += 1;
    }
    (command, arguments)
}

#[derive(Debug)]
enum Change {
    Splice { range: std::ops::Range<usize>, replacement: Vec<Event<'static>> },
}

pub fn apply_migration(xml: &str, new_target: &str) -> Result<(String, MigrationResult), String> {
    let mut events = parse_events(xml)?;
    let mut exec_ranges: Vec<(usize, usize)> = Vec::new();
    let mut stack: Vec<String> = Vec::new();
    let mut i = 0usize;
    while i < events.len() {
        match &events[i] {
            Event::Start(e) => {
                let name = local_start(e);
                if name == "Exec" && stack.last().map(|s| s == "Actions").unwrap_or(false) {
                    let mut depth = 1usize;
                    let mut j = i + 1;
                    while j < events.len() {
                        match &events[j] {
                            Event::Start(_) => depth += 1,
                            Event::End(_) => {
                                depth -= 1;
                                if depth == 0 { break; }
                            }
                            _ => {}
                        }
                        j += 1;
                    }
                    if j >= events.len() { return Err("XML 结构错误：Exec 未闭合".to_string()); }
                    exec_ranges.push((i, j));
                    i = j + 1;
                    continue;
                }
                stack.push(name);
            }
            Event::End(e) => { stack.pop(); let _ = local_end(e); }
            _ => {}
        }
        i += 1;
    }
    let mut changes: Vec<(usize, Change)> = Vec::new();
    let mut changed = false;
    let mut matched = false;
    let mut first_command = String::new();
    let mut first_arguments = String::new();
    let mut first_enabled = String::new();
    for (exec_index, &(exec_start, exec_end)) in exec_ranges.iter().enumerate() {
        let (command, arguments) = find_child_blocks(&events, exec_start, exec_end);
        let Some(cmd) = command else { continue; };
        let leaf = command_leaf(&cmd.text);
        if !is_our_leaf(&leaf) { continue; }
        matched = true;
        let path_changed = !cmd.text.trim().eq_ignore_ascii_case(new_target.trim());
        let args_missing = arguments.as_ref().map(|a| a.text.trim().is_empty()).unwrap_or(true);
        if exec_index == 0 {
            first_command = if path_changed { new_target.to_string() } else { cmd.text.clone() };
            first_arguments = arguments.as_ref().map(|a| a.text.clone()).unwrap_or_default();
        }
        if !path_changed && !args_missing { continue; }
        changed = true;
        if path_changed {
            let repl = vec![Event::Text(BytesText::new(new_target).into_owned())];
            changes.push((
                cmd.start + 1,
                Change::Splice {
                    range: (cmd.start + 1)..(cmd.end - 1),
                    replacement: repl,
                },
            ));
        }
        match &arguments {
            Some(args) => {
                if args_missing {
                    if args.empty_element {
                        let repl = vec![
                            Event::Start(BytesStart::new("Arguments")),
                            Event::Text(BytesText::new("--report")),
                            Event::End(BytesEnd::new("Arguments")),
                        ];
                        changes.push((args.start, Change::Splice { range: args.start..args.end, replacement: repl }));
                    } else if args.text_indices.is_empty() {
                        let repl = vec![Event::Text(BytesText::new("--report"))];
                        changes.push((args.start + 1, Change::Splice { range: args.start + 1..args.start + 1, replacement: repl }));
                    } else {
                        let repl = vec![Event::Text(BytesText::new("--report"))];
                        changes.push((
                            args.start + 1,
                            Change::Splice {
                                range: (args.start + 1)..(args.end - 1),
                                replacement: repl,
                            },
                        ));
                    }
                }
            }
            None => {
                let repl = vec![
                    Event::Text(BytesText::new("\n      ")),
                    Event::Start(BytesStart::new("Arguments")),
                    Event::Text(BytesText::new("--report")),
                    Event::End(BytesEnd::new("Arguments")),
                ];
                changes.push((exec_end, Change::Splice { range: exec_end..exec_end, replacement: repl }));
            }
        }
        if exec_index == 0 { first_arguments = "--report".to_string(); }
    }
    // Enabled is informational for the self-test only; read it strictly from <Settings><Enabled>.
    let mut stack: Vec<String> = Vec::new();
    for k in 0..events.len() {
        match &events[k] {
            Event::Start(e) => {
                let name = local_start(e);
                if name == "Enabled" && stack.last().is_some_and(|p| p == "Settings") {
                    if let Some(Event::Text(t)) = events.get(k + 1) {
                        first_enabled = t.xml10_content().into_owned();
                    }
                    break;
                }
                stack.push(name);
            }
            Event::End(_) => {
                stack.pop();
            }
            _ => {}
        }
    }
    changes.sort_by_key(|a| std::cmp::Reverse(a.0));
    for (_, ch) in changes {
        match ch {
            Change::Splice { range, replacement } => { events.splice(range, replacement); }
        }
    }
    let out = serialize_events(&events)?;
    if first_command.is_empty() { first_command = new_target.to_string(); }
    Ok((out, MigrationResult { changed, matched, first_command, first_arguments, first_enabled }))
}

fn classify_query(code: i32, text: &str) -> &'static str {
    if code == 0 { return "found"; }
    let lower = text.to_lowercase();
    const NOT_FOUND: [&str; 7] = [
        "cannot find", "找不到", "不存在", "does not exist", "没有找到", "无法找到",
        "the system cannot find the file specified",
    ];
    if NOT_FOUND.iter().any(|p| lower.contains(p)) { "not_found" } else { "failed" }
}

fn system32_exe(name: &str) -> Result<String, String> {
    let base = std::env::var("SystemRoot")
        .or_else(|_| std::env::var("WINDIR"))
        .map_err(|_| format!("未找到 SystemRoot/WINDIR，无法定位 {name}"))?;
    let trimmed = base.trim();
    if trimmed.is_empty() {
        return Err(format!("SystemRoot/WINDIR 为空，无法定位 {name}"));
    }
    let candidate = std::path::Path::new(trimmed).join("System32").join(name);
    if !candidate.is_file() {
        return Err(format!("系统程序不存在：{}", candidate.display()));
    }
    Ok(candidate.to_string_lossy().to_string())
}

fn run_schtasks(cmd_path: &str, args: &[&str]) -> (i32, String) {
    let mut cmd_owned = if cmd_path.to_ascii_lowercase().ends_with(".cmd") || cmd_path.to_ascii_lowercase().ends_with(".bat") {
        let cmd_exe = match system32_exe("cmd.exe") {
            Ok(p) => p,
            Err(e) => return (4, format!("EXCEPTION: {e}")),
        };
        let mut line = String::from("/d /s /c \"\"");
        line.push_str(cmd_path);
        line.push('"');
        for a in args {
            line.push(' ');
            line.push('"');
            line.push_str(&a.replace('"', "\\\""));
            line.push('"');
        }
        line.push('"');
        let mut c = Command::new(cmd_exe);
        c.raw_arg(line).creation_flags(CREATE_NO_WINDOW);
        c
    } else {
        let mut c = Command::new(cmd_path);
        c.args(args).creation_flags(CREATE_NO_WINDOW);
        c
    };
    match cmd_owned.output() {
        Ok(out) => {
            let mut bytes = out.stdout;
            let err = out.stderr;
            if !err.is_empty() {
                if !bytes.is_empty() && !bytes.ends_with(b"\n") { bytes.push(b'\n'); }
                bytes.extend_from_slice(&err);
            }
            let text = decode_xml(&bytes).trim().to_string();
            (out.status.code().unwrap_or(-1), text)
        }
        Err(e) => (4, format!("EXCEPTION: {e}")),
    }
}

fn query_task(cmd_path: &str) -> Result<Option<String>, String> {
    let (code, text) = run_schtasks(cmd_path, &["/Query", "/TN", TASK_NAME, "/XML"]);
    if code == 0 {
        if !text.contains("<Task") { return Err("查询输出不是任务 XML".to_string()); }
        return Ok(Some(text));
    }
    if classify_query(code, &text) == "not_found" { return Ok(None); }
    Err(format!("exit {code}; {text}"))
}

pub fn task_migrate(opts: &Opts) -> i32 {
    let schtasks = match opts.value("schtaskspath").filter(|s| !s.trim().is_empty()) {
        Some(explicit) => explicit,
        None => match system32_exe("schtasks.exe") {
            Ok(p) => p,
            Err(e) => { println!("QUERY_FAILED: {e}"); return 4; }
        },
    };
    if opts.flag("selftestquery") {
        let cases = [
            (1, "ERROR: The system cannot find the file specified.", "not_found"),
            (1, "错误: 系统找不到指定的文件。", "not_found"),
            (1, "错误: 拒绝访问。", "failed"),
            (5, "The RPC server is unavailable.", "failed"),
            (0, "", "found"),
        ];
        let mut bad = 0;
        for (code, text, expect) in cases {
            let actual = classify_query(code, text);
            if actual != expect { println!("QUERY_CLASSIFY_BAD: code={code} text={text} expect={expect} actual={actual}"); bad += 1; }
        }
        if bad > 0 { return 1; }
        println!("QUERY_CLASSIFY_OK");
        return 0;
    }
    let target = opts.value("targetexe").unwrap_or_default();
    if opts.flag("selftest") {
        let sample = opts.value("samplexml").unwrap_or_default();
        if sample.trim().is_empty() { println!("ERROR: 自检模式需要 -SampleXml"); return 2; }
        if !std::path::Path::new(&sample).is_file() { println!("ERROR: 样本不存在：{sample}"); return 2; }
        let bytes = match fs::read(&sample) { Ok(b) => b, Err(e) => { println!("ERROR: 样本读取失败：{e}"); return 2; } };
        let xml = decode_xml(&bytes);
        let (out, result) = match apply_migration(&xml, &target) { Ok(v) => v, Err(e) => { println!("ERROR: {e}"); return 5; } };
        let out_path = format!("{sample}.migrated.xml");
        if let Err(e) = write_xml_utf16(std::path::Path::new(&out_path), &out) { println!("ERROR: {e}"); return 5; }
        println!("SELFTEST_CHANGED={}", if result.changed { 1 } else { 0 });
        println!("SELFTEST_MATCHED={}", if result.matched { 1 } else { 0 });
        println!("SELFTEST_COMMAND={}", result.first_command);
        println!("SELFTEST_ARGUMENTS={}", result.first_arguments);
        println!("SELFTEST_ENABLED={}", result.first_enabled);
        println!("SELFTEST_OUTPUT={out_path}");
        return if result.changed { 0 } else { 6 };
    }
    if opts.flag("queryonly") {
        match query_task(&schtasks) {
            Ok(Some(_)) => return 3,
            Ok(None) => return 0,
            Err(e) => { println!("QUERY_FAILED: {e}"); return 4; }
        }
    }
    if target.trim().is_empty() { println!("ERROR: TargetExe 为空"); return 2; }
    let xml = match query_task(&schtasks) {
        Ok(Some(xml)) => xml,
        Ok(None) => return 0,
        Err(e) => { println!("QUERY_FAILED: {e}"); return 4; }
    };
    let (out, result) = match apply_migration(&xml, &target) {
        Ok(v) => v,
        Err(e) => { println!("XML_FAILED: {e}"); return 5; }
    };
    if !result.matched { println!("NO_CHANGE: 任务存在但不指向 Shisui.exe / CangMou.exe，保持原样"); return 6; }
    if !result.changed { println!("NO_CHANGE: 程序路径与参数已正确，保持原样"); return 6; }
    let tmp = std::env::temp_dir().join(format!("shisui-task-{}.xml", random_hex(16)));
    if let Err(e) = write_xml_utf16(&tmp, &out) { println!("CREATE_FAILED: {e}"); return 5; }
    let tmp_str = tmp.to_string_lossy().to_string();
    let (code, text) = run_schtasks(&schtasks, &["/Create", "/F", "/TN", TASK_NAME, "/XML", &tmp_str]);
    let _ = fs::remove_file(&tmp);
    if code != 0 {
        println!("CREATE_FAILED: schtasks /Create /XML exit {code} {text}");
        5
    } else {
        println!("MIGRATED: {target}");
        3
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system32_exe_resolves_absolute_schtasks_path() {
        let p = system32_exe("schtasks.exe").expect("schtasks.exe must exist under System32");
        let path = std::path::Path::new(&p);
        assert!(path.is_absolute(), "must be absolute, got {p}");
        assert!(p.to_ascii_lowercase().ends_with(r"\system32\schtasks.exe"), "got {p}");
    }

    #[test]
    fn apply_migration_reads_enabled_from_settings_not_trigger() {
        let xml = r#"<?xml version="1.0" encoding="UTF-16"?>
<Task>
  <Triggers><CalendarTrigger><Enabled>true</Enabled></CalendarTrigger></Triggers>
  <Settings><Enabled>false</Enabled></Settings>
  <Actions><Exec><Command>C:\Old\CangMou.exe</Command><Arguments>--old</Arguments></Exec></Actions>
</Task>"#;
        let (_out, res) = apply_migration(xml, r"E:\Shisui\Shisui.exe").expect("migrate xml");
        assert_eq!(res.first_enabled, "false");
    }
}
