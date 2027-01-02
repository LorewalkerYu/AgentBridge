#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod antigravity;
mod codex;
mod mcp_client;
mod tools;
mod tray;

#[tauri::command]
fn tray_available(app: tauri::AppHandle) -> bool {
    app.tray_by_id(tray::ID).is_some()
}

#[tauri::command]
fn bridge_status(state: tauri::State<bridge_core::Bridge>) -> bridge_core::Status {
    state.status()
}

type Service = tauri::async_runtime::Mutex<Option<bridge_server::Server>>;

#[tauri::command]
fn normalize_directory(cwd: String) -> Result<String, &'static str> {
    bridge_acp::normalize_directory(&cwd)
}

#[tauri::command]
async fn connect_session(
    service: tauri::State<'_, Service>,
    id: String,
    alias: String,
    source: bridge_core::SessionSource,
    cwd: Option<String>,
    allowed_models: Option<Vec<String>>,
) -> Result<(), String> {
    let generation = {
        let guard = service.lock().await;
        let server = guard.as_ref().ok_or("请先启动服务")?;
        if server.connected(&id) {
            return Err("会话已连接".into());
        }
        server.generation()
    };
    let client = bridge_acp::Client::connect(id, cwd.as_deref()).await?;
    let mut guard = service.lock().await;
    let server = guard
        .as_mut()
        .filter(|s| s.generation() == generation)
        .ok_or("服务已停止或重启")?;
    server
        .attach(client, &alias, source, allowed_models)
        .map_err(String::from)
}

#[tauri::command]
async fn send_text(
    service: tauri::State<'_, Service>,
    id: String,
    text: String,
) -> Result<String, String> {
    service
        .lock()
        .await
        .as_ref()
        .ok_or("服务已停止")?
        .send_text(&id, &text)
        .map_err(String::from)
}
#[tauri::command]
async fn confirm_reply(service: tauri::State<'_, Service>, mid: String) -> Result<(), String> {
    service
        .lock()
        .await
        .as_ref()
        .ok_or("服务已停止")?
        .confirm(&mid)
        .map_err(String::from)
}
#[tauri::command]
async fn snapshot(
    service: tauri::State<'_, Service>,
    revision: Option<u64>,
) -> Result<Option<serde_json::Value>, String> {
    Ok(service
        .lock()
        .await
        .as_ref()
        .and_then(|s| s.snapshot(revision)))
}
#[tauri::command]
async fn control(
    service: tauri::State<'_, Service>,
    id: String,
    action: String,
    value: Option<String>,
) -> Result<(), String> {
    service
        .lock()
        .await
        .as_mut()
        .ok_or("服务已停止")?
        .control(&id, &action, value.as_deref())
        .await
}

#[tauri::command]
async fn set_service(
    app: tauri::AppHandle,
    state: tauri::State<'_, bridge_core::Bridge>,
    service: tauri::State<'_, Service>,
    port: Option<u16>,
) -> Result<bridge_core::Status, String> {
    let mut running = service.lock().await;
    if let Some(port) = port {
        if running.is_none() {
            let server = bridge_server::Server::start_with_tools(port, tools::load(&app)?)
                .await
                .map_err(|e| e.to_string())?;
            state.set_port(Some(server.port));
            *running = Some(server);
        }
    } else if let Some(server) = running.take() {
        state.set_port(None);
        server.stop().await.map_err(|e| e.to_string())?;
    }
    Ok(state.status())
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            tray::show_main(app);
        }))
        .manage(Service::new(None))
        .manage(tray::CloseRequests::default())
        .manage(bridge_core::Bridge::default())
        .setup(|app| {
            // Without a working tray the close button must still exit normally.
            if let Err(err) = tray::install(app) {
                eprintln!("系统托盘不可用: {err}");
            }
            Ok(())
        })
        .on_window_event(tray::on_window_event)
        .invoke_handler(tauri::generate_handler![
            bridge_status,
            tray_available,
            tray::watch_close,
            tray::close_main,
            codex::codex_mcp,
            antigravity::antigravity_mcp,
            tools::mcp_tools,
            set_service,
            normalize_directory,
            connect_session,
            send_text,
            snapshot,
            confirm_reply,
            control
        ])
        .run(tauri::generate_context!())
        .expect("Failed to start AgentBridge");
}
