//! Local desktop settings only. Never accept configuration via MCP or HTTP.
use crate::Service;
use bridge_server::McpTools;
use serde::Deserialize;
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};
use tauri::Manager;

fn config_path(app: &tauri::AppHandle) -> Result<PathBuf, &'static str> {
    app.path()
        .app_config_dir()
        .map(|dir| dir.join("mcp-tools.json"))
        .map_err(|_| "无法定位工具设置目录")
}

fn read(path: &Path) -> Result<McpTools, &'static str> {
    match fs::read(path) {
        Ok(data) => serde_json::from_slice(&data)
            .map_err(|_| "mcp-tools.json 格式错误，请检查文件或恢复默认设置"),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(McpTools::default()),
        Err(_) => Err("无法读取 mcp-tools.json，请检查文件权限"),
    }
}

pub fn load(app: &tauri::AppHandle) -> Result<McpTools, &'static str> {
    read(&config_path(app)?)
}

fn save(path: &Path, tools: &McpTools) -> Result<(), &'static str> {
    const FAILED: &str = "无法保存 MCP 工具设置，本次更改未生效";
    fs::create_dir_all(path.parent().unwrap()).map_err(|_| FAILED)?;
    let temp = path.with_extension(format!("{}.tmp", std::process::id()));
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temp)
        .map_err(|_| FAILED)?;
    let result = (|| {
        serde_json::to_writer_pretty(&mut file, tools)?;
        file.flush()?;
        file.sync_all()?;
        drop(file);
        fs::rename(&temp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result.map_err(|_| FAILED)
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum Change {
    Set { name: String, enabled: bool },
    Reset,
}

fn configure(
    path: &Path,
    server: Option<&bridge_server::Server>,
    change: Option<Change>,
) -> Result<McpTools, &'static str> {
    let mut tools = match (server, &change) {
        (_, Some(Change::Reset)) => McpTools::default(),
        (Some(running), _) => running.mcp_tools(),
        (None, _) => read(path)?,
    };
    let temporary = match change {
        None => return Ok(tools),
        Some(Change::Reset) => false,
        Some(Change::Set { name, enabled }) => {
            let temporary = name == "create_session";
            if temporary && server.is_none() {
                return Err("启动服务后才能授权新建助手");
            }
            tools.set(&name, enabled)?;
            temporary
        }
    };
    // Persist before publishing. On write failure the running policy stays intact.
    if !temporary {
        save(path, &tools)?;
    }
    if let Some(running) = server {
        running.set_mcp_tools(tools.clone());
    }
    Ok(tools)
}

#[tauri::command]
pub async fn mcp_tools(
    app: tauri::AppHandle,
    service: tauri::State<'_, Service>,
    change: Option<Change>,
) -> Result<Vec<serde_json::Value>, &'static str> {
    let guard = service.lock().await;
    Ok(configure(&config_path(&app)?, guard.as_ref(), change)?.catalog())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn enabled(tools: &McpTools, name: &str) -> bool {
        tools.catalog().iter().find(|t| t["name"] == name).unwrap()["enabled"] == true
    }
    fn set(name: &str, enabled: bool) -> Option<Change> {
        Some(Change::Set {
            name: name.into(),
            enabled,
        })
    }
    #[test]
    fn saved_choices_are_loaded_before_listening_and_creation_is_temporary() {
        let dir = std::env::temp_dir().join(format!("agentbridge-tools-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("mcp-tools.json");
        assert!(configure(&path, None, set("create_session", true)).is_err());
        assert!(configure(&path, None, set("unknown", false)).is_err());
        assert!(!path.exists());
        configure(&path, None, set("send_task", false)).unwrap();
        tauri::async_runtime::block_on(async {
            let server = bridge_server::Server::start_with_tools(0, read(&path).unwrap())
                .await
                .unwrap();
            assert!(!enabled(&server.mcp_tools(), "send_task"));
            configure(&path, Some(&server), set("create_session", true)).unwrap();
            configure(&path, Some(&server), set("get_result", false)).unwrap();
            assert!(enabled(&server.mcp_tools(), "create_session"));
            assert!(!enabled(&server.mcp_tools(), "get_result"));
            let invalid = path.join("bad");
            assert!(configure(&invalid, Some(&server), set("send_task", true)).is_err());
            assert!(!enabled(&server.mcp_tools(), "send_task"));
            server.stop().await.unwrap();
        });
        let saved = read(&path).unwrap();
        for name in ["create_session", "send_task", "get_result"] {
            assert!(!enabled(&saved, name));
        }
        fs::write(&path, "invalid").unwrap();
        assert!(read(&path).is_err());
        configure(&path, None, Some(Change::Reset)).unwrap();
        assert!(enabled(&read(&path).unwrap(), "send_task"));
        assert!(!enabled(&read(&path).unwrap(), "create_session"));
        fs::remove_file(path).unwrap();
        fs::remove_dir(dir).unwrap();
    }
}
