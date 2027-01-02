//! Loopback-only service. Message routes are for local applications.
mod api;
mod mcp;
pub use mcp::McpTools;
use std::{
    collections::HashMap,
    io,
    net::Ipv4Addr,
    sync::{atomic::Ordering, Arc, Mutex},
};
use tokio::{net::TcpListener, sync::oneshot, task::JoinHandle};

// Both desktop and MCP sessions have the same ownership and shutdown path.
// Workers only capture the inbox, never this registry.
#[derive(Default)]
struct Workers {
    handles: Mutex<HashMap<String, JoinHandle<()>>>,
    tools: Mutex<McpTools>,
    creating: tokio::sync::Mutex<()>,
    stopping: tokio::sync::watch::Sender<bool>,
}

pub struct Server {
    pub port: u16,
    generation: u64,
    inbox: api::Inbox,
    workers: Arc<Workers>,
    stop: oneshot::Sender<()>,
    task: JoinHandle<io::Result<()>>,
}
impl Server {
    pub fn generation(&self) -> u64 {
        self.generation
    }
    pub async fn start(port: u16) -> io::Result<Self> {
        Self::start_with_tools(port, McpTools::default()).await
    }
    pub async fn start_with_tools(port: u16, tools: McpTools) -> io::Result<Self> {
        let socket = TcpListener::bind((Ipv4Addr::LOCALHOST, port)).await?;
        let port = socket.local_addr()?.port();
        let (stop, wait) = oneshot::channel();
        use std::sync::atomic::AtomicU64;
        static STARTS: AtomicU64 = AtomicU64::new(0);
        let inbox = api::Inbox::default();
        let workers = Arc::new(Workers {
            tools: Mutex::new(tools),
            ..Workers::default()
        });
        let app = api::router(inbox.clone(), workers.clone());
        let cache = inbox.clone();
        let task = tokio::spawn(async move {
            let cleanup = async move {
                loop {
                    tokio::time::sleep(std::time::Duration::from_secs(60)).await;
                    cache.mailbox.lock().unwrap().cleanup();
                }
            };
            let serve = async move {
                axum::serve(socket, app)
                    .with_graceful_shutdown(async {
                        let _ = wait.await;
                    })
                    .await
            };
            tokio::select! { result=serve=>result, _=cleanup=>Ok(()) }
        });
        Ok(Self {
            port,
            generation: STARTS.fetch_add(1, Ordering::Relaxed),
            inbox,
            workers,
            stop,
            task,
        })
    }
    pub fn send_text(&self, id: &str, text: &str) -> Result<String, &'static str> {
        let mid = self
            .inbox
            .mailbox
            .lock()
            .unwrap()
            .enqueue(id, text, true)
            .map_err(|e| {
                if e == bridge_core::Error::ModelUnavailable {
                    "默认模型不可用，请在会话配置中选择模型"
                } else {
                    "会话不可用、内容为空或队列已满"
                }
            })?;
        self.inbox.wake.notify_waiters();
        Ok(mid)
    }
    pub fn snapshot(&self, revision: Option<u64>) -> Option<serde_json::Value> {
        let m = self.inbox.mailbox.lock().unwrap();
        (revision != Some(m.revision)).then(|| serde_json::json!(&*m))
    }
    pub async fn control(
        &mut self,
        id: &str,
        action: &str,
        value: Option<&str>,
    ) -> Result<(), String> {
        if action == "disconnect" {
            let worker = self.workers.handles.lock().unwrap().remove(id);
            if let Some(worker) = worker {
                worker.abort();
                let _ = worker.await;
            }
            self.inbox.mailbox.lock().unwrap().disconnect(id);
            return Ok(());
        }
        let mut m = self.inbox.mailbox.lock().unwrap();
        if action == "models" {
            let allowed = serde_json::from_str(value.ok_or("缺少模型设置")?)
                .map_err(|_| "模型设置格式错误")?;
            return m.set_allowed_models(id, allowed).map_err(|e| {
                if e == bridge_core::Error::Conflict {
                    "正在切换模型，请稍后保存".into()
                } else {
                    "请连接会话并选择 WBC 返回的可用模型".into()
                }
            });
        }
        if action == "verify_directory" {
            m.verify_directory(id, true).map_err(|e| {
                if e == bridge_core::Error::ModelUnavailable {
                    "请先在会话配置中选择可用的默认模型"
                } else {
                    "请在会话空闲时核对目录"
                }
            })?;
            self.inbox.wake.notify_waiters();
            return Ok(());
        }
        if action == "cancel" {
            return m
                .cancel(value.ok_or("缺少消息 ID")?)
                .map_err(|_| "消息已结束或取消中".into());
        }
        if action == "rename" {
            return m
                .rename(id, value.unwrap_or_default())
                .map_err(|_| "别名冲突".into());
        }
        m.queue(id, action, value)
            .map_err(|_| "队列已变化，请刷新后重试")?;
        self.inbox.wake.notify_waiters();
        Ok(())
    }
    pub fn confirm(&self, mid: &str) -> Result<(), &'static str> {
        self.inbox
            .mailbox
            .lock()
            .unwrap()
            .ack(mid)
            .map_err(|_| "确认失败")
    }
    pub fn connected(&self, id: &str) -> bool {
        self.inbox.mailbox.lock().unwrap().connected(id)
    }
    pub fn session_counts(&self) -> (usize, usize) {
        self.inbox.mailbox.lock().unwrap().session_counts()
    }
    pub fn attach(
        &mut self,
        client: bridge_acp::Client,
        alias: &str,
        source: bridge_core::SessionSource,
        allowed_models: Option<Vec<String>>,
    ) -> Result<(), &'static str> {
        self.workers
            .attach(self.inbox.clone(), client, alias, source, allowed_models)
            .map(|_| ())
    }
    pub fn mcp_tools(&self) -> McpTools {
        self.workers.tools.lock().unwrap().clone()
    }
    pub fn set_mcp_tools(&self, tools: McpTools) {
        *self.workers.tools.lock().unwrap() = tools;
    }
    pub async fn stop(self) -> io::Result<()> {
        self.workers.stopping.send_replace(true);
        let workers = std::mem::take(&mut *self.workers.handles.lock().unwrap());
        for worker in workers.into_values() {
            worker.abort();
            let _ = worker.await;
        }
        let _ = self.stop.send(());
        self.task.await.map_err(io::Error::other)?
    }
}

fn finish_unsent(m: &mut bridge_core::Mailbox, mid: &str, reason: &'static str) {
    if m.get(mid)
        .is_ok_and(|msg| msg.status == bridge_core::StatusCode::Cancelling)
    {
        let _ = m.cancelled(mid);
    } else {
        m.failed(mid, reason)
    }
}

impl Workers {
    fn attach(
        &self,
        inbox: api::Inbox,
        client: bridge_acp::Client,
        alias: &str,
        source: bridge_core::SessionSource,
        allowed_models: Option<Vec<String>>,
    ) -> Result<Option<String>, &'static str> {
        let mut handles = self.handles.lock().unwrap();
        if *self.stopping.borrow() {
            return Err("服务正在停止");
        }
        let id = client.session().to_owned();
        let directory = client.directory().map(str::to_owned);
        let models = bridge_core::SessionModels::new(
            client.models().available.clone(),
            client.models().current.clone(),
            allowed_models,
        );
        let verification = inbox
            .mailbox
            .lock()
            .unwrap()
            .bind_session(&id, alias, source, directory.clone(), Some(models))
            .map_err(|_| "会话或别名已存在，请检查后再试")?;
        let worker = Self::spawn_worker(inbox, client);
        handles.retain(|_, worker| !worker.is_finished());
        handles.insert(id, worker);
        Ok(verification)
    }

    fn spawn_worker(inbox: api::Inbox, mut client: bridge_acp::Client) -> JoinHandle<()> {
        let id = client.session().to_owned();
        let directory = client.directory().map(str::to_owned);
        tokio::spawn(async move {
            loop {
                // Subscribe before checking the queue so a concurrent submission cannot be lost.
                let wake = inbox.wake.notified();
                let pending = inbox.mailbox.lock().unwrap().pending_model(&id);
                if let Some(model) = pending {
                    let selected = client.select_model(&model).await;
                    let mut m = inbox.mailbox.lock().unwrap();
                    if selected.is_ok() {
                        m.refresh_models(
                            &id,
                            client.models().available.clone(),
                            client.models().current.clone(),
                        );
                    }
                    m.finish_model_change(&id, selected.is_ok());
                    if selected.as_ref().is_err_and(connection_failed) {
                        m.disconnect(&id);
                        return;
                    }
                    continue;
                }
                let work = inbox.mailbox.lock().unwrap().claim(&id);
                if let Some((mid, text, cancel)) = work {
                    let model = {
                        let mut m = inbox.mailbox.lock().unwrap();
                        match m.dispatch_model(&id, &mid) {
                            Ok(model) => model,
                            Err(_) => {
                                finish_unsent(&mut m, &mid, "model_unavailable");
                                continue;
                            }
                        }
                    };
                    let selected = client.select_model(&model).await;
                    {
                        let mut m = inbox.mailbox.lock().unwrap();
                        if let Err(e) = selected {
                            finish_unsent(&mut m, &mid, "model_selection_failed");
                            if connection_failed(&e) {
                                m.disconnect(&id);
                                return;
                            }
                            continue;
                        }
                        m.refresh_models(
                            &id,
                            client.models().available.clone(),
                            client.models().current.clone(),
                        );
                        if m.dispatch_model(&id, &mid).as_deref() != Ok(model.as_str()) {
                            finish_unsent(&mut m, &mid, "model_unavailable");
                            continue;
                        }
                    }
                    let activity = || inbox.mailbox.lock().unwrap().activity(&mid);
                    let permission =
                        |params, tx| inbox.mailbox.lock().unwrap().permission(&mid, params, tx);
                    let outcome = client
                        .prompt(
                            text,
                            bridge_acp::Control {
                                cancel,
                                activity: &activity,
                                permission: &permission,
                            },
                        )
                        .await;
                    let mut m = inbox.mailbox.lock().unwrap();
                    let result = match outcome {
                        Ok(Some(reply)) => {
                            m.finish_prompt(&mid, Ok(reply.text), reply.ran_directory_query)
                        }
                        Ok(None) => m.cancelled(&mid),
                        Err(e) => {
                            m.failed(
                                &mid,
                                if e.kind() == io::ErrorKind::TimedOut {
                                    "timeout"
                                } else {
                                    "transport_error"
                                },
                            );
                            m.disconnect(&id);
                            return;
                        }
                    };
                    if result.is_err() {
                        break;
                    }
                } else {
                    tokio::select! { _=wake=>continue, _=client.exited()=>{} }
                    // Only reconnect idle sessions. A failed in-flight request has an unknown outcome.
                    let mut restored = false;
                    for attempt in 1..=3 {
                        inbox.mailbox.lock().unwrap().retry(&id, attempt);
                        tokio::time::sleep(std::time::Duration::from_secs(5)).await;
                        if let Ok(next) =
                            bridge_acp::Client::connect(id.clone(), directory.as_deref()).await
                        {
                            client = next;
                            let mut m = inbox.mailbox.lock().unwrap();
                            m.refresh_models(
                                &id,
                                client.models().available.clone(),
                                client.models().current.clone(),
                            );
                            m.retry(&id, 0);
                            restored = true;
                            break;
                        }
                    }
                    if !restored {
                        break;
                    }
                }
            }
            // No automatic resend after an ambiguous transport failure.
            inbox.mailbox.lock().unwrap().disconnect(&id);
        })
    }
}

fn connection_failed(e: &io::Error) -> bool {
    !matches!(e.kind(), io::ErrorKind::Other | io::ErrorKind::InvalidData)
}

#[tokio::test]
async fn exclusive_port_and_restart() {
    let first = Server::start(0).await.unwrap();
    let port = first.port;
    assert!(Server::start(port).await.is_err());
    let before = first.generation();
    first.stop().await.unwrap();
    let restarted = Server::start(port).await.unwrap();
    assert_ne!(before, restarted.generation());
    restarted.stop().await.unwrap();
}

#[tokio::test]
async fn health_over_loopback() {
    use std::io::{Read, Write};
    use std::net::TcpStream;
    use std::time::Duration;
    let server = Server::start(0).await.unwrap();
    let port = server.port;
    let response = tokio::task::spawn_blocking(move || {
        let mut client = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
        client
            .set_read_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        client
            .write_all(b"GET /health HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")
            .unwrap();
        let mut response = String::new();
        client.read_to_string(&mut response).unwrap();
        response
    })
    .await
    .unwrap();
    assert!(response.starts_with("HTTP/1.1 200 "));
    assert_eq!(response.split_once("\r\n\r\n").unwrap().1, "AgentBridge OK");
    server.stop().await.unwrap();
}
#[test]
fn cancelled_during_model_selection_never_becomes_a_prompt() {
    let mut m = bridge_core::Mailbox::default();
    let models = bridge_core::SessionModels::new(vec!["hy4.1-flash".into()], None, None);
    m.bind_session(
        "s",
        "alias",
        bridge_core::SessionSource::Manual,
        None,
        Some(models),
    )
    .unwrap();
    let mid = m.submit("s", "task").unwrap();
    let (_, _, _cancel) = m.claim("s").unwrap();
    assert!(m.dispatch_model("s", &mid).is_ok());
    m.cancel(&mid).unwrap();
    assert!(m.dispatch_model("s", &mid).is_err());
    finish_unsent(&mut m, &mid, "model_selection_failed");
    assert_eq!(
        m.get(&mid).unwrap().status,
        bridge_core::StatusCode::Cancelled
    );
}
