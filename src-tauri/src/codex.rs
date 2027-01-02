//! Manage only the fixed "agentbridge" HTTP entry via the Codex CLI.
use crate::mcp_client::{exact_endpoint, local_endpoint, Action, Registration};
use serde_json::Value;
use std::{
    env,
    path::{Path, PathBuf},
    process::{Output, Stdio},
    time::Duration,
};
use tokio::process::Command;

fn command(path: &Path) -> Command {
    let mut cmd = Command::new(path);
    #[cfg(windows)]
    cmd.creation_flags(0x08000000);
    cmd.stdin(Stdio::null()).kill_on_drop(true);
    cmd
}

async fn run(mut cmd: Command) -> Result<Output, &'static str> {
    tokio::time::timeout(Duration::from_secs(15), cmd.output())
        .await
        .map_err(|_| "Codex 命令超时，请重新检测注册状态")?
        .map_err(|_| "无法执行 Codex 命令，请检查本机安装和权限")
}

async fn find_cli() -> Option<PathBuf> {
    let path = env::var_os("PATH").unwrap_or_default();
    let cli = env::split_paths(&path)
        .filter(|p| p.is_absolute())
        .flat_map(|dir| ["codex.exe", "codex.cmd"].map(|name| dir.join(name)))
        .find(|p| p.is_file());
    if cli.is_some() {
        return cli;
    }
    // Store installations may only put the CLI on PATH inside Codex itself.
    let shell = PathBuf::from(env::var_os("SystemRoot")?)
        .join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
    let mut cmd = command(&shell);
    cmd.args(["-NoProfile","-NonInteractive","-Command",
        "[Console]::OutputEncoding=[Text.Encoding]::UTF8; (Get-AppxPackage -Name OpenAI.Codex).InstallLocation"]);
    let out = run(cmd).await.ok()?;
    let root = PathBuf::from(
        std::str::from_utf8(&out.stdout)
            .ok()?
            .trim()
            .trim_start_matches('\u{feff}'),
    );
    let cli = root.join(r"app\resources\codex.exe");
    (out.status.success() && root.is_absolute() && cli.is_file()).then_some(cli)
}

fn classify(config: &Value, url: &str) -> Registration {
    let transport = &config["transport"];
    if config["name"] != "agentbridge"
        || config["enabled"] != true
        || transport["type"] != "streamable_http"
    {
        return Registration::Conflict;
    }
    // mcp add replaces an existing entry. Do not drop credentials, filters or custom settings.
    let customized = config
        .as_object()
        .unwrap()
        .iter()
        .any(|(k, v)| !matches!(k.as_str(), "name" | "enabled" | "transport") && !v.is_null())
        || transport.as_object().unwrap().iter().any(|(k, v)| {
            !matches!(k.as_str(), "type" | "url")
                && !v.is_null()
                && !(k == "http_headers_helper_env_vars" && v.as_array().is_some_and(Vec::is_empty))
        });
    // Keep the old numeric URL manageable so an existing registration can be updated.
    if customized
        || !transport["url"]
            .as_str()
            .is_some_and(|s| local_endpoint(s) || exact_endpoint(s, "localhost"))
    {
        Registration::Conflict
    } else if transport["url"] == url {
        Registration::Registered
    } else {
        Registration::DifferentPort
    }
}

async fn inspect(cli: &Path, url: &str) -> Result<Registration, &'static str> {
    let mut cmd = command(cli);
    cmd.args(["mcp", "get", "agentbridge", "--json"]);
    let out = run(cmd).await?;
    if !out.status.success() {
        return if String::from_utf8_lossy(&out.stderr)
            .contains("No MCP server named 'agentbridge' found")
        {
            Ok(Registration::Missing)
        } else {
            Err("无法读取 Codex MCP 配置，请检查 Codex CLI 版本或配置文件")
        };
    }
    let config = serde_json::from_slice(&out.stdout).map_err(|_| "无法识别 Codex 返回的配置")?;
    Ok(classify(&config, url))
}

#[tauri::command]
pub async fn codex_mcp(port: u16, action: Action) -> Result<Registration, &'static str> {
    if port == 0 {
        return Err("端口无效");
    }
    let Some(cli) = find_cli().await else {
        return Ok(Registration::Unavailable);
    };
    // Windows proxy exclusions may match literal localhost but not the 127.* wildcard in Codex.
    let url = format!("http://localhost:{port}/mcp");
    let current = inspect(&cli, &url).await?;
    let mut cmd = command(&cli);
    let expected = match (action, &current) {
        (Action::Register, Registration::Missing | Registration::DifferentPort) => {
            cmd.args(["mcp", "add", "agentbridge", "--url", &url]);
            Registration::Registered
        }
        (Action::Remove, Registration::Registered | Registration::DifferentPort) => {
            cmd.args(["mcp", "remove", "agentbridge"]);
            Registration::Missing
        }
        _ => return Ok(current),
    };
    if !run(cmd).await?.status.success() {
        return Err("未能修改 Codex 的 MCP 配置，请检查写入权限");
    }
    if inspect(&cli, &url).await? != expected {
        return Err("未能确认 Codex 配置，请重新检测");
    }
    Ok(expected)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_plain_agentbridge_urls_can_be_updated() {
        let target = "http://localhost:12821/mcp";
        let mut cfg = json!({"name":"agentbridge","enabled":true,"transport":{"type":"streamable_http","url":target,"http_headers_helper_env_vars":[]}});
        assert_eq!(classify(&cfg, target), Registration::Registered);
        for url in [
            "http://127.0.0.1:12821/mcp",
            "http://127.0.0.1:12345/mcp",
            "http://localhost:12345/mcp",
        ] {
            cfg["transport"]["url"] = json!(url);
            assert_eq!(classify(&cfg, target), Registration::DifferentPort);
        }
        for url in [
            "https://example.org/mcp",
            "http://127.0.0.1:12345/other",
            "http://localhost.example.org:12821/mcp",
            "http://localhost:12821/mcp?custom=1",
            "http://localhost:0/mcp",
        ] {
            let mut other = cfg.clone();
            other["transport"]["url"] = json!(url);
            assert_eq!(classify(&other, target), Registration::Conflict);
        }
        cfg["transport"]["http_headers"] = json!({"x-custom":"value"});
        assert_eq!(classify(&cfg, target), Registration::Conflict);
        cfg["transport"]["url"] = json!(target);
        assert_eq!(classify(&cfg, target), Registration::Conflict);
        cfg["enabled"] = json!(false);
        assert_eq!(classify(&cfg, target), Registration::Conflict);
    }

    #[test]
    #[ignore = "run only with a dedicated temporary CODEX_HOME and the real Codex CLI"]
    fn isolated_registration() {
        let home = PathBuf::from(env::var_os("CODEX_HOME").unwrap())
            .canonicalize()
            .unwrap();
        assert!(home.ends_with("agentbridge-codex-test") && !home.join("config.toml").exists());
        tauri::async_runtime::block_on(async {
            assert_eq!(
                codex_mcp(12821, Action::Check).await.unwrap(),
                Registration::Missing
            );
            assert_eq!(
                codex_mcp(12821, Action::Register).await.unwrap(),
                Registration::Registered
            );
            assert_eq!(
                codex_mcp(12822, Action::Check).await.unwrap(),
                Registration::DifferentPort
            );
            assert_eq!(
                codex_mcp(12822, Action::Register).await.unwrap(),
                Registration::Registered
            );
            assert_eq!(
                codex_mcp(12822, Action::Check).await.unwrap(),
                Registration::Registered
            );
            assert_eq!(
                codex_mcp(12822, Action::Remove).await.unwrap(),
                Registration::Missing
            );
            assert_eq!(
                codex_mcp(12822, Action::Check).await.unwrap(),
                Registration::Missing
            );
        });
    }
}
