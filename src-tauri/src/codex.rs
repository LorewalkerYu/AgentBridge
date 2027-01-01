//! Manage only the fixed "agentbridge" HTTP entry via the Codex CLI.
use serde::Serialize;
use serde_json::Value;
use std::{
    env,
    path::{Path, PathBuf},
    process::{Output, Stdio},
    time::Duration,
};
use tokio::process::Command;

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Registration {
    Missing,
    Registered,
    DifferentPort,
    Conflict,
}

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
    if transport["url"] == url {
        return Registration::Registered;
    }
    let previous_port = transport["url"]
        .as_str()
        .and_then(|s| s.strip_prefix("http://127.0.0.1:"))
        .and_then(|s| s.strip_suffix("/mcp"))
        .and_then(|s| s.parse::<u16>().ok());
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
    if previous_port.is_some() && !customized {
        Registration::DifferentPort
    } else {
        Registration::Conflict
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
pub async fn codex_mcp(port: u16, register: bool) -> Result<Registration, &'static str> {
    if port == 0 {
        return Err("端口无效");
    }
    let cli = find_cli()
        .await
        .ok_or("未找到 Codex CLI，请安装 Codex 或将 CLI 加入 PATH")?;
    let url = format!("http://127.0.0.1:{port}/mcp");
    let current = inspect(&cli, &url).await?;
    if !register || !matches!(current, Registration::Missing | Registration::DifferentPort) {
        return Ok(current);
    }
    let mut cmd = command(&cli);
    cmd.args(["mcp", "add", "agentbridge", "--url", &url]);
    if !run(cmd).await?.status.success() {
        return Err("注册失败，请检查 Codex 配置写入权限");
    }
    if inspect(&cli, &url).await? != Registration::Registered {
        return Err("未能确认注册结果，请重新检测");
    }
    Ok(Registration::Registered)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_plain_agentbridge_urls_can_be_updated() {
        let target = "http://127.0.0.1:12821/mcp";
        let mut cfg = json!({"name":"agentbridge","enabled":true,"transport":{"type":"streamable_http","url":target,"http_headers_helper_env_vars":[]}});
        assert_eq!(classify(&cfg, target), Registration::Registered);
        cfg["transport"]["url"] = json!("http://127.0.0.1:12345/mcp");
        assert_eq!(classify(&cfg, target), Registration::DifferentPort);
        for url in ["https://example.org/mcp", "http://127.0.0.1:12345/other"] {
            let mut other = cfg.clone();
            other["transport"]["url"] = json!(url);
            assert_eq!(classify(&other, target), Registration::Conflict);
        }
        cfg["transport"]["http_headers"] = json!({"x-custom":"value"});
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
                codex_mcp(12821, false).await.unwrap(),
                Registration::Missing
            );
            assert_eq!(
                codex_mcp(12821, true).await.unwrap(),
                Registration::Registered
            );
            assert_eq!(
                codex_mcp(12822, false).await.unwrap(),
                Registration::DifferentPort
            );
            assert_eq!(
                codex_mcp(12822, true).await.unwrap(),
                Registration::Registered
            );
            assert_eq!(
                codex_mcp(12822, false).await.unwrap(),
                Registration::Registered
            );
        });
    }
}
