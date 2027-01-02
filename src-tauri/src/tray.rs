use crate::Service;
use std::{sync::Mutex, time::Duration};
use tauri::{
    image::Image,
    ipc::Channel,
    menu::{Menu, MenuItem, PredefinedMenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Manager,
};

pub const ID: &str = "agentbridge";

#[derive(Default)]
pub struct CloseRequests(Mutex<Option<Channel<()>>>);

#[tauri::command]
pub fn watch_close(requests: tauri::State<CloseRequests>, events: Channel<()>) {
    *requests.0.lock().unwrap() = Some(events);
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CloseAction {
    Tray,
    Quit,
}

#[tauri::command]
pub fn close_main(app: AppHandle, action: CloseAction) -> Result<(), &'static str> {
    match action {
        CloseAction::Tray => {
            app.tray_by_id(ID).ok_or("托盘不可用，窗口已保留")?;
            app.get_webview_window("main")
                .ok_or("找不到主窗口")?
                .hide()
                .map_err(|_| "无法隐藏窗口，请重试")?;
        }
        CloseAction::Quit => quit(&app),
    }
    Ok(())
}

pub fn on_window_event(window: &tauri::Window, event: &tauri::WindowEvent) {
    if let tauri::WindowEvent::CloseRequested { api, .. } = event {
        if window.label() != "main" || window.app_handle().tray_by_id(ID).is_none() {
            return;
        }
        // Until the UI has registered its handler, keep normal Windows close behavior.
        let events = window.state::<CloseRequests>().0.lock().unwrap().clone();
        if events.is_some_and(|channel| channel.send(()).is_ok()) {
            api.prevent_close();
        }
    }
}

pub fn show_main(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        if window.is_minimized().unwrap_or(false) {
            let _ = window.unminimize();
        }
        let _ = window.set_focus();
    }
}

fn quit(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        // Stop workers and release the listener. A stalled HTTP client must not prevent exit.
        let shutdown = async {
            let service = app.state::<Service>();
            let mut running = service.lock().await;
            if let Some(server) = running.take() {
                app.state::<bridge_core::Bridge>().set_port(None);
                let _ = server.stop().await;
            }
        };
        let _ = tokio::time::timeout(Duration::from_secs(3), shutdown).await;
        app.exit(0);
    });
}

#[derive(Default, PartialEq)]
struct Status {
    port: Option<u16>,
    connected: usize,
    approvals: usize,
}

impl Status {
    fn label(&self) -> String {
        let Some(port) = self.port else {
            return "服务已停止".into();
        };
        let mut text = format!("端口 {port} · 已连接 {} 个会话", self.connected);
        if self.approvals > 0 {
            text.push_str(&format!(" · {} 条待审批", self.approvals));
        }
        text
    }
}

// Use the embedded application icon at the current Windows DPI.
fn with_badge(icon: &Image<'_>) -> Image<'static> {
    let (width, height) = (icon.width(), icon.height());
    let radius = width.min(height) as i32 / 4;
    let mut rgba = icon.rgba().to_vec();
    for (index, pixel) in rgba.chunks_exact_mut(4).enumerate() {
        let x = (index as u32 % width) as i32 - (width as i32 - radius - 1);
        let y = (index as u32 / width) as i32 - radius;
        let distance = x * x + y * y;
        if distance <= radius * radius {
            pixel.copy_from_slice(if distance * 16 <= 9 * radius * radius {
                &[255, 154, 34, 255]
            } else {
                &[34, 53, 62, 255]
            });
        }
    }
    Image::new_owned(rgba, width, height)
}

pub fn install(app: &tauri::App) -> Result<(), Box<dyn std::error::Error>> {
    let icon = app
        .default_window_icon()
        .ok_or("未找到应用图标")?
        .clone()
        .to_owned();
    let badge = with_badge(&icon);
    let show = MenuItem::with_id(app, "show", "显示主窗口", true, None::<&str>)?;
    let status = MenuItem::new(app, Status::default().label(), false, None::<&str>)?;
    let separator = PredefinedMenuItem::separator(app)?;
    let exit = MenuItem::with_id(app, "quit", "退出 AgentBridge", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&show, &status, &separator, &exit])?;
    TrayIconBuilder::with_id(ID)
        .icon(icon.clone())
        .tooltip(format!("AgentBridge · {}", Status::default().label()))
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "show" => show_main(app),
            "quit" => quit(app),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if matches!(
                event,
                TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                }
            ) {
                show_main(tray.app_handle());
            }
        })
        .build(app)?;

    // Hidden WebViews can throttle their timers. Observe approvals from Rust instead.
    let app = app.handle().clone();
    tauri::async_runtime::spawn(async move {
        let mut last = Status::default();
        loop {
            tokio::time::sleep(Duration::from_secs(1)).await;
            let next = {
                let service = app.state::<Service>();
                let running = service.lock().await;
                if let Some(server) = running.as_ref() {
                    let (connected, approvals) = server.session_counts();
                    Status {
                        port: Some(server.port),
                        connected,
                        approvals,
                    }
                } else {
                    Status::default()
                }
            };
            if next == last {
                continue;
            }
            let Some(tray) = app.tray_by_id(ID) else {
                break;
            };
            let label = next.label();
            let _ = status.set_text(&label);
            let _ = tray.set_tooltip(Some(format!("AgentBridge · {label}")));
            if (next.approvals > 0) != (last.approvals > 0) {
                let _ = tray.set_icon(Some(if next.approvals > 0 {
                    badge.clone()
                } else {
                    icon.clone()
                }));
            }
            last = next;
        }
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(all(windows, feature = "custom-protocol"))]
    #[test]
    #[ignore = "opens an isolated Windows test window and tray icon"]
    fn native_tray_lifecycle() {
        use std::net::{Ipv4Addr, TcpListener, TcpStream};
        let mut context = tauri::generate_context!();
        context.config_mut().identifier =
            format!("local.agentbridge.traytest-{}", std::process::id());
        context.config_mut().app.windows[0].title = "AgentBridge 托盘测试".into();
        let server = tauri::async_runtime::block_on(bridge_server::Server::start(0)).unwrap();
        let address = (Ipv4Addr::LOCALHOST, server.port);
        let (tx, rx) = std::sync::mpsc::channel();
        let app = tauri::Builder::default()
            .any_thread()
            .manage(CloseRequests::default())
            .invoke_handler(tauri::generate_handler![crate::tray_available,watch_close,close_main])
            .manage(Service::new(Some(server)))
            .manage(bridge_core::Bridge::default())
            .on_window_event(on_window_event)
            .setup(move |app| {
                install(app)?;
                let handle = app.handle().clone();
                std::thread::spawn(move || {
                    let checked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        assert!(handle.tray_by_id(ID).is_some());
                        let window = handle.get_webview_window("main").unwrap();
                        let wait_until = |condition: &dyn Fn() -> bool| {
                            for _ in 0..120 {
                                if condition() { return; }
                                std::thread::sleep(Duration::from_millis(100));
                            }
                            panic!("timed out waiting for close dialog or window");
                        };
                        wait_until(&||handle.state::<CloseRequests>().0.lock().unwrap().is_some());
                        window.close().unwrap();
                        std::thread::sleep(Duration::from_millis(350));
                        assert!(window.is_visible().unwrap());
                        window.eval("document.querySelector('dialog.close-choice[open] .end button')?.click()").unwrap();
                        std::thread::sleep(Duration::from_millis(200));
                        assert!(window.is_visible().unwrap());
                        window.close().unwrap();
                        window.eval("const timer = setInterval(()=>{ const button=document.querySelector('dialog.close-choice[open] [data-tray]'); if(button){clearInterval(timer);button.click()} },100)").unwrap();
                        wait_until(&|| !window.is_visible().unwrap());
                        TcpStream::connect(address).unwrap();
                        show_main(&handle);
                        wait_until(&|| window.is_visible().unwrap());
                    }));
                    let _ = tx.send(checked.is_ok());
                    close_main(handle, CloseAction::Quit).unwrap();
                });
                Ok(())
            })
            .build(context)
            .unwrap();
        assert_eq!(app.run_return(|_, _| {}), 0);
        assert_eq!(rx.try_recv(), Ok(true));
        TcpListener::bind(address).unwrap();
    }

    #[test]
    fn status_and_approval_indicator() {
        assert_eq!(Status::default().label(), "服务已停止");
        let mut status = Status {
            port: Some(12821),
            connected: 2,
            approvals: 0,
        };
        assert_eq!(status.label(), "端口 12821 · 已连接 2 个会话");
        status.approvals = 1;
        assert!(status.label().ends_with("1 条待审批"));
        for size in [16, 32, 64] {
            let original = Image::new_owned(vec![0; (size * size * 4) as usize], size, size);
            let marked = with_badge(&original);
            assert_eq!(marked.width(), size);
            assert!(marked
                .rgba()
                .chunks_exact(4)
                .any(|p| p == [255, 154, 34, 255]));
            assert!(original.rgba().iter().all(|v| *v == 0));
        }
    }
}
