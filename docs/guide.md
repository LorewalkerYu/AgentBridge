# AgentBridge 使用与接口指南

[返回项目首页](../README.md) · [下载 Windows x64 便携版](https://github.com/LorewalkerYu/AgentBridge/releases/latest)

## 首次使用

左侧「接入管理」提供「手动接入」和「MCP 服务器」两种方式。也可点击右上角的「接入管理」切换页面。执行任务的 WorkBuddy Code IDE 位于「执行端」，下方有专门的「操作指引」。

| 目标 | 入口 |
| --- | --- |
| 把指定会话交给能使用本机终端的 AI | **手动接入**，选择已连接的会话，复制提示词发给 AI |
| 启停本机服务、复制地址或允许新建助手 | **MCP 服务器**，停止服务后可修改端口 |
| 给 Codex、Antigravity 添加或移除 AgentBridge | **MCP 服务器 → 快速接入**，每个软件单独管理 |

1. 打开支持 ACP 的 WorkBuddy Code IDE，确认当前账号能打开目标会话。双击 `agentbridge.exe`。
2. 点击「＋ 添加会话」，粘贴 WBC 已有会话 ID，建议填写项目根目录，再点击「添加」。这一步只保存绑定，不扫描、不新建会话。
3. **点击「启动服务」**，等顶部显示「服务运行中」。启动服务不会自动连接会话。
4. 在目标会话右侧点击「连接」，等状态变为「已连接」。连接时可能打开 WBC 窗口。
5. 单击会话行打开对话，按 Enter 发送，Shift + Enter 换行。关闭对话不会中断通信。也可以直接使用下方的「AI 接入」。

「配置」可修改别名。点击排队栏管理队列或请求取消。

### 清空通信历史

在「通信历史」右上角点击「清空历史」，核对条数，再点「确认清空」。默认清空列表中的所有记录。若只想清空某个会话或某个方向，请先筛选。暂停滚动时只清空暂停画面中符合筛选条件的记录，恢复滚动后可看到新消息。

清空只改变当前窗口的历史列表，不删除会话对话，不取消任务，也不确认或删除客户端尚未取走的回复。即使清空了请求，之后收到的回复仍会显示。

列表的「会话来源」显示「手动添加」或「MCP 新建」。改别名、断开或重启后仍保留来源。旧版本没有记录来源的会话显示「未记录」，可在未连接时打开「配置」补录。来源只描述会话来历，与当前是否在线或谁发了消息无关。

## Windows 系统托盘

点击主窗口右上角的 × 或按 Alt + F4，默认每次询问。选择「最小化到托盘」可在后台继续运行服务和会话，选择「退出程序」会停止服务并清空内存消息。点击「取消」或按 Esc 可返回原来的界面。

![关闭窗口时选择最小化到托盘或退出程序](images/close.png)

勾选「记住我的选择」后，以后关闭主窗口时会直接执行所选操作。点击主窗口底部的「关闭方式」可随时改为「每次询问」「最小化到托盘」或「退出程序」。托盘不可用时，关闭主窗口会退出程序。标题栏的最小化按钮仍会把窗口放到任务栏。

- **恢复窗口**　左键单击托盘图标、右键选「显示主窗口」，或再次运行程序。图标可能在时钟旁的隐藏图标菜单里。
- **查看状态**　鼠标悬停或右键查看服务端口、已连接会话数。图标上有橙点时，表示 WBC 通过 ACP 发来了待审批请求。打开主窗口查看详情，在控制端处理。
- **完全退出**　右键选「退出 AgentBridge」。退出会断开会话、停止本地服务并清空内存记录。退出前请先收取重要回复，已在 WBC 中执行的操作可能仍会继续。

## 每个会话的可用模型

连接后打开「配置 → 可用模型」，搜索并勾选允许控制端使用的模型，再选择默认模型并保存。选择按会话保存在本机。连接或重连时重新读取 WBC 的列表。MCP 新建的会话也采用相同初始设置。

- 初始只允许 `hy4.1-flash` 和 `hy4.1-flash-paid`。后者可能产生费用，不希望控制端选择时可取消勾选。启用 `auto` 会把具体模型选择交给 WBC。
- 手动消息、目录核对和未指定模型的 REST 任务使用界面保存的默认模型，初始为 `hy4.1-flash`。默认模型缺失时不会自动改用付费模型。保存有效的默认模型后，若工作目录显示「待核对」，请在「常规」中点击「核对目录」。
- 对 MCP 任务，先用 `list_models` 查询该会话获准的模型。调用 `set_model` 后，该连接的所有 MCP 控制端共享临时默认模型。重新连接或保存可用模型设置会清除临时选择。只想用一次时传入 `send_task.model`，不会修改后续任务的默认值。
- 任务入队时确定模型。发送前，AgentBridge 再次检查权限并要求 WBC 确认选择。排队时模型被禁用会收到 `model_unavailable`，WBC 没有确认选择会收到 `model_selection_failed`，两者都不会发送本轮任务。已发出的任务不受后续修改影响。
- 限制适用于经 AgentBridge 派发的请求。模型切换会改变 IDE 中该会话的设置。列表来自 WBC，实际可用性、计费和路由以 WBC 为准。

## 工作目录

会话列表可按项目路径搜索。点击「工作目录」列查看指定目录和助手报告。断开后可在「配置」里修改路径。指定目录随绑定保存在本机，助手报告和核对结果只在当前连接有效。旧会话留空时沿用最近的 WBC 窗口，不自动核对。可以在会话空闲时点击「核对目录」，查看助手报告后再决定是否补录。

新建、连接或重连指定目录的助手时，AgentBridge 用 `buddycn.cmd --acp "<项目绝对路径>"` 选择窗口。Windows 盘符按 WBC 的小写形式传入。目录必须存在，仅支持本机路径。首次打开时请查看 WBC 的工作区信任提示，仅信任你确认过的项目。超时也可能与路径或窗口不匹配有关。

每次连接指定目录都会自动发送一条只读查询，使用助手的终端执行 `node -p "process.cwd()"`，没有 Node 时可使用 PowerShell。收到命令完成事件且助手报告的路径与指定目录一致后才放行任务。目录不符、核对失败或取消时请检查 WBC 窗口，再点击「核对目录」。这项检查依赖助手报告，不能限制助手访问项目外的文件。

## MCP 接入

MCP 让 AI 软件按统一的方式使用外部工具。以查询 GitHub 上的 issue 为例，AI 软件（宿主）负责对话，内置的 MCP 客户端连接 GitHub MCP 服务器，获取工具清单、发送查询请求，再把结果交回 AI 软件。服务器负责执行查询。一个宿主可以同时连接多个服务器，每条连接各有一个客户端。

在「MCP 服务器」中可启停服务、接入 AI 软件并管理工具。服务器页的「如何让 AI 使用这台 MCP 服务器？」可展开查看接入步骤及可复制的测试示例。

在「MCP 服务器 → 快速接入」选择 Codex 或 Antigravity，点击「接入」。地址写入当前用户的配置，对所有项目生效。「已配置」表示地址已保存，客户端是否在线需到相应应用中确认。启动服务后，在 Codex 新开对话，或在 Antigravity 重新加载 MCP 配置，试着发送「用 AgentBridge 看看有哪些 WorkBuddy 助手已连接」。

其他支持 Streamable HTTP 的客户端可以在「快速接入」的「其他 AI」一行复制地址后自行添加。HTTP 和 MCP 共用端口，同时启停。默认 MCP 地址为 `http://127.0.0.1:12821/mcp`。多个控制端可以访问同一组已连接的会话。

**本机访问边界**　服务只监听回环地址，不验证调用程序身份。其他本机程序也能列出已连接会话、向它们派任务或提交审批决定。启用新建助手后，本机程序还可以创建真实 IDE 会话。请只在可信环境中使用。

服务停止时也可以管理客户端。修改端口后，点击对应客户端的「更新地址」。点击对应软件旁的「设置」，可查看、复制接入地址，或单独勾选「启动服务时自动接入并更新地址」，默认关闭，保留旧版 Codex 的设置。开启后，启动服务时会补上缺少的条目，或更新已保存的普通本机地址。

点击「移除」并确认，只删除对应客户端的用户级 `agentbridge` 条目，同时关闭它的自动接入。其他客户端、服务器和 WBC 会话保留。已加载的配置可能需要重载才会失效。要立即停止所有本机调用，请停止服务，注意这会清空内存中的消息记录。

- **Codex** 通过 PATH 中的 Codex CLI 或 Windows 商店版自带的 CLI 管理。默认注册 `http://localhost:12821/mcp`。部分 Windows 系统代理明确排除了 `localhost`，而 Codex 对 `127.*` 这样的通配规则可能不会按预期直连。旧版数字地址可点「更新地址」迁移。
- **Antigravity** 使用[官方用户级配置](https://antigravity.google/docs/mcp) `~/.gemini/config/mcp_config.json` 中的 `mcpServers.agentbridge.serverUrl`。若只有旧版的 `~/.gemini/antigravity/mcp_config.json`，则使用该文件。项目和插件配置保持原样。
- 同名条目已停用、指向其他服务或包含自定义选项时，请在对应客户端中核对。AgentBridge 会保留这些条目。处理后可点「重新检测」。

若要手动注册 Codex，可在尚未接入时展开 Codex 旁的「设置」复制命令。请先确认没有同名条目，再运行第一条命令。第二条命令用于核对配置。

```powershell
codex mcp add agentbridge --url http://localhost:12821/mcp
codex mcp get agentbridge
```

### 管理工具

在「接入管理 → MCP 服务器」查看工具名、中文用途和已启用数量。悬停可读完整说明，点击工具开关即可更改。设置对所有 MCP 客户端生效，普通 HTTP 接口和桌面操作不受影响。

- 默认启用 9 个工具。`create_session` 只能在服务运行时临时开启，停止服务后自动关闭。其余工具的设置保存在本机，服务停止时也能编辑。「恢复默认」需要确认，会重新启用其余 9 个工具并关闭 `create_session`。
- `tools/list` 只返回已启用的工具。服务端即时拒绝已禁用工具的新调用，已开始的操作不会因此取消。部分客户端缓存了列表，调整后请刷新 MCP 或新开对话。
- 若需完整的派发与验收流程，保留 `send_task`、`get_result` 和 `ack_result`。关闭 `handle_approval` 后，客户端无法通过 MCP 提交审批决定。关闭 `set_model` 仅停止切换后续任务的默认模型，单次任务仍可在授权范围内指定模型。要限制可选范围，请用「会话配置 → 可用模型」。

在工作台连接指定会话。需要创建独立助手时，可在「MCP 服务器」中打开 `create_session`（新建 WorkBuddy 助手）。通过 MCP 创建的会话会自动连接并出现在工作台。停止服务不会从 IDE 删除会话。创建前确认有权限，执行文件操作前核对 WBC 的实际工作目录。

可以直接给支持 MCP 的 AI 下达这样的任务。

> 用 AgentBridge 在当前项目创建一个 WorkBuddy 助手，把当前项目的绝对路径作为 cwd。等工作目录核对一致后，让它复现搜索结果重复的问题。你负责检查复现步骤和修复方案，先不要改文件。

| 工具 | 参数 | 结果与用法 |
|---|---|---|
| `list_sessions` | 无 | 返回已连接会话的 ID、别名、来源、队列、`cwd`、`reportedCwd`、`cwdStatus`、`verificationId`、可选模型 `allowedModels`、默认模型 `defaultModel`、待审批消息 `approvalMessageId`，还有本次服务的 `canCreate`。不扫描 IDE 历史 |
| `create_session` | `cwd` 必填 | 在指定项目新建助手。返回会话 `id`、`alias`、指定目录和核对消息 `verificationId`。用该消息 ID 查询结果，不重复创建 |
| `verify_directory` | `session` | 让已连接的空闲助手核对目录，返回消息 `id`。收到回复后查看 `list_sessions` |
| `list_models` | `session` | 返回会话获准且可用的模型 ID 列表 `allowedModels`、WBC 上次确认的 `currentModel`、后续 MCP 任务使用的 `defaultModel` 和界面保存的 `configuredDefaultModel`。未知或不可用的项为 `null` |
| `set_model` | `session`、`model` | 空闲且队列为空时切换 WBC 模型。收到 WBC 确认后返回更新的模型信息，不发送对话消息。切换期间请等待结果再派发任务 |
| `send_task` | `session`、`message`、`cwd`、可选 `model` | `model` 必须是 `allowedModels` 中的准确 ID，省略时使用默认模型。 已指定项目的会话必须传入相同的目标项目绝对路径。按 ID 或唯一别名派发任务，返回**消息** `id` |
| `get_result` | `id`、可选 `waitSeconds` | 默认等 10 秒，范围 0–25 秒。仍在排队、执行或取消时用同一 ID 继续查询。等待审批时立即返回选项 |
| `ack_result` | `id` | 完整读取 `completed` 回复后确认接收。可重复确认，不直接删除回复 |
| `cancel_task` | `id` | 请求取消，`cancelling` 时继续查询，直至得到终态 |
| `handle_approval` | `id`、`approvalId`、`optionId` | 只回传用户针对本次审批明确选定的选项，不得自动批准 |

可以直接对 Codex 说「查询前端助手可用的模型，若有 hy4.1-flash，就把它设为后续 MCP 任务的默认模型，并告诉我 WBC 确认的结果。」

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
- **Codex 显示「工具不可用」且握手报 HTTP 502**　先在「MCP 服务器 → 快速接入」核对 Codex 地址。点击「更新地址」后，在 Codex 新开对话并让它调用 `list_sessions`。若仍报 502，请检查本机代理是否允许 `localhost` 直连。仅看到「已配置」不能确认工具已加载。
- **AI 报 `Connection refused`**　在运行 AgentBridge 的电脑上用 PowerShell 执行 `Invoke-RestMethod http://127.0.0.1:12821/health`（端口以「MCP 服务器」显示的地址为准）。若返回 `AgentBridge OK`，再检查会话是否已连接。检查 AI 是否使用了本机终端，而非云端沙箱。`127.0.0.1` 指向执行命令的环境。
- **端口被占用**　停止服务，在「MCP 服务器」修改端口，重新启动并连接。然后在「MCP 服务器 → 快速接入」更新地址，或重新复制提示词。
- **一直等待审批**　点击顶部的「等待审批」查看请求，复制消息 ID。可告诉 Codex「请用 AgentBridge 查询消息 ID …，展示审批选项，等我选择」。也可通过 HTTP 提交本次决定，或在工作台请求取消。

## HTTP 接口速查

以下路径相对于 `http://127.0.0.1:12821`（默认端口）。POST 使用 UTF-8 和 `Content-Type: application/json`。每次发送必须指定会话 ID 或唯一别名，没有默认会话。

```json
{"session":"<ID 或别名>","message":"<正文>"}
```

收到 202 后，用响应中的消息 `id` 替换下方 `{id}`。`queued` 或 `running` 时可每秒查询一次。`completed` 后读取完整 `reply` 再确认。遇到 `failed`、`cancelled` 或未知状态时停止，不自动重发或改投其他会话。

| 方法 | 路径 | 说明 |
|---|---|---|
| GET | /health | 服务探活，返回 `AgentBridge OK` |
| POST | /messages | 可选 `cwd` 校验目标目录，可选 `model` 指定本轮模型。成功返回 202 和消息 `id`，缺目标 400，核对未通过或路径不匹配 409 |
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
| 403 | 消息请求带有 `Origin`，或模型未获允许、不可用 |
| 404 | 会话或消息不存在 |
| 409 | 会话不可用、目录未核对一致、审批已失效或提前确认 |
| 429 | 队列或缓存已满 |

## 审批与取消

工作台顶部和对话窗口会显示 WBC 通过 ACP 发来的审批请求和等待时长。搜索会话和暂停历史滚动不会隐藏顶部提醒。控制端查询正在审批的消息时，`get_result` 会立即返回。如果后续消息仍为 `queued` 且带有 `blockedByApproval`，该字段是正在等待审批的前序消息 ID，需单独查询。

运行中的消息提供 `lastActivity`（Unix 毫秒）。约 60 秒未收到进度时，工作台提示检查 WBC 窗口。工作区信任等弹窗可能仅出现在 IDE 内，长时间没有进度无法证明 WBC 正在等待授权。

- **审批**　`pending_approval` 时向用户展示 `approval.request` 与 `approval.options`。用 `approval.id` 替换路径中的 `{approval.id}`，仅回传用户本次明确选定的 `optionId`。收到 204 后继续查询。默认无限等待。
- **取消**　已排队消息直接取消。在途消息须等上游确认，取消不回滚已发生的操作。若已完成则按完成结果处理。
- **超时**　首次响应 120 秒、事件空闲 300 秒、取消确认 30 秒。等待审批不计时。超时或断线标记通信失败，停止队列、不重发，不能据此判断上游是否停止。空闲进程退出最多重连 3 次，间隔 5 秒。

## 边界与数据保留

- **已验证**　桌面端与外部 HTTP 到 WBC 的真实文本往返、HTTP ACK。官方 MCP SDK 已验证工具发现、新建 WBC 助手、派发任务、跨连接取回回复并确认，HTTP 可读取相同 ACK 状态。
- **仅离线验证**　内存清理、队列控制、审批、取消、超时与重连状态。实际 WBC 环境仍需验证。
- 消息与回复只存内存，服务重启即丢失。512 MiB 是缓存预算而非进程内存硬限制，每 60 秒检查一次 24 小时留存，优先清除已确认或失败/取消的旧记录，未确认回复受保护，超预算拒收新消息。
- 本机接口无需凭据，其他本机程序也能发送消息或提交审批决定。请仅在可信环境中启动服务。
