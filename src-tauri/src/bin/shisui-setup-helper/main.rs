//! Native setup/update helper shipped inside the installer and installed next to Shisui.exe.
//! Replaces all runtime PowerShell helper scripts. Release builds are GUI-subsystem (no console).
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod conflict_check;
mod install_ops;
mod task_migrate;
mod update_agent;
mod winutil;

use std::collections::{HashMap, HashSet};

pub struct Opts {
    values: HashMap<String, String>,
    flags: HashSet<String>,
}

impl Opts {
    pub fn value(&self, name: &str) -> Option<String> {
        self.values.get(&name.to_ascii_lowercase()).cloned()
    }
    pub fn flag(&self, name: &str) -> bool {
        self.flags.contains(&name.to_ascii_lowercase())
    }
}

fn parse_opts(args: &[String]) -> Result<Opts, String> {
    let mut opts = Opts { values: HashMap::new(), flags: HashSet::new() };
    let mut i = 0;
    while i < args.len() {
        let token = &args[i];
        let starts_flag = token.starts_with('-') || token.starts_with('/');
        if !starts_flag { return Err(format!("unexpected argument: {token}")); }
        let name = token.trim_start_matches('-').trim_start_matches('/').to_ascii_lowercase();
        if matches!(name.as_str(), "selftest" | "selftestquery" | "queryonly" | "apply" | "undo") {
            opts.flags.insert(name);
            i += 1;
            continue;
        }
        let Some(value) = args.get(i + 1) else {
            opts.values.insert(name, String::new());
            i += 1;
            continue;
        };
        if value.starts_with('-') && value.len() > 1 {
            // PowerShell 5.1 may drop an empty native argument; treat the next option as absent value.
            opts.values.insert(name, String::new());
            i += 1;
        } else {
            opts.values.insert(name, value.clone());
            i += 2;
        }
    }
    Ok(opts)
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some((command, rest)) = args.split_first() else {
        println!("usage: shisui-setup-helper <task-migrate|check-install-conflict|write-pending|retire-old-uninstaller|uninstall-manifest|process-exists|update-agent> ...");
        std::process::exit(2);
    };
    let code = match parse_opts(rest) {
        Ok(opts) => match command.as_str() {
            "task-migrate" => task_migrate::task_migrate(&opts),
            "check-install-conflict" => conflict_check::check_install_conflict(&opts),
            "write-pending" => install_ops::write_pending(&opts),
            "retire-old-uninstaller" => install_ops::retire_old_uninstaller(&opts),
            "uninstall-manifest" => install_ops::uninstall_manifest(&opts),
            "prune-obsolete" => install_ops::prune_obsolete(&opts),
            "process-exists" => {
                let name = opts.value("name").unwrap_or_default();
                if winutil::process_exists(&name) { 0 } else { 1 }
            }
            "update-agent" => update_agent::run(&opts),
            other => { println!("unknown helper command: {other}"); 2 }
        },
        Err(e) => { println!("helper argument error: {e}"); 2 }
    };
    std::process::exit(code);
}
