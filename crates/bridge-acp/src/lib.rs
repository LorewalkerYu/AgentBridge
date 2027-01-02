//! One WorkBuddy Code ACP client per session.
use serde_json::{json, Value};
use std::{env, ffi::OsStr, io, path::PathBuf, process::Stdio, time::Duration};
use tokio::sync::oneshot;
use tokio::{
    io::{AsyncBufRead, AsyncBufReadExt, AsyncWrite, AsyncWriteExt, BufReader},
    process::{Child, ChildStdout, Command},
    time::timeout,
};

// The desktop IDE exposes its existing conversations via buddycn --acp.
// The npm codebuddy-acp-server launcher starts a separate agent harness.
fn cli_candidates(
    local: Option<PathBuf>,
    system: Option<PathBuf>,
    path: &OsStr,
) -> impl Iterator<Item = PathBuf> + '_ {
    let roots = [local.map(|dir| dir.join("Programs")), system];
    let bins = roots.into_iter().flatten().flat_map(|root| {
        ["WorkBuddy Code CN", "CodeBuddy CN"].map(|name| root.join(name).join("bin"))
    });
    bins.chain(env::split_paths(path))
        // Never search the current project via relative or empty PATH entries.
        .filter(|dir| dir.is_absolute())
        .map(|dir| dir.join("buddycn.cmd"))
}

fn find_cli() -> Result<PathBuf, &'static str> {
    cli_candidates(
        env::var_os("LOCALAPPDATA").map(PathBuf::from),
        env::var_os("ProgramFiles").map(PathBuf::from),
        &env::var_os("PATH").unwrap_or_default(),
    )
    .find(|cli| cli.is_file())
    .ok_or("未找到 WorkBuddy Code IDE 自带的 buddycn.cmd。请检查 IDE 安装或将其 bin 目录加入 PATH，无需另装 npm CLI。")
}

pub struct Client {
    process: Child,
    writer: tokio::process::ChildStdin,
    reader: BufReader<ChildStdout>,
    sid: String,
    seq: u64,
    directory: Option<String>,
    models: Models,
}

#[derive(Default, Clone, Debug)]
pub struct Models {
    pub current: Option<String>,
    pub available: Vec<String>,
}

impl Models {
    fn parse(body: &Value) -> Self {
        let models = &body["models"];
        let config = body["configOptions"]
            .as_array()
            .and_then(|options| options.iter().find(|item| item["id"] == "model"));
        let current = models["currentModelId"]
            .as_str()
            .or_else(|| config.and_then(|c| c["currentValue"].as_str()))
            .filter(|id| !id.is_empty())
            .map(str::to_owned);
        let mut available = Vec::new();
        let items = models["availableModels"]
            .as_array()
            .or_else(|| config.and_then(|c| c["options"].as_array()));
        for entry in items.into_iter().flatten() {
            if let Some(id) = entry["modelId"]
                .as_str()
                .or_else(|| entry["value"].as_str())
            {
                if !id.trim().is_empty()
                    && id.len() <= 256
                    && !id.chars().any(char::is_control)
                    && !available.iter().any(|v| v == id)
                {
                    available.push(id.to_owned());
                }
            }
        }
        Self { current, available }
    }
}

// WBC selects its IDE window before session/new or session/load. It compares
// resolved paths exactly and publishes Windows drive letters in lower case.
pub fn normalize_directory(input: &str) -> Result<String, &'static str> {
    let value = input.trim();
    fn local(value: &str) -> bool {
        if value.is_empty()
            || value.chars().any(char::is_control)
            || !std::path::Path::new(value).is_absolute()
        {
            return false;
        }
        #[cfg(windows)]
        {
            use std::path::{Component, Prefix};
            // buddycn.cmd is a batch launcher. Reject shell expansion and non-local paths.
            if !matches!(std::path::Path::new(value).components().next(),
                Some(Component::Prefix(p)) if matches!(p.kind(),Prefix::Disk(_)))
                || value.contains(['"', '%', '!', '^', '&', '|', '<', '>'])
                || value[2..].contains(':')
            {
                return false;
            }
        }
        true
    }
    if !local(value) {
        return Err("请使用本机已有项目的绝对路径，不支持网络路径或命令行特殊字符");
    }
    let resolved =
        std::fs::canonicalize(value).map_err(|_| "工作目录不存在或无权访问，请检查路径")?;
    if !resolved.is_dir() {
        return Err("工作目录必须是文件夹");
    }
    let path = resolved.to_str().ok_or("无法识别工作目录")?;
    #[cfg(windows)]
    let path = path.strip_prefix(r"\\?\").unwrap_or(path);
    if !local(path) {
        return Err("无法安全使用该工作目录，请选择本机项目文件夹");
    }
    let mut directory = path.to_owned();
    #[cfg(windows)]
    directory[..1].make_ascii_lowercase();
    Ok(directory)
}

impl Client {
    pub fn models(&self) -> &Models {
        &self.models
    }

    // Reassert the selected model for each turn. A user can also change it in WBC.
    pub async fn select_model(&mut self, model: &str) -> io::Result<()> {
        if !self.models.available.iter().any(|id| id == model) {
            return Err(io::Error::other("model unavailable"));
        }
        let params = json!({"sessionId":self.sid,"configId":"model","value":model});
        let (result, _) = timeout(
            Duration::from_secs(20),
            self.call("session/set_config_option", params),
        )
        .await
        .map_err(|_| io::ErrorKind::TimedOut)??;
        let updated = Models::parse(&result);
        if result["sessionId"] != self.sid
            || updated.current.as_deref() != Some(model)
            || !updated.available.iter().any(|id| id == model)
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "WBC did not confirm model",
            ));
        }
        self.models = updated;
        Ok(())
    }
    pub fn directory(&self) -> Option<&str> {
        self.directory.as_deref()
    }
    pub fn session(&self) -> &str {
        &self.sid
    }
    fn validate_id(sid: &str) -> Result<(), &'static str> {
        if sid.trim().is_empty() || sid.len() > 128 || sid.chars().any(char::is_control) {
            return Err("会话 ID 无效");
        }
        Ok(())
    }
    async fn initialize(cwd: Option<&str>) -> Result<Self, &'static str> {
        let directory = cwd.map(normalize_directory).transpose()?;
        let cli = find_cli()?;
        let mut cmd = Command::new(cli);
        #[cfg(windows)]
        cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW for the CLI only.
        cmd.arg("--acp");
        if let Some(path) = &directory {
            cmd.arg(path);
        }
        let mut process = cmd
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .map_err(|_| {
                "无法启动 WorkBuddy Code IDE 的 ACP 接口，请检查 buddycn.cmd 是否可运行"
            })?;
        let reader = BufReader::new(process.stdout.take().unwrap());
        // Child::wait closes stdin unless ownership has been taken first.
        let writer = process.stdin.take().unwrap();
        let mut client = Self {
            process,
            writer,
            reader,
            sid: String::new(),
            seq: 0,
            directory,
            models: Models::default(),
        };
        let init = json!({"protocolVersion":1,"clientCapabilities":{"fs":{"readTextFile":false,"writeTextFile":false},"terminal":false},"clientInfo":{"name":"AgentBridge","version":env!("CARGO_PKG_VERSION")}});
        let (info, _) = timeout(Duration::from_secs(30), client.call("initialize", init))
            .await
            .map_err(|_| "WBC 连接超时。请确认项目目录和 IDE 窗口一致，首次打开时请在 WBC 中检查工作区信任提示。未切换到其他窗口。")?
            .map_err(|_| "WBC 连接失败，请检查目标项目窗口、工作区信任和 IDE 的 ACP 支持")?;
        if info["protocolVersion"] != 1 || info["agentCapabilities"]["loadSession"] != true {
            return Err("当前 IDE 的 ACP 接口不支持通过 ACP v1 加载已有会话");
        }
        Ok(client)
    }
    pub async fn create(cwd: &str) -> Result<Self, &'static str> {
        let mut client = Self::initialize(Some(cwd)).await?;
        let params = json!({"cwd":client.directory,"mcpServers":[]});
        let (created, _) = timeout(Duration::from_secs(30), client.call("session/new", params))
            .await
            .map_err(|_| "新建会话超时，结果未知，请核对 IDE 勿重复创建")?
            .map_err(|_| "新建会话失败，请核对 IDE")?;
        let sid = created["sessionId"].as_str().ok_or("IDE 未返回会话 ID")?;
        Self::validate_id(sid)?;
        client.sid = sid.to_owned();
        client.models = Models::parse(&created);
        Ok(client)
    }
    pub async fn connect(sid: String, directory: Option<&str>) -> Result<Self, &'static str> {
        Self::validate_id(&sid)?;
        let mut client = Self::initialize(directory).await?;
        let cwd = match client.directory() {
            Some(path) => PathBuf::from(path),
            None => env::current_dir().map_err(|_| "无法获取启动目录")?,
        };
        client.sid = sid;
        let load = json!({"sessionId":client.sid,"cwd":cwd,"mcpServers":[]});
        let (loaded, _) = timeout(Duration::from_secs(30), client.call("session/load", load))
            .await
            .map_err(|_| "加载会话超时")?
            .map_err(|_| "无法加载会话，请检查当前账号和会话 ID")?;
        if loaded.get("sessionId").is_some_and(|id| id != &client.sid) {
            return Err("返回的会话 ID 不匹配");
        }
        client.models = Models::parse(&loaded);
        Ok(client)
    }
    async fn call(&mut self, method: &str, params: Value) -> io::Result<(Value, String)> {
        self.seq += 1;
        rpc(
            &mut self.reader,
            &mut self.writer,
            self.seq,
            method,
            params,
            &self.sid,
        )
        .await
    }
    pub async fn prompt(
        &mut self,
        text: String,
        control: Control<'_>,
    ) -> io::Result<Option<PromptOutput>> {
        self.seq += 1;
        let params = json!({"sessionId":self.sid,"prompt":[{"type":"text","text":text}]});
        let (result, reply) = exchange(
            &mut self.reader,
            &mut self.writer,
            self.seq,
            "session/prompt",
            params,
            &self.sid,
            Some(control),
        )
        .await?;
        match result["stopReason"].as_str() {
            Some("end_turn") => Ok(Some(reply)),
            Some("cancelled") => Ok(None),
            _ => Err(io::Error::other("incomplete turn")),
        }
    }
    pub async fn exited(&mut self) {
        let _ = self.process.wait().await;
    }
}

async fn write_frame(w: &mut (impl AsyncWrite + Unpin), value: Value) -> io::Result<()> {
    let mut bytes = serde_json::to_vec(&value)?;
    bytes.push(b'\n');
    timeout(Duration::from_secs(30), async {
        w.write_all(&bytes).await?;
        w.flush().await
    })
    .await
    .map_err(|_| io::ErrorKind::TimedOut)?
}
async fn rpc(
    reader: &mut (impl AsyncBufRead + Unpin),
    writer: &mut (impl AsyncWrite + Unpin),
    id: u64,
    method: &str,
    params: Value,
    sid: &str,
) -> io::Result<(Value, String)> {
    exchange(reader, writer, id, method, params, sid, None)
        .await
        .map(|(result, reply)| (result, reply.text))
}

#[derive(Default, Debug)]
pub struct PromptOutput {
    pub text: String,
    pub ran_directory_query: bool,
}

fn directory_query_completed(update: &Value) -> bool {
    if update["sessionUpdate"] != "tool_call" || update["status"] != "completed" {
        return false;
    }
    let input = &update["rawInput"];
    input.get("cwd").is_none()
        && input.get("workdir").is_none()
        && matches!(
            input["command"].as_str().map(str::trim),
            Some(
                r#"node -p "process.cwd()""#
                    | "node -p 'process.cwd()'"
                    | r#"powershell.exe -NoProfile -Command "(Get-Location).Path""#
            )
        )
}

pub struct Control<'a> {
    pub cancel: oneshot::Receiver<()>,
    pub activity: &'a (dyn Fn() + Sync),
    pub permission: &'a (dyn Fn(Value, oneshot::Sender<String>) -> bool + Sync),
}
async fn exchange(
    reader: &mut (impl AsyncBufRead + Unpin),
    writer: &mut (impl AsyncWrite + Unpin),
    id: u64,
    method: &str,
    params: Value,
    sid: &str,
    mut control: Option<Control<'_>>,
) -> io::Result<(Value, PromptOutput)> {
    write_frame(
        writer,
        json!({"jsonrpc":"2.0","id":id,"method":method,"params":params}),
    )
    .await?;
    let mut reply = PromptOutput::default();
    let mut line = Vec::new();
    let mut deadline = tokio::time::Instant::now() + Duration::from_secs(120);
    let mut pending: Option<(Value, oneshot::Receiver<String>)> = None;
    let mut cancelling = false;
    loop {
        // read_until retains a partial JSON frame when a control signal wins the race.
        let event = tokio::select! {
            biased;
            _=async {let _=(&mut control.as_mut().unwrap().cancel).await;}, if control.is_some() && !cancelling => {
                cancelling=true;
                if let Some((request,_))=pending.take(){
                    write_frame(writer,json!({"jsonrpc":"2.0","id":request,"result":{"outcome":{"outcome":"cancelled"}}})).await?;
                }
                write_frame(writer,json!({"jsonrpc":"2.0","method":"session/cancel","params":{"sessionId":sid}})).await?;
                deadline=tokio::time::Instant::now()+Duration::from_secs(30);
                continue;
            },
            choice=async {(&mut pending.as_mut().unwrap().1).await}, if pending.is_some()=>{
                let (request,_)=pending.take().unwrap();
                let option=choice.map_err(|_|io::ErrorKind::PermissionDenied)?;
                write_frame(writer,json!({"jsonrpc":"2.0","id":request,"result":{"outcome":{"outcome":"selected","optionId":option}}})).await?;
                deadline=tokio::time::Instant::now()+Duration::from_secs(300);
                continue;
            },
            _=tokio::time::sleep_until(deadline),if pending.is_none()=>return Err(io::ErrorKind::TimedOut.into()),
            n=reader.read_until(b'\n',&mut line)=>n?,
        };
        if event == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        let parsed = serde_json::from_slice::<Value>(&line);
        line.clear();
        let Ok(frame) = parsed else { continue };
        if let Some(event) = frame["method"].as_str() {
            let p = &frame["params"];
            if let Some(request) = frame.get("id") {
                if event == "session/request_permission" {
                    let (tx, rx) = oneshot::channel();
                    if !cancelling
                        && pending.is_none()
                        && p["sessionId"] == sid
                        && control
                            .as_ref()
                            .is_some_and(|c| (c.permission)(p.clone(), tx))
                    {
                        pending = Some((request.clone(), rx));
                        continue;
                    }
                    write_frame(writer,json!({"jsonrpc":"2.0","id":request,"result":{"outcome":{"outcome":"cancelled"}}})).await?;
                    if control.is_none() {
                        return Err(io::ErrorKind::PermissionDenied.into());
                    }
                } else {
                    write_frame(writer,json!({"jsonrpc":"2.0","id":request,"error":{"code":-32601,"message":"Unsupported method"}})).await?;
                }
                continue;
            }
            if event == "session/update" && p["sessionId"] == sid && !cancelling {
                deadline = tokio::time::Instant::now() + Duration::from_secs(300);
                if let Some(c) = &control {
                    (c.activity)();
                }
                reply.ran_directory_query |= directory_query_completed(&p["update"]);
            }
            let u = &p["update"];
            if method == "session/prompt"
                && event == "session/update"
                && p["sessionId"] == sid
                && u["sessionUpdate"] == "agent_message_chunk"
                && u["content"]["type"] == "text"
            {
                if let Some(text) = u["content"]["text"].as_str() {
                    reply.text.push_str(text)
                }
            }
        } else if frame["id"] == id {
            if frame.get("error").is_some() || !frame["result"].is_object() {
                return Err(io::Error::other("ACP request failed"));
            }
            return Ok((frame["result"].clone(), reply));
        }
    }
}
#[cfg(test)]
mod tests;
