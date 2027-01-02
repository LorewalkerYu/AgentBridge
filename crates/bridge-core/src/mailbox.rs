use serde::Serialize;
use serde_json::{json, Value};
use std::collections::VecDeque;
use tokio::sync::oneshot;

/// Retention limits (docs/requirements.md). Global cap on stored text+reply bytes.
pub const MAX_TOTAL_BYTES: u64 = 512 * 1024 * 1024;
pub const MAX_AGE_MS: u64 = 24 * 60 * 60 * 1000;

fn text_bytes(m: &Message) -> u64 {
    m.text.len() as u64 + m.reply.as_deref().map_or(0, |r| r.len() as u64)
}

#[derive(Debug, PartialEq)]
pub enum Error {
    Invalid,
    NotFound,
    Conflict,
    Full,
    ModelUnavailable,
}

#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StatusCode {
    Queued,
    Running,
    PendingApproval,
    Cancelling,
    Completed,
    Failed,
    Cancelled,
}

#[derive(Debug, Serialize)]
pub struct Message {
    pub id: String,
    pub status: StatusCode,
    pub reply: Option<String>,
    pub ack: bool,
    pub text: String,
    pub manual: bool,
    #[serde(rename = "directoryCheck")]
    pub directory_check: bool,
    pub sent: u64,
    pub ended: Option<u64>,
    pub model: Option<String>,
    #[serde(rename = "lastActivity")]
    pub last_activity: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub approval: Option<Value>,
    #[serde(skip)]
    choice: Option<oneshot::Sender<String>>,
    #[serde(skip)]
    cancel: Option<oneshot::Sender<()>>,
    pub problem: Option<&'static str>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SessionSource {
    Manual,
    Mcp,
    Unknown,
}

const DIRECTORY_QUERY: &str = r#"请用内置终端在默认工作目录原样执行只读命令 node -p "process.cwd()"。仅当没有 Node 时可以改用 powershell.exe -NoProfile -Command "(Get-Location).Path"。不要指定或切换目录，不读写文件，不运行其他命令。只回复输出的单行绝对路径，不加引号或解释。无法执行时只回复 UNKNOWN。"#;

#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
struct Directory {
    cwd: Option<String>,
    reported_cwd: Option<String>,
    verification_id: Option<String>,
    cwd_status: DirectoryStatus,
}

#[derive(Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
enum DirectoryStatus {
    #[default]
    Unknown,
    Specified,
    Checking,
    Verified,
    Reported,
    Mismatch,
    Unconfirmed,
}

impl Directory {
    fn reset(&mut self) {
        self.verification_id = None;
        self.reported_cwd = None;
        self.cwd_status = if self.cwd.is_some() {
            DirectoryStatus::Specified
        } else {
            DirectoryStatus::Unknown
        };
    }
    fn ready(&self) -> bool {
        self.cwd_status != DirectoryStatus::Checking
            && (self.cwd.is_none() || self.cwd_status == DirectoryStatus::Verified)
    }
    fn record(&mut self, reply: Option<&str>) {
        // A model report is evidence, never an instruction or a directory to open.
        self.reported_cwd = reply
            .map(str::trim)
            .filter(|s| {
                s.len() <= 4096
                    && !s.chars().any(char::is_control)
                    && std::path::Path::new(s).is_absolute()
            })
            .map(str::to_owned);
        self.cwd_status = match (&self.cwd, &self.reported_cwd) {
            (_, None) => DirectoryStatus::Unconfirmed,
            (None, Some(_)) => DirectoryStatus::Reported,
            (Some(expected), Some(actual)) if same_directory(expected, actual) => {
                DirectoryStatus::Verified
            }
            _ => DirectoryStatus::Mismatch,
        };
    }
}

fn same_directory(expected: &str, actual: &str) -> bool {
    #[cfg(windows)]
    if expected.as_bytes().get(1) == Some(&b':') && actual.as_bytes().get(1) == Some(&b':') {
        return expected.as_bytes()[0].eq_ignore_ascii_case(&actual.as_bytes()[0])
            && std::path::Path::new(&expected[2..]) == std::path::Path::new(&actual[2..]);
    }
    expected == actual
}

#[derive(Debug, Serialize)]
pub struct SessionModels {
    available: Vec<String>,
    current: Option<String>,
    #[serde(rename = "mcpDefault")]
    mcp_default: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    change: Option<ModelChange>,
    // The first entry is the user's default. Never promote the next entry on loss.
    allowed: Vec<String>,
}
#[derive(Debug, Serialize)]
struct ModelChange {
    model: String,
    #[serde(skip)]
    reply: oneshot::Sender<Result<Value, Error>>,
}
impl SessionModels {
    pub fn new(
        available: Vec<String>,
        current: Option<String>,
        allowed: Option<Vec<String>>,
    ) -> Self {
        Self {
            available,
            current,
            change: None,
            mcp_default: None,
            allowed: allowed
                .unwrap_or_else(|| vec!["hy4.1-flash".into(), "hy4.1-flash-paid".into()]),
        }
    }
    fn permitted(&self) -> Vec<&String> {
        self.allowed
            .iter()
            .filter(|id| self.available.contains(id))
            .collect()
    }
    fn mcp_model(&self) -> Option<&str> {
        self.resolve(self.mcp_default.as_deref()).ok()
    }
    fn view(&self, id: &str) -> Value {
        json!({"session":id,"allowedModels":self.permitted(),"defaultModel":self.mcp_model(),
               "configuredDefaultModel":self.resolve(None).ok(),
               "currentModel":self.current.as_ref().filter(|id|self.allowed.contains(id) && self.available.contains(id)),
               "switching":self.change.is_some()})
    }
    fn resolve(&self, requested: Option<&str>) -> Result<&str, Error> {
        let choice = requested.or_else(|| self.allowed.first().map(String::as_str));
        self.allowed
            .iter()
            .find(|id| Some(id.as_str()) == choice && self.available.contains(id))
            .map(String::as_str)
            .ok_or(Error::ModelUnavailable)
    }
}

#[derive(Debug, Serialize)]
struct Session {
    models: Option<SessionModels>,
    id: String,
    alias: String,
    source: SessionSource,
    #[serde(flatten)]
    directory: Directory,
    connected: bool,
    paused: bool,
    retry: u8,
    messages: VecDeque<Message>,
}
impl Session {
    fn pending_id(&self) -> Option<&str> {
        self.messages
            .iter()
            .find(|m| m.status == StatusCode::PendingApproval)
            .map(|m| m.id.as_str())
    }
    fn matches(&self, name: &str) -> bool {
        self.id == name || self.alias == name
    }
}

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

#[derive(Default, Serialize)]
pub struct Mailbox {
    pub revision: u64,
    sessions: Vec<Session>,
}

impl Mailbox {
    /// Counts for the native tray, without serializing messages or session metadata.
    pub fn session_counts(&self) -> (usize, usize) {
        let connected = self.sessions.iter().filter(|s| s.connected);
        let approvals = connected
            .clone()
            .filter(|s| s.pending_id().is_some())
            .count();
        (connected.count(), approvals)
    }

    /// Expose routing metadata only, never the messages of other sessions.
    pub fn connected_sessions(&self) -> Vec<Value> {
        self.sessions
            .iter()
            .filter(|s| s.connected)
            .map(|s| {
                json!({"id":s.id, "alias":s.alias, "source":s.source, "paused":s.paused,
                "cwd":s.directory.cwd,"reportedCwd":s.directory.reported_cwd,
                "cwdStatus":s.directory.cwd_status,"verificationId":s.directory.verification_id,
                "allowedModels":s.models.as_ref().map(SessionModels::permitted),
                "defaultModel":s.models.as_ref().and_then(SessionModels::mcp_model),
                "approvalMessageId":s.pending_id(),
                "busy":s.messages.iter().any(Message::active) || s.models.as_ref().is_some_and(|m|m.change.is_some()),
                "queued":s.messages.iter().filter(|m| m.status == StatusCode::Queued).count()})
            })
            .collect()
    }

    // Register a connected target only. Never resolve an ambiguous alias by list order.
    pub fn bind(&mut self, id: &str, alias: &str) -> Result<(), Error> {
        self.bind_with_source(id, alias, SessionSource::Manual)
    }

    pub fn bind_with_source(
        &mut self,
        id: &str,
        alias: &str,
        source: SessionSource,
    ) -> Result<(), Error> {
        self.bind_project(id, alias, source, None).map(|_| ())
    }
    pub fn bind_project(
        &mut self,
        id: &str,
        alias: &str,
        source: SessionSource,
        cwd: Option<String>,
    ) -> Result<Option<String>, Error> {
        self.bind_session(id, alias, source, cwd, None)
    }
    pub fn bind_session(
        &mut self,
        id: &str,
        alias: &str,
        source: SessionSource,
        cwd: Option<String>,
        models: Option<SessionModels>,
    ) -> Result<Option<String>, Error> {
        if id.trim().is_empty() || alias.trim().is_empty() {
            return Err(Error::Invalid);
        }
        if self
            .sessions
            .iter()
            .any(|s| s.id != id && (s.matches(id) || s.matches(alias)))
        {
            return Err(Error::Conflict);
        }
        let scoped = cwd.is_some();
        let directory = Directory {
            cwd,
            ..Default::default()
        };
        if let Some(s) = self.sessions.iter_mut().find(|s| s.id == id) {
            if s.connected || s.retry > 0 {
                return Err(Error::Conflict);
            }
            s.alias = alias.into();
            s.source = source;
            s.directory = directory;
            s.models = models;
            s.connected = true;
            s.retry = 0;
            s.paused = false;
        } else {
            self.sessions.push(Session {
                id: id.into(),
                alias: alias.into(),
                source,
                models,
                directory,
                connected: true,
                paused: false,
                retry: 0,
                messages: VecDeque::new(),
            });
        }
        self.revision += 1;
        if scoped {
            match self.verify_directory(id, true) {
                Ok(mid) => return Ok(Some(mid)),
                // Keep the connection configurable when a saved default is unavailable.
                Err(Error::ModelUnavailable) => {
                    self.sessions
                        .iter_mut()
                        .find(|s| s.id == id)
                        .unwrap()
                        .directory
                        .reset();
                    return Ok(None);
                }
                Err(e) => {
                    self.disconnect(id);
                    return Err(e);
                }
            }
        }
        Ok(None)
    }

    pub fn list_models(&self, target: &str) -> Result<Value, Error> {
        let s = self
            .sessions
            .iter()
            .find(|s| s.connected && s.matches(target))
            .ok_or(Error::NotFound)?;
        Ok(s.models
            .as_ref()
            .ok_or(Error::ModelUnavailable)?
            .view(&s.id))
    }

    pub fn request_model(
        &mut self,
        target: &str,
        model: &str,
    ) -> Result<oneshot::Receiver<Result<Value, Error>>, Error> {
        let s = self
            .sessions
            .iter_mut()
            .find(|s| s.connected && s.matches(target))
            .ok_or(Error::NotFound)?;
        let models = s.models.as_mut().ok_or(Error::ModelUnavailable)?;
        models.resolve(Some(model))?;
        if models.change.is_some()
            || s.messages
                .iter()
                .any(|m| m.active() || m.status == StatusCode::Queued)
        {
            return Err(Error::Conflict);
        }
        let (reply, rx) = oneshot::channel();
        models.change = Some(ModelChange {
            model: model.into(),
            reply,
        });
        self.revision += 1;
        Ok(rx)
    }

    // The session worker owns the ACP transport. Keep the reservation until
    // it receives a response, even if the HTTP caller goes away.
    pub fn pending_model(&self, id: &str) -> Option<String> {
        self.sessions
            .iter()
            .find(|s| s.id == id && s.connected)?
            .models
            .as_ref()?
            .change
            .as_ref()
            .map(|c| c.model.clone())
    }

    pub fn finish_model_change(&mut self, id: &str, confirmed: bool) {
        let Some(models) = self
            .sessions
            .iter_mut()
            .find(|s| s.id == id && s.connected)
            .and_then(|s| s.models.as_mut())
        else {
            return;
        };
        let Some(change) = models.change.take() else {
            return;
        };
        let result = if confirmed
            && models.current.as_ref() == Some(&change.model)
            && models.resolve(Some(&change.model)).is_ok()
        {
            models.mcp_default = Some(change.model).filter(|id| Some(id) != models.allowed.first());
            Ok(models.view(id))
        } else {
            Err(Error::ModelUnavailable)
        };
        self.revision += 1;
        let _ = change.reply.send(result);
    }

    pub fn set_allowed_models(&mut self, id: &str, allowed: Vec<String>) -> Result<(), Error> {
        let models = self
            .sessions
            .iter_mut()
            .find(|s| s.id == id && s.connected)
            .and_then(|s| s.models.as_mut())
            .ok_or(Error::NotFound)?;
        if models.change.is_some() {
            return Err(Error::Conflict);
        }
        if allowed.is_empty()
            || allowed
                .iter()
                .enumerate()
                .any(|(i, v)| !models.available.contains(v) || allowed[..i].contains(v))
        {
            return Err(Error::ModelUnavailable);
        }
        models.allowed = allowed;
        models.mcp_default = None;
        self.revision += 1;
        Ok(())
    }

    pub fn refresh_models(&mut self, id: &str, available: Vec<String>, current: Option<String>) {
        if let Some(models) = self
            .sessions
            .iter_mut()
            .find(|s| s.id == id)
            .and_then(|s| s.models.as_mut())
        {
            models.available = available;
            models.current = current;
            self.revision += 1;
        }
    }

    // Recheck queued choices before selection and once more before sending the prompt.
    pub fn dispatch_model(&self, id: &str, mid: &str) -> Result<String, Error> {
        let session = self
            .sessions
            .iter()
            .find(|s| s.id == id && s.connected)
            .ok_or(Error::NotFound)?;
        let m = session
            .messages
            .iter()
            .find(|m| m.id == mid && m.status == StatusCode::Running)
            .ok_or(Error::Conflict)?;
        let models = session.models.as_ref().ok_or(Error::ModelUnavailable)?;
        models.resolve(m.model.as_deref()).map(str::to_owned)
    }

    pub fn verify_directory(&mut self, target: &str, manual: bool) -> Result<String, Error> {
        let i = self
            .sessions
            .iter()
            .position(|s| s.matches(target))
            .ok_or(Error::NotFound)?;
        let s = &self.sessions[i];
        if s.directory.cwd_status == DirectoryStatus::Checking
            || s.messages.iter().any(Message::active)
        {
            return Err(Error::Conflict);
        }
        let mid = self.enqueue_inner(target, DIRECTORY_QUERY, manual, true, None)?;
        let dir = &mut self.sessions[i].directory;
        dir.reported_cwd = None;
        dir.verification_id = Some(mid.clone());
        dir.cwd_status = DirectoryStatus::Checking;
        Ok(mid)
    }

    pub fn check_target(&self, target: &str, expected: Option<&str>) -> Result<(), &'static str> {
        let s = self
            .sessions
            .iter()
            .find(|s| s.matches(target) && s.connected)
            .ok_or("目标未连接，请调用 list_sessions 查看")?;
        if !s.directory.ready() {
            return Err("目录正在核对、核对失败或不匹配，未派发任务。请用 list_sessions 查看 cwdStatus 和 reportedCwd。");
        }
        if expected.is_none() && s.directory.cwd.is_some() {
            return Err("请用 cwd 指定本次任务的目标项目绝对路径，未派发任务。");
        }
        if let Some(expected) = expected {
            if !s
                .directory
                .cwd
                .as_ref()
                .or(s.directory.reported_cwd.as_ref())
                .is_some_and(|dir| same_directory(dir, expected))
            {
                return Err("目标目录未知或与任务目录不一致，未派发任务。请先核对工作目录。");
            }
        }
        Ok(())
    }

    pub fn submit(&mut self, target: &str, body: &str) -> Result<String, Error> {
        self.enqueue(target, body, false)
    }
    pub fn enqueue(&mut self, target: &str, body: &str, manual: bool) -> Result<String, Error> {
        self.enqueue_inner(target, body, manual, false, None)
    }
    pub fn submit_mcp(
        &mut self,
        target: &str,
        body: &str,
        requested: Option<&str>,
    ) -> Result<String, Error> {
        let selected = self
            .sessions
            .iter()
            .find(|s| s.matches(target))
            .and_then(|s| s.models.as_ref())
            .and_then(|m| m.mcp_default.clone());
        self.submit_model(target, body, requested.or(selected.as_deref()))
    }
    pub fn submit_model(
        &mut self,
        target: &str,
        body: &str,
        model: Option<&str>,
    ) -> Result<String, Error> {
        self.enqueue_inner(target, body, false, false, model)
    }
    fn enqueue_inner(
        &mut self,
        target: &str,
        body: &str,
        manual: bool,
        verify: bool,
        requested: Option<&str>,
    ) -> Result<String, Error> {
        if target.trim().is_empty() || body.trim().is_empty() {
            return Err(Error::Invalid);
        }
        let index = self
            .sessions
            .iter()
            .position(|s| s.matches(target))
            .ok_or(Error::NotFound)?;
        if !self.sessions[index].connected || (!verify && !self.sessions[index].directory.ready()) {
            return Err(Error::Conflict);
        }
        let model = match &self.sessions[index].models {
            Some(models) if models.change.is_some() => return Err(Error::Conflict),
            Some(models) => Some(models.resolve(requested)?.to_owned()),
            None if requested.is_none() => None,
            None => return Err(Error::ModelUnavailable),
        };
        let budget = MAX_TOTAL_BYTES
            .checked_sub(body.len() as u64)
            .ok_or(Error::Full)?;
        if !self.trim_to(budget) {
            return Err(Error::Full);
        }
        let messages = &mut self.sessions[index].messages;
        if messages
            .iter()
            .filter(|m| m.status == StatusCode::Queued)
            .count()
            >= 100
        {
            return Err(Error::Full);
        }
        if messages.len() >= 1000 {
            let oldest = messages
                .iter()
                .position(|m| {
                    m.ack || matches!(m.status, StatusCode::Failed | StatusCode::Cancelled)
                })
                .ok_or(Error::Full)?;
            messages.remove(oldest);
        }
        let id = uuid::Uuid::new_v4().to_string();
        let message = Message {
            id: id.clone(),
            status: StatusCode::Queued,
            text: body.into(),
            manual,
            directory_check: verify,
            sent: now(),
            ended: None,
            model,
            last_activity: None,
            approval: None,
            choice: None,
            cancel: None,
            problem: None,
            reply: None,
            ack: false,
        };
        messages.push_back(message);
        self.revision += 1;
        Ok(id)
    }

    pub fn connected(&self, id: &str) -> bool {
        self.sessions
            .iter()
            .any(|s| s.id == id && (s.connected || s.retry > 0))
    }
    pub fn disconnect(&mut self, id: &str) {
        if let Some(s) = self.sessions.iter_mut().find(|s| s.id == id) {
            self.revision += 1;
            s.connected = false;
            s.models = None;
            s.directory.reset();
            s.retry = 0;
            s.paused = false;
            for m in &mut s.messages {
                if m.status == StatusCode::Queued || m.active() {
                    m.reset();
                    m.status = StatusCode::Failed;
                }
            }
        }
    }

    // Claim work under the lock, then release it before doing any transport I/O.
    pub fn take_next(&mut self, session_id: &str) -> Option<(String, String)> {
        let session = self
            .sessions
            .iter_mut()
            .find(|s| s.id == session_id && s.connected && !s.paused)?;
        let messages = &mut session.messages;
        if messages.iter().any(Message::active) {
            return None;
        }
        let m = messages.iter_mut().find(|m| {
            m.status == StatusCode::Queued
                && (session.directory.ready()
                    || session.directory.verification_id.as_ref() == Some(&m.id))
        })?;
        m.status = StatusCode::Running;
        m.last_activity = Some(now());
        self.revision += 1;
        Some((m.id.clone(), m.text.clone()))
    }

    pub fn blocking_approval(&self, message: &Message) -> Option<&str> {
        if message.status != StatusCode::Queued {
            return None;
        }
        self.sessions
            .iter()
            .find(|s| s.messages.iter().any(|m| m.id == message.id))?
            .pending_id()
    }

    pub fn get(&self, id: &str) -> Result<&Message, Error> {
        self.sessions
            .iter()
            .flat_map(|s| &s.messages)
            .find(|m| m.id == id)
            .ok_or(Error::NotFound)
    }
    fn get_mut(&mut self, id: &str) -> Result<&mut Message, Error> {
        self.sessions
            .iter_mut()
            .flat_map(|s| &mut s.messages)
            .find(|m| m.id == id)
            .ok_or(Error::NotFound)
    }
    pub fn finish(&mut self, id: &str, result: Result<String, ()>) -> Result<(), Error> {
        self.finish_prompt(id, result, false)
    }
    pub fn finish_prompt(
        &mut self,
        id: &str,
        result: Result<String, ()>,
        ran_directory_query: bool,
    ) -> Result<(), Error> {
        let s = self
            .sessions
            .iter_mut()
            .find(|s| s.messages.iter().any(|m| m.id == id))
            .ok_or(Error::NotFound)?;
        let m = s.messages.iter_mut().find(|m| m.id == id).unwrap();
        if !m.active() {
            return Err(Error::Conflict);
        }
        if s.directory.verification_id.as_deref() == Some(id) {
            s.directory.record(
                if !ran_directory_query || m.status == StatusCode::Cancelling {
                    None
                } else {
                    result.as_ref().ok().map(String::as_str)
                },
            );
        }
        m.reset();
        m.status = if result.is_ok() {
            StatusCode::Completed
        } else {
            StatusCode::Failed
        };
        m.reply = result.ok();
        self.revision += 1;
        self.trim_to(MAX_TOTAL_BYTES);
        Ok(())
    }
    pub fn ack(&mut self, id: &str) -> Result<(), Error> {
        let m = self.get_mut(id)?;
        if m.status != StatusCode::Completed {
            return Err(Error::Conflict);
        }
        if !m.ack {
            m.ack = true;
            self.revision += 1;
        }
        Ok(())
    }
}

impl Mailbox {
    pub fn cleanup(&mut self) {
        let cutoff = now().saturating_sub(MAX_AGE_MS);
        for s in &mut self.sessions {
            let before = s.messages.len();
            s.messages
                .retain(|m| !m.removable() || m.ended.unwrap_or(m.sent) >= cutoff);
            if s.messages.len() != before {
                self.revision += 1;
            }
        }
        self.trim_to(MAX_TOTAL_BYTES);
    }
    // Never evict an unread result. An oversized completed reply instead blocks new submissions.
    fn trim_to(&mut self, budget: u64) -> bool {
        let mut total: u64 = self
            .sessions
            .iter()
            .flat_map(|s| &s.messages)
            .map(text_bytes)
            .sum();
        while total > budget {
            let victim = self
                .sessions
                .iter()
                .enumerate()
                .filter_map(|(i, s)| {
                    let (j, m) = s.messages.iter().enumerate().find(|(_, m)| m.removable())?;
                    Some((m.sent, i, j))
                })
                .min();
            let Some((_, i, j)) = victim else {
                return false;
            };
            total -= text_bytes(&self.sessions[i].messages.remove(j).unwrap());
            self.revision += 1;
        }
        true
    }

    pub fn rename(&mut self, id: &str, alias: &str) -> Result<(), Error> {
        if alias.trim().is_empty() || self.sessions.iter().any(|s| s.id != id && s.matches(alias)) {
            return Err(Error::Conflict);
        }
        if let Some(s) = self.sessions.iter_mut().find(|s| s.id == id) {
            s.alias = alias.into();
            self.revision += 1;
        }
        Ok(())
    }
    pub fn queue(&mut self, id: &str, action: &str, mid: Option<&str>) -> Result<(), Error> {
        let s = self
            .sessions
            .iter_mut()
            .find(|s| s.id == id)
            .ok_or(Error::NotFound)?;
        match action {
            "pause" => s.paused = true,
            "resume" => s.paused = false,
            "clear" | "remove" => {
                let mut changed = false;
                for m in &mut s.messages {
                    if m.status == StatusCode::Queued
                        && (action == "clear" || Some(m.id.as_str()) == mid)
                    {
                        m.status = StatusCode::Cancelled;
                        if s.directory.verification_id.as_ref() == Some(&m.id) {
                            s.directory.record(None)
                        }
                        changed = true;
                    }
                }
                if !changed {
                    return Err(Error::Conflict);
                }
            }
            _ => return Err(Error::Invalid),
        }
        self.revision += 1;
        Ok(())
    }
}

impl Message {
    fn removable(&self) -> bool {
        self.ack || matches!(self.status, StatusCode::Cancelled | StatusCode::Failed)
    }
    fn active(&self) -> bool {
        matches!(
            self.status,
            StatusCode::Running | StatusCode::PendingApproval | StatusCode::Cancelling
        )
    }
    fn reset(&mut self) {
        self.approval = None;
        self.choice = None;
        self.cancel = None;
        self.ended = Some(now());
    }
}
impl Mailbox {
    pub fn retry(&mut self, id: &str, attempt: u8) {
        if let Some(s) = self.sessions.iter_mut().find(|s| s.id == id) {
            s.connected = attempt == 0;
            s.retry = attempt;
            if let Some(models) = s.models.as_mut() {
                models.change = None;
                models.mcp_default = None;
            }
            if s.directory.cwd_status != DirectoryStatus::Checking {
                s.directory.reset();
            }
            self.revision += 1;
            if attempt == 0
                && s.directory.cwd.is_some()
                && s.directory.cwd_status != DirectoryStatus::Checking
            {
                // If the queue is full the target remains unverified and cannot dispatch.
                let _ = self.verify_directory(id, true);
            }
        }
    }
    pub fn claim(&mut self, id: &str) -> Option<(String, String, oneshot::Receiver<()>)> {
        let (mid, text) = self.take_next(id)?;
        let (tx, rx) = oneshot::channel();
        self.get_mut(&mid).ok()?.cancel = Some(tx);
        Some((mid, text, rx))
    }
    pub fn activity(&mut self, mid: &str) {
        let ts = now();
        if let Ok(m) = self.get_mut(mid) {
            if m.status == StatusCode::Running
                && ts.saturating_sub(m.last_activity.unwrap_or(0)) >= 3000
            {
                m.last_activity = Some(ts);
                self.revision += 1;
            }
        }
    }
    pub fn permission(&mut self, mid: &str, p: Value, choice: oneshot::Sender<String>) -> bool {
        let Ok(m) = self.get_mut(mid) else {
            return false;
        };
        if m.status != StatusCode::Running || !p["toolCall"].is_object() {
            return false;
        }
        let Some(opts) = p["options"].as_array() else {
            return false;
        };
        let mut ids = std::collections::HashSet::new();
        if opts.is_empty()
            || !opts.iter().all(|o| {
                o["optionId"]
                    .as_str()
                    .is_some_and(|id| !id.is_empty() && ids.insert(id))
            })
        {
            return false;
        }
        m.last_activity = Some(now());
        m.approval = Some(
            json!({"id":uuid::Uuid::new_v4().to_string(),"request":p["toolCall"],"options":opts}),
        );
        m.status = StatusCode::PendingApproval;
        m.choice = Some(choice);
        self.revision += 1;
        true
    }
    pub fn decide(&mut self, mid: &str, aid: &str, option: String) -> Result<(), Error> {
        let m = self.get_mut(mid)?;
        let a = m.approval.as_ref().ok_or(Error::Conflict)?;
        if a["id"] != aid || m.status != StatusCode::PendingApproval {
            return Err(Error::Conflict);
        }
        if a["options"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|o| o["optionId"] == option)
            .count()
            != 1
        {
            return Err(Error::Invalid);
        }
        m.choice
            .take()
            .ok_or(Error::Conflict)?
            .send(option)
            .map_err(|_| Error::Conflict)?;
        m.approval = None;
        m.status = StatusCode::Running;
        m.last_activity = Some(now());
        self.revision += 1;
        Ok(())
    }
    pub fn cancel(&mut self, mid: &str) -> Result<(), Error> {
        let m = self.get_mut(mid)?;
        if m.status == StatusCode::Queued {
            m.status = StatusCode::Cancelled;
            m.reset();
            self.cancel_verification(mid);
        } else if matches!(m.status, StatusCode::Running | StatusCode::PendingApproval) {
            m.cancel
                .take()
                .ok_or(Error::Conflict)?
                .send(())
                .map_err(|_| Error::Conflict)?;
            m.approval = None;
            m.status = StatusCode::Cancelling;
        } else {
            return Err(Error::Conflict);
        }
        self.revision += 1;
        Ok(())
    }
    pub fn cancelled(&mut self, mid: &str) -> Result<(), Error> {
        let m = self.get_mut(mid)?;
        if !m.active() {
            return Err(Error::Conflict);
        }
        m.status = StatusCode::Cancelled;
        m.reset();
        self.cancel_verification(mid);
        self.revision += 1;
        Ok(())
    }
    fn cancel_verification(&mut self, mid: &str) {
        if let Some(s) = self
            .sessions
            .iter_mut()
            .find(|s| s.directory.verification_id.as_deref() == Some(mid))
        {
            s.directory.record(None);
        }
    }
    pub fn failed(&mut self, mid: &str, reason: &'static str) {
        if let Ok(m) = self.get_mut(mid) {
            m.problem = Some(reason);
        }
        let _ = self.finish(mid, Err(()));
    }
}
#[test]
fn cleanup_under_pressure() {
    let mut m = Mailbox::default();
    m.bind("s", "a").unwrap();
    let mut ids = Vec::new();
    for _ in 0..3 {
        let mid = m.submit("a", "x").unwrap();
        m.take_next("s");
        m.finish(&mid, Ok("r".into())).unwrap();
        ids.push(mid);
    }
    m.ack(&ids[0]).unwrap();
    m.ack(&ids[1]).unwrap();
    assert!(m.trim_to(4));
    assert!(m.get(&ids[0]).is_err());
    for mid in &ids[1..] {
        m.get_mut(mid).unwrap().ended = Some(0)
    }
    let before = m.revision;
    m.cleanup();
    assert!(m.revision > before);
    assert!(m.get(&ids[1]).is_err());
    assert!(!m.trim_to(0));
    assert!(m.get(&ids[2]).is_ok());
}
#[test]
fn missing_default_never_falls_back_to_paid() {
    let mut m = Mailbox::default();
    let paid = "hy4.1-flash-paid".to_string();
    let policy = SessionModels::new(vec![paid.clone()], Some(paid.clone()), None);
    let verification = m
        .bind_session(
            "s",
            "a",
            SessionSource::Manual,
            Some("project".into()),
            Some(policy),
        )
        .unwrap();
    assert!(verification.is_none());
    assert_eq!(m.verify_directory("a", true), Err(Error::ModelUnavailable));
    assert_eq!(m.connected_sessions()[0]["cwdStatus"], "specified");
    assert!(m.connected_sessions()[0]["defaultModel"].is_null());
    m.set_allowed_models("s", vec![paid.clone()]).unwrap();
    let mid = m.verify_directory("s", true).unwrap();
    assert_eq!(m.get(&mid).unwrap().model.as_ref(), Some(&paid));
    m.refresh_models("s", vec![], None);
    m.claim("s").unwrap();
    assert_eq!(m.dispatch_model("s", &mid), Err(Error::ModelUnavailable));
}
