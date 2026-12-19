//! Windows: one inbound rule that lets only tailnet addresses reach the remote control port.

use std::path::Path;

pub const RULE: &str = "shellrunner remote control";
const TAILNET: &str = "100.64.0.0/10";

/// The elevated command: removes the rules Windows made on its first prompt, then adds the allow rule.
pub fn setup_script(program: &Path, port: u16) -> String {
    let program = program.display().to_string().replace('\'', "''");
    format!(
        "netsh advfirewall firewall delete rule name=all dir=in program='{program}'; \
         netsh advfirewall firewall delete rule name='shellrunner-host.exe' dir=in; \
         netsh advfirewall firewall add rule name='{RULE}' dir=in action=allow protocol=TCP \
         localport={port} program='{program}' remoteip={TAILNET} profile=any enable=yes"
    )
}

/// Whether the output of `netsh ... show rule` shows the rule for this program, port and tailnet.
pub fn rule_fits(output: &str, program: &Path, port: u16) -> bool {
    let values: Vec<String> = output
        .lines()
        .filter_map(|l| l.split_once(':'))
        .map(|(_, v)| v.trim().to_lowercase())
        .collect();
    let has = |wanted: &str| values.iter().any(|v| v == &wanted.to_lowercase());
    has(&program.display().to_string())
        && has(&port.to_string())
        && values.iter().any(|v| v.starts_with(TAILNET))
}

/// Whether the lines `Action|Profile|Enabled|Direction` of `Get-NetFirewallRule` show an enabled inbound allow rule for every profile.
pub fn rule_allows(shown: &str) -> bool {
    shown.lines().any(|l| {
        let f: Vec<&str> = l.trim().split('|').collect();
        f.len() == 4
            && f[0] == "Allow"
            && (f[1] == "Any"
                || ["Domain", "Private", "Public"]
                    .iter()
                    .all(|p| f[1].contains(p)))
            && f[2] == "True"
            && f[3] == "Inbound"
    })
}

#[cfg(windows)]
fn output_of(program: &str, args: &[&str]) -> Option<String> {
    let out = crate::proc::command(program).args(args).output().ok()?;
    Some(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Creates the rule once through a UAC prompt; later starts find it and ask nothing.
#[cfg(windows)]
pub fn ensure(program: &Path, port: u16) {
    use std::sync::atomic::{AtomicBool, Ordering};
    static ASKED: AtomicBool = AtomicBool::new(false);
    if cfg!(debug_assertions) || crate::paths::is_isolated() {
        return;
    }
    let name = format!("name={RULE}");
    let shown = output_of(
        "netsh",
        &["advfirewall", "firewall", "show", "rule", &name, "verbose"],
    );
    let query = format!(
        "Get-NetFirewallRule -DisplayName '{RULE}' -ErrorAction SilentlyContinue | ForEach-Object {{ \"$($_.Action)|$($_.Profile)|$($_.Enabled)|$($_.Direction)\" }}"
    );
    let allowed = output_of(
        "powershell.exe",
        &["-NoProfile", "-NonInteractive", "-Command", &query],
    );
    let fits = shown.is_some_and(|s| rule_fits(&s, program, port))
        && allowed.is_some_and(|a| rule_allows(&a));
    if fits || ASKED.swap(true, Ordering::SeqCst) {
        return;
    }
    let script = setup_script(program, port).replace('"', "\\\"");
    let outer = format!(
        "Start-Process powershell -Verb RunAs -Wait -WindowStyle Hidden -ArgumentList '-NoProfile','-Command',\"{}\"",
        script.replace('"', "`\"")
    );
    let _ = crate::proc::command("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", &outer])
        .status();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rule_is_for_the_host_and_the_tailnet_only() {
        let s = setup_script(Path::new(r"C:\a b\shellrunner-host.exe"), 47615);
        assert!(s.contains("localport=47615"));
        assert!(s.contains(r"program='C:\a b\shellrunner-host.exe'"));
        assert!(s.contains("remoteip=100.64.0.0/10"));
        assert!(s.contains("profile=any"));
        assert!(s.find("delete rule").unwrap() < s.find("add rule").unwrap());
    }

    #[test]
    fn only_an_enabled_inbound_allow_rule_for_every_profile_counts() {
        assert!(rule_allows("Allow|Any|True|Inbound\n"));
        assert!(rule_allows("Allow|Domain, Private, Public|True|Inbound\n"));
        assert!(!rule_allows("Block|Any|True|Inbound\n"));
        assert!(!rule_allows("Allow|Private|True|Inbound\n"));
        assert!(!rule_allows("Allow|Any|False|Inbound\n"));
        assert!(!rule_allows(""));
    }

    #[test]
    fn an_existing_rule_is_recognised() {
        let shown = "Rule Name: shellrunner remote control\nProfiles: Domain,Private,Public\nAction: Allow\nProgram: C:\\a\\shellrunner-host.exe\nLocalPort: 47615\nRemoteIP: 100.64.0.0/10\n";
        let p = Path::new(r"C:\a\shellrunner-host.exe");
        assert!(rule_fits(shown, p, 47615));
        let any = shown.replace("Domain,Private,Public", "Any");
        let german = "Regelname: shellrunner remote control\nProfile: Domäne,Privat,Öffentlich\nAktion: Zulassen\nProgramm: C:\\a\\shellrunner-host.exe\nLokaler Port: 47615\nRemote-IP: 100.64.0.0/10\n";
        assert!(rule_fits(german, p, 47615));
        assert!(rule_fits(&any, p, 47615));
        assert!(!rule_fits(&any, p, 47616));
        assert!(!rule_fits(
            &any,
            Path::new(r"C:\b\shellrunner-host.exe"),
            47615
        ));
    }
}
