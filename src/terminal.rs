use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const OUTPUT_LIMIT: usize = 64 * 1024;
const CWD_MARKER: &str = "__LAZY_AGENT_CWD__";

#[derive(Debug)]
pub(crate) struct RequestResult {
    pub(crate) stdout: String,
    pub(crate) stderr: String,
    pub(crate) exit_code: i32,
    pub(crate) working_directory: PathBuf,
}

impl RequestResult {
    pub(crate) fn into_text(self) -> String {
        format!(
            "exit_code: {}\nworking_directory: {}\nstdout:\n{}\nstderr:\n{}",
            self.exit_code,
            self.working_directory.display(),
            limit_output(self.stdout),
            limit_output(self.stderr),
        )
    }
}

/// The only command execution entry point exposed to the agent's request tool.
/// Every request starts in the last known directory and reports the resulting
/// directory so directory changes persist across sequential tool calls.
pub(crate) fn request(
    command: &str,
    working_directory: &mut PathBuf,
) -> Result<RequestResult, String> {
    let command = command.trim();
    if command.is_empty() {
        return Err("request.command must not be empty".into());
    }
    if command.len() > 16 * 1024 {
        return Err("request.command exceeds the 16 KiB limit".into());
    }

    if !working_directory.is_dir() {
        *working_directory = std::env::current_dir()
            .map_err(|error| format!("Could not resolve the current directory: {error}"))?;
    }

    let output = run_shell(command, working_directory)?;
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    let (stdout, next_directory) = extract_working_directory(stdout, working_directory);
    *working_directory = next_directory.clone();

    Ok(RequestResult {
        stdout,
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        exit_code: output.status.code().unwrap_or(-1),
        working_directory: next_directory,
    })
}

#[cfg(windows)]
fn run_shell(command: &str, working_directory: &Path) -> Result<Output, String> {
    let script = format!(
        "$ErrorActionPreference = 'Continue'; Set-Location -LiteralPath $env:LAZY_AGENT_CWD; $global:LASTEXITCODE = 0; Invoke-Expression $env:LAZY_AGENT_COMMAND; $lazyExit = if ($?) {{ if ($null -eq $LASTEXITCODE) {{ 0 }} else {{ $LASTEXITCODE }} }} else {{ 1 }}; [Console]::Out.WriteLine('{CWD_MARKER}' + (Get-Location).Path); exit $lazyExit"
    );
    Command::new("powershell.exe")
        .args([
            "-NoLogo",
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            &script,
        ])
        .env("LAZY_AGENT_CWD", working_directory)
        .env("LAZY_AGENT_COMMAND", command)
        .output()
        .map_err(|error| format!("Could not start PowerShell: {error}"))
}

#[cfg(unix)]
fn run_shell(command: &str, working_directory: &Path) -> Result<Output, String> {
    let script = format!(
        "cd \"$LAZY_AGENT_CWD\" || exit 125; eval \"$LAZY_AGENT_COMMAND\"; lazy_exit=$?; printf '\\n{CWD_MARKER}%s\\n' \"$PWD\"; exit \"$lazy_exit\""
    );
    Command::new("/bin/sh")
        .arg("-c")
        .arg(script)
        .env("LAZY_AGENT_CWD", working_directory)
        .env("LAZY_AGENT_COMMAND", command)
        .output()
        .map_err(|error| format!("Could not start the system shell: {error}"))
}

#[cfg(not(any(unix, windows)))]
fn run_shell(_command: &str, _working_directory: &Path) -> Result<Output, String> {
    Err("Terminal requests are supported on Windows and Unix-like systems.".into())
}

fn extract_working_directory(stdout: String, current: &Path) -> (String, PathBuf) {
    if let Some((before, marker_and_path)) = stdout.rsplit_once(CWD_MARKER) {
        let path = PathBuf::from(marker_and_path.trim());
        if path.is_dir() {
            return (before.trim_end_matches(['\r', '\n']).to_string(), path);
        }
    }
    (stdout, current.to_path_buf())
}

fn limit_output(value: String) -> String {
    if value.len() <= OUTPUT_LIMIT {
        return value;
    }
    let mut boundary = OUTPUT_LIMIT;
    while !value.is_char_boundary(boundary) {
        boundary -= 1;
    }
    format!("{}\n[output truncated at 64 KiB]", &value[..boundary])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_empty_commands() {
        let mut cwd = std::env::current_dir().unwrap();
        assert!(request("  ", &mut cwd)
            .unwrap_err()
            .contains("must not be empty"));
    }

    #[test]
    fn runs_a_command_and_returns_exit_status() {
        let mut cwd = std::env::current_dir().unwrap();
        #[cfg(windows)]
        let command = "Write-Output 'request-ok'";
        #[cfg(unix)]
        let command = "printf request-ok";
        let result = request(command, &mut cwd).unwrap();
        assert_eq!(result.exit_code, 0);
        assert!(result.stdout.contains("request-ok"));
    }

    #[test]
    fn persists_directory_changes_between_requests() {
        let mut cwd = std::env::current_dir().unwrap();
        let original = cwd.clone();
        #[cfg(windows)]
        let command = "Set-Location ..";
        #[cfg(unix)]
        let command = "cd ..";
        let first = request(command, &mut cwd).unwrap();
        assert_eq!(first.exit_code, 0);
        assert_ne!(cwd, original);
        #[cfg(windows)]
        let command = "Get-Location";
        #[cfg(unix)]
        let command = "pwd";
        let second = request(command, &mut cwd).unwrap();
        assert_eq!(second.exit_code, 0);
        assert_eq!(second.working_directory, cwd);
    }
}
