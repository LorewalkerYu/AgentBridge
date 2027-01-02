interface AccessTarget {
  id: string
  cwd?: string
  cwdStatus?: string
  connected: boolean
  retry: number
  paused: boolean
  busy: boolean
  models?: {allowed:string[];available:string[]}
}

// Keep setup advice in the application. Only a ready target may replace the clipboard.
export async function copyAccessPrompt(
  port: number | null | undefined,
  target: AccessTarget,
  writeText: (prompt: string) => Promise<void>,
): Promise<string | null> {
  if (port === undefined) return '暂时无法确认服务状态，请在 AgentBridge 桌面端等待服务状态更新后重试。'
  if (port === null) return '服务未启动。请先点击「启动服务」，再连接目标会话。'
  if (target.retry) return '会话正在重连，请等状态变为「已连接」后重试。'
  if (target.busy) return '会话状态正在更新，请稍后重试。'
  if (!target.connected) return '会话未连接。请点击该会话右侧的「连接」，等状态变为「已连接」后重试。'
  if (target.models && !target.models.available.includes(target.models.allowed[0])) return '默认模型不可用。请在「配置 → 可用模型」中选择默认模型。'
  if (target.cwdStatus==='checking') return '助手正在核对工作目录，请稍后重试。'
  if (target.cwd && target.cwdStatus!=='verified') return '工作目录尚未核对一致，请打开会话配置检查路径。'
  if (target.paused) return '消息队列已暂停。请点击该会话的排队栏，选择「恢复队列」后重试。'
  try {
    await writeText(accessPrompt(port, target.id, target.cwd, target.models?.allowed.filter(id=>target.models?.available.includes(id))))
    return null
  } catch {
    return '无法写入剪贴板。请检查剪贴板权限后重试。'
  }
}

function accessPrompt(port: number, session: string, cwd?: string, models?:string[]) {
  const body = JSON.stringify({ session, cwd, message: '<你为本轮编写的任务指令>' })
  const base = `http://127.0.0.1:${port}`
  return `你负责指挥 WorkBuddy Code IDE 中的 AI，通过 AgentBridge 和它协作完成我交给你的任务。你负责拆解任务、下达指令、验收结果和向我汇报。

如果当前对话中已有明确的任务目标，检查服务后直接开始。在我授权的范围内，自行决定每轮派什么任务、如何措辞，无需我逐条确认。尚无任务时，只检查服务并等待目标，不发送测试消息。

每轮说明目标、必要的上下文、操作范围和验收标准。需要修改文件时，先核对目标项目和路径。${cwd?'请求中的 cwd 是固定工作目录，必须保留。与任务目录不一致时停止并报告。':''}根据回复检查实际成果和测试证据，必要时追问、要求修正或派发下一步任务，直到目标达成或遇到需要我决定的问题。最后汇报完成情况、验证结果和遗留问题。

在运行 AgentBridge 的电脑上用本地终端调用 HTTP 接口，基地址为 ${base}。先 GET /health，预期返回 AgentBridge OK。无法访问本机服务时说明原因并停止。

1. 下达任务用 POST /messages。请求正文用 UTF-8 JSON，Content-Type 为 application/json。保留固定的 session 值，只替换 message 并用 JSON 序列化。不要发送提示词本身或占位符。
${body}${models?.length?`\n可按任务需要添加 model 字段，只能使用这些模型 ID ${JSON.stringify(models)}。省略时使用第一项，-paid 可能产生费用。`:''}

2. 收到 202 后，用响应中的消息 id 替换 {id}，每秒 GET /messages/{id} 查询 status。queued 出现 blockedByApproval 时提醒我处理前序消息的审批。其他 queued、running、cancelling 时继续等待。若 running 的 lastActivity（毫秒时间戳）超过 60 秒未更新，提醒我检查 WBC 窗口。completed 时读取完整 reply，再 POST /messages/{id}/ack，正文 {}，预期 204。completed 只表示本轮收到回复，仍需验收任务结果。

3. 遇到 pending_approval，向我展示 approval.request 和 approval.options，等待我明确选择。仅用我本次选择的 optionId 提交 POST /messages/{id}/approvals/{approval.id}，正文 {"optionId":"所选值"}，收到 204 后继续查询。不得自动批准或复用旧决定。

4. 我要求取消时，POST /messages/{id}/cancel，正文 {}。202 只表示受理，继续查询至终态。遇到 failed、cancelled、超时、接口错误或未知状态时，保留已有回复，报告问题和消息 ID，不自动重发或改投其他会话。`
}
