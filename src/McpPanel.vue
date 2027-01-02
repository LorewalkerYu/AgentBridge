<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { invoke } from '@tauri-apps/api/core'
import { clientIds, clientLabels, clientNames, useBridge, type ClientId } from './bridge'
import { copyAccessPrompt } from './access'
import type { Session } from './workspace'

const pages = { manual: '手动接入', server: 'MCP 服务器' }
const page = defineModel<keyof typeof pages>('page', { required: true })
const props = defineProps<{ port: number, sessions: Session[] }>()
defineEmits<{ start: [], stop: [], settings: [], sessions: [] }>()
const bridge = useBridge()
const clients = bridge.clients
const running = computed(() => bridge.status?.port != null)
const connected = computed(() => props.sessions.filter(s => s.connected))
const selected = ref('')
const target = computed(() => connected.value.find(s => s.id === selected.value))
const url = computed(() => `http://127.0.0.1:${props.port}/mcp`)
const codexUrl = computed(() => `http://localhost:${props.port}/mcp`)
const clientUrl = (id: ClientId) => id === 'codex' ? codexUrl.value : url.value
const command = computed(() => `codex mcp add agentbridge --url ${codexUrl.value}`)
const example = '用 AgentBridge 看看有哪些 WorkBuddy 助手已连接。'
const removing = ref<ClientId>()
const settings = ref<ClientId>()
interface McpTool { name: string, summary: string, description: string, enabled: boolean }
type Change = { action: 'set', name: string, enabled: boolean } | { action: 'reset' }
const tools = ref<McpTool[]>([])
const allow = computed(() => tools.value.some(t => t.name === 'create_session' && t.enabled))
const count = computed(() => tools.value.filter(t => t.enabled).length)
const confirmReset = ref(false)
const changed = ref(false)
const dependencyWarning = computed(() => {
  const disabled = (name: string) => tools.value.some(t => t.name === name && !t.enabled)
  if (!count.value) return ''
  if (disabled('get_result') && (!disabled('send_task') || allow.value))
    return '已关闭 get_result，客户端将无法通过 MCP 查询任务回复和审批请求。'
  if (disabled('handle_approval') && !disabled('send_task'))
    return '已关闭 handle_approval，遇到审批时需要通过其他方式提交决定。'
  return ''
})
const busy = ref(false)
const permissionError = ref('')
const copyError = ref('')
const copied = ref('')
const checking = computed(() => clientIds.some(id => clients[id].pending))
const locked = computed(() => bridge.busy || bridge.writing || !bridge.status)
function label(id: ClientId) {
  const { pending, error, status } = clients[id]
  if (pending) return { check: '检测中…', remove: '移除中…', register: '配置中…' }[pending]
  return status ? clientLabels[status] : error ? '检测失败' : '未检测'
}
function refresh() {
  removing.value = undefined
  bridge.refreshClients(props.port)
}
function remove(id: ClientId) {
  removing.value = undefined
  void bridge.configure(id, props.port, 'remove')
}

let request = 0
async function updateTools(change: Change | null = null) {
  const current = ++request
  busy.value = true
  confirmReset.value = false
  permissionError.value = ''
  changed.value = false
  try {
    const result = await invoke<McpTool[]>('mcp_tools', { change })
    if (request !== current) return
    tools.value = result
    if (change) changed.value = true
    if (bridge.error.includes('mcp-tools.json')) bridge.error = ''
  } catch (e) {
    if (request === current) permissionError.value = String(e)
  } finally {
    if (request === current) busy.value = false
  }
}
watch(running, () => {
  tools.value = []
  changed.value = false
  void updateTools()
}, { immediate: true })
watch([page, selected, running], () => {
  copied.value = copyError.value = ''
  removing.value = undefined
  confirmReset.value = false
})
watch(page, value => {
  settings.value = undefined
  if (value === 'server' && !checking.value && !locked.value) refresh()
}, { immediate: true })
watch(connected, list => {
  if (!selected.value && list.length) selected.value = list[0].id
}, { immediate: true })

async function copyPrompt() {
  if (!target.value) return
  const id = target.value.id
  const problem = await copyAccessPrompt(bridge.busy ? undefined : bridge.status?.port, target.value,
    text => navigator.clipboard.writeText(text))
  if (id !== selected.value) return
  copyError.value = problem ?? ''
  copied.value = problem ? '' : id
}
async function copy(value: string) {
  copied.value = copyError.value = ''
  try {
    await navigator.clipboard.writeText(value)
    copied.value = value
  } catch {
    copyError.value = '复制失败，请检查剪贴板权限或手动复制。'
  }
}
</script>

<template>
  <div class="mcp">
    <nav aria-label="接入方式">
      <button type="button" v-for="(name, key) in pages" :key="key"
        :aria-pressed="page===key" @click="page=key">{{name}}</button>
    </nav>

    <template v-if="page==='manual'">
      <strong>复制给 AI 的会话提示词</strong>
      <p>适合能运行本机终端的 AI。把提示词和任务目标一起发给它，即可通过 HTTP 使用指定的助手，无需配置 MCP。</p>
      <div v-if="running && connected.length" class="next">
        <div class="row">
          <select aria-label="已连接的会话" v-model="selected" class="grow">
            <option v-if="!target" :value="selected" disabled>请选择已连接的会话</option>
            <option v-for="s in connected" :key="s.id" :value="s.id">{{s.alias}} · {{s.id}}</option>
          </select>
          <button type="button" class="primary" :disabled="!target || bridge.busy" @click="copyPrompt">
            {{copied && copied===selected?'已复制':'复制提示词'}}
          </button>
        </div>
        <p v-if="target">{{target.cwd || target.reportedCwd || '未指定工作目录'}}</p>
      </div>
      <p class="hint">也可以直接点击会话右侧的「AI 接入」。提示词包含会话 ID 和本机地址，请只发给可信的 AI。</p>
    </template>

    <template v-else>
      <div class="row">
        <strong>本机 MCP 服务器</strong>
        <span class="pill" :class="{on:running}"><i/>{{!bridge.status?'检测中':running?'运行中':'已停止'}}</span>
        <span class="grow"></span>
        <button type="button" class="plain session-count" @click="$emit('sessions')">{{sessions.length?'会话 '+connected.length+' / '+sessions.length:'添加会话'}} ›</button>
        <button type="button" :disabled="locked || running" :title="running?'停止服务后可修改端口':undefined" @click="$emit('settings')">修改端口</button>
        <button type="button" :class="{primary:!running}" :disabled="locked || busy"
          @click="running?$emit('stop'):$emit('start')">{{running?'停止服务':'启动服务'}}</button>
      </div>
      <details class="server-help">
        <summary>如何让 AI 使用这台 MCP 服务器？</summary>
        <p>AgentBridge 提供下方工具。接入后，你在常用的 AI 软件里交代任务，它就能调用工具与 WorkBuddy 助手协作。</p>
        <ol>
          <li>点击「启动服务」，保持 AgentBridge 运行。</li>
          <li>在「快速接入」中选择 Codex 或 Antigravity，点击「接入」。其他 AI 软件可复制「其他 AI」一行的地址，在 MCP 设置中添加 Streamable HTTP 服务器。</li>
          <li>在会话列表中连接已有助手。也可开启 <code>create_session</code>，允许 AI 在指定项目新建助手。</li>
          <li>在 AI 软件里刷新工具或新开对话，发送下面的示例。查询助手需要开启 <code>list_sessions</code>。</li>
        </ol>
        <div class="row">
          <span class="grow">{{example}}</span>
          <button type="button" @click="copy(example)">{{copied===example?'已复制':'复制示例'}}</button>
        </div>
      </details>
      <div class="row quick-heading">
        <strong>快速接入</strong>
        <span class="grow">对当前用户的所有项目生效</span>
        <button type="button" class="plain" :disabled="locked || checking" @click="refresh">重新检测</button>
      </div>
      <div class="quick">
        <div v-for="id in clientIds" :key="id" class="client" role="group" :aria-label="clientNames[id]">
          <div class="row">
            <b>{{clientNames[id]}}</b>
            <span role="status" class="pill" :class="{on:clients[id].status==='registered' && !clients[id].pending}">{{label(id)}}</span>
            <span class="grow"></span>
            <template v-if="removing!==id">
              <button type="button" class="plain options" :aria-expanded="settings===id"
                :aria-label="clientNames[id]+' 接入设置'" @click="settings=settings===id?undefined:id">
                {{settings===id?'收起':clients[id].auto?'自动接入已开':'设置'}}
              </button>
              <button v-if="clients[id].status==='registered' || clients[id].status==='different_port'" type="button"
                :disabled="locked || !!clients[id].pending" @click="removing=id">移除</button>
              <button v-if="clients[id].status==='missing' || clients[id].status==='different_port'" type="button"
                class="primary" :disabled="locked || !!clients[id].pending" @click="bridge.configure(id,port,'register')">
                {{clients[id].status==='missing'?'接入':'更新地址'}}
              </button>
            </template>
          </div>
          <div v-if="removing===id" class="confirm" role="group" :aria-label="'从 '+clientNames[id]+' 移除 AgentBridge'">
            <p>仅删除 {{clientNames[id]}} 的用户级 agentbridge 条目并关闭自动接入。服务、会话和其他软件保持不变。</p>
            <div class="row">
              <button type="button" @click="removing=undefined">取消</button>
              <button type="button" class="danger" :disabled="locked || !!clients[id].pending" @click="remove(id)">确认移除</button>
            </div>
          </div>
          <template v-else>
            <p v-if="clients[id].error" role="alert">{{clients[id].error}}</p>
            <p v-if="clients[id].status==='conflict'">同名配置已停用、指向其他服务或包含自定义设置。已保留原配置，请在 {{clientNames[id]}} 中核对。</p>
            <p v-if="clients[id].status==='unavailable'">{{id==='codex'?'未找到 Codex CLI。请检查安装或 PATH。':'未找到 Antigravity 或用户配置。请先在 Antigravity 打开 MCP 设置。'}}</p>
            <div v-if="settings===id" class="client-settings">
              <div class="row client-url">
                <code class="grow">{{clientUrl(id)}}</code>
                <button type="button" :aria-label="'复制 '+clientNames[id]+' 接入地址'" @click="copy(clientUrl(id))">{{copied===clientUrl(id)?'已复制':'复制地址'}}</button>
              </div>
              <p v-if="id==='codex' && clients.codex.status==='different_port'">更新后将使用 localhost 和当前端口，可避免部分系统代理转发本机请求。</p>
              <label v-if="clients[id].auto || ['registered','missing','different_port'].includes(clients[id].status || '')" class="auto">
                <input type="checkbox" :checked="clients[id].auto" :disabled="locked || !!clients[id].pending"
                  @change="bridge.setAuto(id,($event.target as HTMLInputElement).checked)">
                启动服务时自动接入并更新地址
              </label>
              <template v-if="id==='codex' && (clients.codex.status==='missing' || clients.codex.status==='unavailable')">
                <p>也可在终端手动注册 Codex，执行前请确认没有同名配置。</p>
                <div class="field"><code>{{command}}</code>
                  <button type="button" @click="copy(command)">{{copied===command?'已复制':'复制命令'}}</button>
                </div>
              </template>
            </div>
          </template>
        </div>
        <div class="row other-ai">
          <b>其他 AI</b>
          <span class="transport">Streamable HTTP</span>
          <input class="grow" aria-label="MCP 服务器地址" readonly :value="url" @focus="($event.target as HTMLInputElement).select()">
          <button type="button" @click="copy(url)">{{copied===url?'已复制':'复制地址'}}</button>
        </div>
      </div>
      <p class="hint">「已配置」表示已保存地址。变更后请在 Codex 新开对话，或在 Antigravity 重载 MCP。</p>
      <div class="row tool-heading">
        <strong>MCP 工具</strong>
        <span class="pill" role="status" :class="{on:count}">{{tools.length?count+' / '+tools.length+' 已启用':busy?'读取中…':'读取失败'}}</span>
        <span class="grow"></span>
        <button type="button" class="plain" :disabled="busy || bridge.busy" @click="confirmReset=!confirmReset">恢复默认</button>
      </div>
      <div v-if="confirmReset" class="confirm">
        <p>恢复后仅关闭新建助手，其余工具都会启用。所有接入的 AI 共享这项更改。</p>
        <div class="row">
          <button type="button" @click="confirmReset=false">取消</button>
          <button type="button" class="primary" :disabled="busy || bridge.busy" @click="updateTools({action:'reset'})">确认恢复</button>
        </div>
      </div>
      <p v-if="permissionError" role="alert">{{permissionError}} <button type="button" @click="updateTools()">重新读取</button></p>
      <div class="tool-list" :aria-busy="busy">
        <button v-for="tool in tools" :key="tool.name" type="button" role="switch"
          :aria-checked="tool.enabled" :title="tool.description"
          :disabled="busy || bridge.busy || confirmReset || (!running && tool.name==='create_session')"
          @click="updateTools({action:'set', name:tool.name, enabled:!tool.enabled})">
          <span>
            <code>{{tool.name}}</code>
            <small>{{tool.summary}}<em v-if="tool.name==='create_session'">仅本次</em></small>
          </span>
          <span aria-hidden="true" class="switch"></span>
        </button>
      </div>
      <div class="tool-info">
        <p v-if="dependencyWarning" class="caution">{{dependencyWarning}}</p>
        <p v-if="allow" class="caution">新建助手仅本次运行有效。首次打开项目时请检查 WBC 的信任提示。</p>
        <p v-else>{{running?'新建助手仅本次运行有效。':'启动后可临时开启新建助手。'}}其他工具设置自动保存。</p>
        <p v-if="changed" class="change-note" role="status">已生效。若客户端仍显示旧列表，请刷新 MCP 或新开对话。</p>
        <p>开关对所有通过 MCP 接入的 AI 生效。普通 HTTP 接口不受限制，请仅在可信环境使用。</p>
      </div>
    </template>

    <div v-if="page==='manual' && !running" class="row next">
      <span class="grow">本机服务已停止，启动后才能派发任务。</span>
      <button type="button" class="primary" :disabled="locked" @click="$emit('start')">启动服务</button>
    </div>
    <div v-else-if="page==='manual' && !connected.length" class="row next">
      <span class="grow">还没有已连接的助手。</span>
      <button type="button" @click="$emit('sessions')">{{sessions.length?'去连接会话':'添加会话'}}</button>
    </div>
    <p v-if="bridge.error" role="alert">{{bridge.error}}</p>
    <p v-if="copyError" role="alert">{{copyError}}</p>
  </div>
</template>

<style scoped>
.mcp{font-size:13px;line-height:1.55}
.mcp strong,.mcp label{font-size:14px;font-weight:600}
.mcp p{margin:5px 0 0;line-height:1.6}
.mcp nav{display:flex;gap:4px;background:#eff4f7;border-radius:9px;padding:4px;margin-bottom:16px}
nav button{flex:1;background:none;border-color:transparent;color:#52677c}
nav button[aria-pressed=true]{background:white;color:var(--teal);font-weight:600;box-shadow:0 1px 5px #24394a1a}
.row,.field,.mcp label{display:flex;align-items:center;gap:8px}
.row button,.field button{padding:5px 10px}
.row .plain,.field button{color:var(--teal)}
.next,.confirm{background:#eef7f6;padding:12px;border-radius:9px;margin-top:12px}
.field{padding:7px 8px 7px 10px;border-radius:7px;background:#f1f6f8;margin:8px 0 12px}
.field input,.field code{flex:1;border:none;padding:0;background:none;font:13px/1.5 Consolas,monospace;overflow-wrap:anywhere}
.quick-heading{border-top:1px solid var(--line);padding-top:5px;margin-bottom:4px}
.quick-heading .grow{font-size:12px;color:var(--mute)}
.quick{border:1px solid var(--line);border-radius:9px;overflow:hidden}
.client,.other-ai{padding:5px 10px}
.client+.client,.other-ai{border-top:1px solid var(--line)}
.quick .row{min-height:28px}
.quick .row b{width:92px}
.quick .pill{padding:2px 8px}
.quick button{padding:3px 10px}
.options::after{content:"";display:inline-block;width:5px;height:5px;border:solid currentColor;border-width:0 1px 1px 0;transform:rotate(45deg);margin:0 0 3px 7px}
.options[aria-expanded=true]::after{transform:rotate(225deg);margin-bottom:0}
.client-settings{padding:8px 10px;background:#f2f7f8;border-radius:7px;margin:5px 0 2px}
.client-settings .field{padding:0;margin:5px 0 0}
.client-settings .auto{margin-top:6px}
.client-url code,.other-ai input{font:13px Consolas,monospace}
.other-ai input{background:none;border:none;padding:2px 0}
.mcp label.auto{font-size:12px;font-weight:400;color:#536777;gap:6px;cursor:pointer}
.auto input{margin:0;accent-color:var(--teal)}
.transport{font-size:12px;color:#52677c;padding-right:9px;border-right:1px solid #c8d4df}
.tool-heading{margin:0 0 5px}
.server-help{margin:0 0 8px}
.server-help[open]{padding:10px 12px;border-radius:8px;background:#f0f7f6}
.server-help ol{padding-left:20px;line-height:1.65;margin:7px 0 10px}
.server-help li+li{margin-top:4px}
.server-help .row{background:white;border-radius:6px;padding:6px 8px}
.tool-heading .plain,.quick-heading .plain{padding-right:1px}
.quick-heading button,.tool-heading button{padding-block:2px}
.tool-list{display:grid;grid-template-columns:1fr 1fr;gap:6px 8px}
.tool-list button{display:flex;text-align:left;justify-content:space-between;align-items:center;border:1px solid #dfe7eb;padding:5px 10px;gap:5px}
.tool-list button[aria-checked=true]{background:#f3f9f8;border-color:#d7eae6}
.tool-list button:disabled{opacity:.75}
.tool-list code{font:600 13px/1.3 Consolas,monospace}
.tool-list small{display:block;font-size:12px;color:#536777;line-height:1.4}
.tool-list em{margin-left:6px;color:#935619;font:12px 'Microsoft YaHei',sans-serif}
.switch{background:#91a2af;flex:none;border-radius:14px;padding:3px;width:30px;height:18px}
.switch::before{content:"";display:block;width:12px;height:12px;border-radius:50%;background:white}
[aria-checked=true] .switch{background:var(--teal)}
[aria-checked=true] .switch::before{transform:translateX(12px)}
.tool-info{margin-top:9px}
.tool-info p,.mcp .change-note{font-size:12px;margin:0}
.mcp .change-note{color:var(--teal)}
.tool-info .caution{color:#915416}
.tool-heading+.confirm{margin:0 0 8px}
.mcp .scope,.confirm{color:#805421;background:#fff6e9;font-size:12px}
.confirm p{margin:0 0 8px}
.confirm .row{justify-content:flex-end}
.confirm .danger{background:#ac4023;color:white}
.mcp .hint{margin:8px 0;font-size:12px}
.mcp summary{color:var(--teal);cursor:pointer}
@media(forced-colors:active){.switch{forced-color-adjust:none}}
@media(max-height:760px){
  .mcp nav{margin-bottom:8px}
  .mcp nav button{padding-block:5px}
  .client,.other-ai{padding-block:3px}
  .tool-list{gap:4px 8px}
  .tool-list button{padding-block:3px;line-height:1.3}
  .tool-info,.server-help,.mcp .hint{margin-block:4px}
  .quick-heading{padding-top:2px;margin-bottom:3px}
}
@media(max-height:570px){
  .tool-list{gap:4px}
  .tool-list button{padding-block:2px}
  .mcp nav,.field{margin-bottom:6px}
  .next{margin-top:6px;padding:8px}
}
</style>
