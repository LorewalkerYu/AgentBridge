# AgentBridge 使用与接口指南

[返回项目首页](../README.md) · [下载 Windows x64 便携版](https://github.com/LorewalkerYu/AgentBridge/releases/latest)

## 首次使用

左侧按任务角色分组。「控制端」分派任务，可配置 Codex 或查看其他 AI 的接入方式。「执行端」处理任务，目前是 WorkBuddy Code IDE。点击它下方的「操作指引」可查看连接条件、操作步骤和审批说明。

1. 打开支持 ACP 的 WorkBuddy Code IDE，确认当前账号能打开目标会话。双击 `agentbridge.exe`。
2. 点击「＋ 添加会话」，粘贴 WBC 已有会话 ID，建议填写项目根目录，再点击「添加」。这一步只保存绑定，不扫描、不新建会话。
3. **点击「启动服务」**，等顶部显示「服务运行中」。启动服务不会自动连接会话。
4. 在目标会话右侧点击「连接」，等状态变为「已连接」。连接时可能打开 WBC 窗口。
5. 单击会话行打开对话，按 Enter 发送，Shift + Enter 换行。关闭对话不会中断通信。也可以直接使用下方的「AI 接入」。

「配置」可修改别名。点击排队栏管理队列或请求取消。下方「通信历史」只读，暂停滚动不影响通信。

列表的「会话来源」显示「手动添加」或「MCP 新建」。改别名、断开或重启后仍保留来源。旧版本没有记录来源的会话显示「未记录」，可在未连接时打开「配置」补录。来源只描述会话来历，与当前是否在线或谁发了消息无关。

## 工作目录

会话列表可按项目路径搜索。点击「工作目录」列查看指定目录和助手报告。断开后可在「配置」里修改路径。指定目录随绑定保存在本机，助手报告和核对结果只在当前连接有效。旧会话留空时沿用最近的 WBC 窗口，不自动核对。可以在会话空闲时点击「核对目录」，查看助手报告后再决定是否补录。

新建、连接或重连指定目录的助手时，AgentBridge 用 `buddycn.cmd --acp "<项目绝对路径>"` 选择窗口。Windows 盘符按 WBC 的小写形式传入。目录必须存在，仅支持本机路径。首次打开时请查看 WBC 的工作区信任提示，仅信任你确认过的项目。超时也可能与路径或窗口不匹配有关。

每次连接指定目录都会自动发送一条只读查询，使用助手的终端执行 `node -p "process.cwd()"`，没有 Node 时可使用 PowerShell。收到命令完成事件且助手报告的路径与指定目录一致后才放行任务。目录不符、核对失败或取消时请检查 WBC 窗口，再点击「核对目录」。这项检查依赖助手报告，不能限制助手访问项目外的文件。

## MCP 接入

在左侧「控制端」点击「Codex」，根据提示完成配置、启动服务和连接会话。在 Codex 中新开对话，可复制面板内的示例检查助手列表。展开「手动配置 Codex（MCP）」可复制注册命令。

要使用其他支持 Streamable HTTP 的 AI，点击「其他 AI」复制地址，再到该 AI 的 MCP 设置中添加服务。AgentBridge 与 MCP 共用一个本机端口。默认地址为 `http://127.0.0.1:12821/mcp`。多个控制端可以访问同一组已连接的会话。

**本机访问边界**　服务只监听回环地址，不验证调用程序身份。其他本机程序也能列出已连接会话、向它们派任务或提交审批决定。启用新建助手后，本机程序还可以创建真实 IDE 会话。请只在可信环境中使用。

点击「配置 Codex」，即可通过本机 Codex CLI 写入用户级配置，所有 Codex 项目均可使用。端口变更后可点击「更新地址」。开启「自动更新 Codex 接入地址」后，每次启动本机服务时都会检查配置，缺少条目时注册，普通本机地址端口不一致时更新。该选项默认关闭，不会开启新建助手权限。

应用会查找 PATH 中的 Codex CLI 以及 Windows 商店版 Codex 自带的 CLI。检测到同名配置被停用、指向其他服务或需要保留自定义选项时，不自动覆盖。注册状态只反映 Codex 配置，实际调用需要启动 AgentBridge 服务，并在 Codex 中打开新对话加载工具。

手动配置时可用第一条命令注册，第二条命令核对配置。

```powershell
codex mcp add agentbridge --url http://127.0.0.1:12821/mcp
codex mcp get agentbridge
```

在工作台连接指定会话。需要创建独立助手时，可在「Codex」或「其他 AI」面板中打开「允许 AI 新建 WorkBuddy 助手」。两处控制同一项权限，适用于所有控制端。默认关闭，每次启动服务需重新选择。通过 MCP 创建的会话会自动连接并出现在工作台。停止服务不会从 IDE 删除会话。创建前确认有权限，执行文件操作前核对 WBC 的实际工作目录。

可以直接给支持 MCP 的 AI 下达这样的任务。

> 用 AgentBridge 在当前项目创建一个 WorkBuddy 助手，把当前项目的绝对路径作为 cwd。等工作目录核对一致后，让它复现搜索结果重复的问题。你负责检查复现步骤和修复方案，先不要改文件。

| 工具 | 参数 | 结果与用法 |
|---|---|---|
| `list_sessions` | 无 | 返回已连接会话的 ID、别名、来源、队列、`cwd`、`reportedCwd`、`cwdStatus`、`verificationId`，还有本次服务的 `canCreate`。不扫描 IDE 历史 |
| `create_session` | `cwd` 必填 | 在指定项目新建助手。返回会话 `id`、`alias`、指定目录和核对消息 `verificationId`。用该消息 ID 查询结果，不重复创建 |
| `verify_directory` | `session` | 让已连接的空闲助手核对目录，返回消息 `id`。收到回复后查看 `list_sessions` |
| `send_task` | `session`、`message`、`cwd` | 已指定项目的会话必须传入相同的目标项目绝对路径。按 ID 或唯一别名派发任务，返回**消息** `id` |
| `get_result` | `id`、可选 `waitSeconds` | 默认等 10 秒，范围 0–25 秒。仍在排队、执行或取消时用同一 ID 继续查询。等待审批时立即返回选项 |
| `ack_result` | `id` | 完整读取 `completed` 回复后确认接收。可重复确认，不直接删除回复 |
| `cancel_task` | `id` | 请求取消，`cancelling` 时继续查询，直至得到终态 |
| `handle_approval` | `id`、`approvalId`、`optionId` | 只回传用户针对本次审批明确选定的选项，不得自动批准 |

Codex 需要在工具调用中填写当前项目的绝对路径，AgentBridge 不会从 HTTP 连接猜测控制端的目录。旧版不带参数的 `create_session` 调用需要更新。等待核对消息时按普通消息处理，收到回复后再用 `list_sessions` 确认 `cwdStatus` 为 `verified`。只有助手报告、未指定目标时显示 `reported`。

收到 `completed` 代表本轮回复已返回，任务成果仍需验收。丢失响应时不要重复提交、重复创建或改投其他会话。服务仍在运行时，换客户端连接也可凭消息 ID 查询。停止服务会清空内存消息。

## AI 接入提示词

会话显示「已连接」后，点击该行的「AI 接入」，把提示词发给能使用本机终端的可信 AI。提示词包含**该会话的实际 ID 和当前端口**。

如果服务未启动、会话未连接、正在重连或队列已暂停，应用会弹窗提示处理方法，保留原剪贴板内容。处理后再次点击「AI 接入」。如果剪贴板写入失败，也会弹窗说明。

如果对话中已有明确的任务，接入的 AI 可以直接指挥 IDE 中的 AI 执行，自行编写每轮指令、核对成果、追问和要求修正。没有任务时只检查服务，等待你给出目标。例如，可以直接交代这样的任务。

> 让 WorkBuddy 修复当前项目里搜索结果重复的问题。你负责复现和验收，要求它补回归测试，最后告诉我原因、改动和测试结果。

AgentBridge 负责传递指令和回复。任务拆解与验收由接入的 AI 完成。若 IDE 发来权限审批请求，由你做决定，接入的 AI 回传选择。

## 常见问题

- **找不到 `buddycn.cmd`**　连接时先查 `%LOCALAPPDATA%\Programs`，再查 `%ProgramFiles%`，在各目录下依次查找 `WorkBuddy Code CN\bin\buddycn.cmd` 和旧版 `CodeBuddy CN\bin\buddycn.cmd`，最后查找 PATH 中的绝对路径。自定义安装时，把桌面版的 `bin` 目录加入用户 PATH，重新打开 AgentBridge。仅安装 npm 版不会提供该文件。
- **「连接」是灰色的**　先点击列表提示条或窗口顶部的「启动服务」。
- **AI 报 `Connection refused`**　在运行 AgentBridge 的电脑上用 PowerShell 执行 `Invoke-RestMethod http://127.0.0.1:12821/health`（端口以「服务设置」为准）。若返回 `AgentBridge OK`，再检查会话是否已连接。检查 AI 是否使用了本机终端，而非云端沙箱。`127.0.0.1` 指向执行命令的环境。
- **端口被占用**　停止服务，在「服务设置」修改端口，重新启动并连接，再复制新的提示词。
- **一直等待审批**　在排队栏查看消息 ID，通过 HTTP 接口查询审批请求。工作台不提供批准按钮。

## HTTP 接口速查

以下路径相对于 `http://127.0.0.1:12821`（默认端口）。POST 使用 UTF-8 和 `Content-Type: application/json`。每次发送必须指定会话 ID 或唯一别名，没有默认会话。

```json
{"session":"<ID 或别名>","message":"<正文>"}
```

收到 202 后，用响应中的消息 `id` 替换下方 `{id}`。`queued` 或 `running` 时可每秒查询一次。`completed` 后读取完整 `reply` 再确认。遇到 `failed`、`cancelled` 或未知状态时停止，不自动重发或改投其他会话。

| 方法 | 路径 | 说明 |
|---|---|---|
| GET | /health | 服务探活，返回 `AgentBridge OK` |
| POST | /messages | 可选 `cwd` 校验目标目录。成功返回 202 和消息 `id`，缺目标 400，核对未通过或路径不匹配 409 |
| GET | /messages/{id} | 查询 status 与 reply（查询不等于确认） |
| POST | /messages/{id}/ack | 确认接收，204。仅 completed 可确认 |
| POST | /messages/{id}/approvals/{approval.id} | 审批决定，正文 `{"optionId":"..."}`，204 |
| POST | /messages/{id}/cancel | 请求取消，正文 `{}`。202 仅受理，`cancelling` ≠ 已停止 |

### 用 PowerShell 检查已有会话

将示例中的别名和路径替换为已连接会话的实际值。脚本会发送一条真实的只读任务，最多等待 60 秒。遇到审批、超时或失败时保留消息 ID，避免重复提交。

```powershell
$base = 'http://127.0.0.1:12821'
$task = @{
    session = '前端助手'
    cwd = 'D:\Projects\Atlas'
    message = '只读检查项目入口，列出相关文件名，不改文件。'
} | ConvertTo-Json
$sent = Invoke-RestMethod -Uri "$base/messages" -Method Post -ContentType 'application/json; charset=utf-8' -Body ([Text.Encoding]::UTF8.GetBytes($task)) -ErrorAction Stop
$url = "$base/messages/$($sent.id)"
Write-Output $url
for ($i = 0; $i -lt 60; $i++) {
    Start-Sleep -Seconds 1
    $result = Invoke-RestMethod -Uri $url -ErrorAction Stop
    if ($result.status -notin 'queued', 'running', 'cancelling') { break }
}
if ($result.status -eq 'completed') {
    Write-Output $result.reply
    Invoke-RestMethod -Uri "$url/ack" -Method Post -ContentType 'application/json' -Body '{}'
} else {
    $result | ConvertTo-Json -Depth 10
}
```

| 错误码 | 可能原因 |
| --- | --- |
| 400 | 缺少目标、路径无效或选项无效 |
| 403 | 消息请求带有 `Origin` |
| 404 | 会话或消息不存在 |
| 409 | 会话不可用、目录未核对一致、审批已失效或提前确认 |
| 429 | 队列或缓存已满 |

## 审批与取消

- **审批**　`pending_approval` 时向用户展示 `approval.request` 与 `approval.options`。用 `approval.id` 替换路径中的 `{approval.id}`，仅回传用户本次明确选定的 `optionId`。收到 204 后继续查询。默认无限等待。
- **取消**　已排队消息直接取消。在途消息须等上游确认，取消不回滚已发生的操作。若已完成则按完成结果处理。
- **超时**　首次响应 120 秒、事件空闲 300 秒、取消确认 30 秒。等待审批不计时。超时或断线标记通信失败，停止队列、不重发，不能据此判断上游是否停止。空闲进程退出最多重连 3 次，间隔 5 秒。

## 边界与数据保留

- **已验证**　桌面端与外部 HTTP 到 WBC 的真实文本往返、HTTP ACK。官方 MCP SDK 已验证工具发现、新建 WBC 助手、派发任务、跨连接取回回复并确认，HTTP 可读取相同 ACK 状态。
- **仅离线验证**　内存清理、队列控制、审批、取消、超时与重连状态。实际 WBC 环境仍需验证。
- 消息与回复只存内存，服务重启即丢失。512 MiB 是缓存预算而非进程内存硬限制，每 60 秒检查一次 24 小时留存，优先清除已确认或失败/取消的旧记录，未确认回复受保护，超预算拒收新消息。
- 本机接口无需凭据，其他本机程序也能发送消息或提交审批决定。请仅在可信环境中启动服务。
