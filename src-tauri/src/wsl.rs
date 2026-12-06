//! WSL2: wmux startet alle Terminals als bash in der Standard-Distribution.
//! Hier wird geprüft, ob WSL2 nutzbar ist, und ermittelt, wo das Linux-Home liegt.

use serde::Serialize;
use std::io::{ErrorKind, Read};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

/// Interne Distributionen anderer Programme, nie als Arbeitsumgebung nehmen
const INTERNAL: [&str; 3] = ["docker-desktop", "podman-machine", "rancher-desktop"];

/// So lange darf ein Aufruf von wsl.exe dauern (Kaltstart der VM eingerechnet).
/// Hängt der WSL-Dienst, soll wmux trotzdem starten, dann mit Git Bash oder PowerShell.
const TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Serialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub struct WslInfo {
    ok: bool,
    distro: Option<String>,
    /// Linux-Pfad, z. B. /home/max
    home: Option<String>,
    /// Derselbe Ordner aus Windows-Sicht, z. B. \\wsl.localhost\Ubuntu\home\max
    unc_home: Option<String>,
    /// Was fehlt, für den Hinweis an den Nutzer
    problem: Option<String>,
    /// Befehl, der das Problem behebt
    fix: Option<String>,
}

fn wsl(args: &[&str]) -> std::io::Result<Output> {
    let mut cmd = Command::new("wsl.exe");
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = cmd.spawn()?;
    // Ausgabe nebenher lesen, damit eine volle Pipe wsl.exe nicht anhält
    let mut stdout = child.stdout.take().ok_or(ErrorKind::BrokenPipe)?;
    let reader = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = stdout.read_to_end(&mut buf);
        buf
    });
    let deadline = Instant::now() + TIMEOUT;
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            return Err(ErrorKind::TimedOut.into());
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    Ok(Output {
        status,
        stdout: reader.join().unwrap_or_default(),
        stderr: Vec::new(),
    })
}

fn timed_out(res: &std::io::Result<Output>) -> bool {
    res.as_ref().is_err_and(|e| e.kind() == ErrorKind::TimedOut)
}

/// `wsl.exe -l -v` schreibt UTF-16LE
fn decode(bytes: &[u8]) -> String {
    if bytes.len() >= 2 && bytes.iter().skip(1).step_by(2).take(8).all(|b| *b == 0) {
        let u16s: Vec<u16> = bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes(*c))
            .collect();
        String::from_utf16_lossy(&u16s)
    } else {
        String::from_utf8_lossy(bytes).into_owned()
    }
}

struct Distro {
    name: String,
    default: bool,
    version: String,
}

fn parse_list(text: &str) -> Vec<Distro> {
    text.lines()
        .skip(1)
        .filter_map(|line| {
            let line = line.trim_matches(|c: char| c.is_whitespace() || c == '\0');
            if line.is_empty() {
                return None;
            }
            let default = line.starts_with('*');
            let mut cols = line.trim_start_matches('*').split_whitespace();
            let name = cols.next()?.to_string();
            // Letzte Spalte: der Zustand ist übersetzt und kann aus mehreren Wörtern bestehen
            // („Wird ausgeführt“)
            let version = cols.last().unwrap_or("").to_string();
            Some(Distro {
                name,
                default,
                version,
            })
        })
        .filter(|d| !INTERNAL.iter().any(|p| d.name.starts_with(p)))
        .collect()
}

fn problem(problem: &str, fix: &str) -> WslInfo {
    WslInfo {
        problem: Some(problem.into()),
        fix: Some(fix.into()),
        ..Default::default()
    }
}

fn detect() -> WslInfo {
    let list = wsl(&["-l", "-v"]);
    if timed_out(&list) {
        return problem("WSL antwortet nicht.", "wsl --shutdown");
    }
    let list = match list {
        Ok(out) if out.status.success() => decode(&out.stdout),
        // Auch ohne installierte Distribution endet `wsl -l -v` mit einem Fehler
        _ => return problem(
            "WSL oder eine Linux-Distribution fehlt. wmux startet alle Terminals in WSL2 mit bash.",
            "wsl --install",
        ),
    };
    let distros = parse_list(&list);
    let Some(d) = distros.iter().find(|d| d.default).or(distros.first()) else {
        return problem(
            "In WSL ist noch keine Linux-Distribution installiert.",
            "wsl --install -d Ubuntu",
        );
    };
    if d.version != "2" {
        return problem(
            &format!("„{}“ läuft noch mit WSL 1. wmux braucht WSL2.", d.name),
            &format!("wsl --set-version {} 2", d.name),
        );
    }

    let probe = wsl(&[
        "-d",
        &d.name,
        "-e",
        "sh",
        "-c",
        // `|| true`: fehlt bash, soll der Hinweis unten kommen statt „ließ sich nicht starten“
        r#"echo "$HOME"; wslpath -w "$HOME"; command -v bash || true"#,
    ]);
    if timed_out(&probe) {
        return problem(&format!("„{}“ antwortet nicht.", d.name), "wsl --shutdown");
    }
    let text = match probe {
        Ok(out) if out.status.success() => String::from_utf8_lossy(&out.stdout).into_owned(),
        _ => {
            return problem(
                &format!("„{}“ ließ sich nicht starten.", d.name),
                &format!("wsl -d {}", d.name),
            )
        }
    };
    let mut lines = text.lines().map(str::trim);
    let home = lines
        .next()
        .filter(|s| s.starts_with('/'))
        .map(str::to_owned);
    let unc_home = lines
        .next()
        .filter(|s| s.starts_with(r"\\"))
        .map(str::to_owned);
    if lines.next().is_none_or(str::is_empty) {
        return problem(
            &format!("In „{}“ ist bash nicht installiert.", d.name),
            &format!("wsl -d {} -u root -- apt-get install -y bash", d.name),
        );
    }

    WslInfo {
        ok: home.is_some(),
        distro: Some(d.name.clone()),
        home,
        unc_home,
        problem: None,
        fix: None,
    }
}

pub async fn status() -> WslInfo {
    tauri::async_runtime::spawn_blocking(detect)
        .await
        .unwrap_or_else(|_| problem("WSL konnte nicht geprüft werden.", "wsl --status"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_list_and_skips_internal_distros() {
        let text = "  NAME                      STATE           VERSION\n\
                    * Ubuntu                    Stopped         2\n  \
                    docker-desktop            Stopped         2\n  \
                    podman-machine-default    Running         2\n  \
                    Debian                    Stopped         1\n";
        let d = parse_list(text);
        assert_eq!(d.len(), 2);
        assert_eq!(d[0].name, "Ubuntu");
        assert!(d[0].default);
        assert_eq!(d[0].version, "2");
        assert_eq!(d[1].name, "Debian");
        assert_eq!(d[1].version, "1");
    }

    #[test]
    fn parses_translated_state_with_spaces() {
        let text = "  NAME      STATE              VERSION\n\
                    * Ubuntu    Wird ausgeführt    2\n";
        let d = parse_list(text);
        assert_eq!(d[0].name, "Ubuntu");
        assert_eq!(d[0].version, "2");
    }

    #[test]
    fn decodes_utf16() {
        let s: Vec<u8> = "NAME\n"
            .encode_utf16()
            .flat_map(|u| u.to_le_bytes())
            .collect();
        assert_eq!(decode(&s), "NAME\n");
        assert_eq!(decode(b"NAME\n"), "NAME\n");
    }
}
