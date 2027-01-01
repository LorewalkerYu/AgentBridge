<script setup lang="ts">
import { computed, onMounted, ref, watch } from 'vue'
import { invoke } from '@tauri-apps/api/core'
import { useBridge } from './bridge'

const props = defineProps<{ codex: boolean, port: number, running: boolean, connected: number, total: number }>()
defineEmits<{ start: [], sessions: [] }>()
const bridge = useBridge()
onMounted(() => {
  if (props.codex && !bridge.codexBusy) void bridge.checkCodex(props.port)
})
const url = computed(() => `http://127.0.0.1:${props.port}/mcp`)
const command = computed(() => `codex mcp add agentbridge --url ${url.value}`)
const example = '用 AgentBridge 看看有哪些 WorkBuddy 助手已连接。'
const allow = ref(false)
const busy = ref(false)
const permissionError = ref('')
const copyError = ref('')
const copied = ref('')
const needsSetup = computed(() => bridge.codex === 'missing' || bridge.codex === 'different_port')

async function creation(next: boolean | null) {
  busy.value = true
  permissionError.value = ''
  try {
    allow.value = await invoke<boolean>('mcp_creation', { allow: next })
  } catch (e) {
    permissionError.value = String(e)
  } finally {
    busy.value = false
  }
}
watch(() => props.running, running => {
  allow.value = false
  if (running) void creation(null)
}, { immediate: true })

async function copy(value: string) {
  copied.value = ''
  copyError.value = ''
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
    <template v-if="codex">
      <div class="row">
        <strong>本机 Codex</strong>
        <span role="status" class="pill" :class="{on:bridge.codex==='registered' && !bridge.codexBusy}">
          {{bridge.codexLabel}}
        </span>
        <span class="grow"></span>
        <button type="button" class="plain" :disabled="bridge.codexBusy || bridge.busy" @click="bridge.checkCodex(port)">重新检测</button>
      </div>
      <p v-if="bridge.codexError" role="alert">{{bridge.codexError}}</p>
      <p v-if="bridge.codex==='conflict'">Codex 中的 agentbridge 已停用或有自定义设置。请在 Codex 中核对，现有配置会保留。</p>
      <div v-else-if="needsSetup" class="next">
        <p>{{bridge.codex==='missing'?'把 AgentBridge 添加到 Codex 后，就能在新对话中给 WorkBuddy 分派任务。':'服务端口已更改，请更新 Codex 中保存的地址。'}}此操作对当前用户的所有 Codex 项目生效。</p>
        <button type="button" class="primary" :disabled="bridge.codexBusy || bridge.busy" @click="bridge.checkCodex(port,true)">
          {{bridge.codex==='missing'?'配置 Codex':'更新地址'}}
        </button>
      </div>
    </template>
    <template v-else>
      <strong>支持 MCP 的 AI</strong>
      <p>在该 AI 的 MCP 设置中添加服务，选择 Streamable HTTP，填入下方地址。</p>
      <div class="field">
        <input aria-label="MCP 服务地址" readonly :value="url" @focus="($event.target as HTMLInputElement).select()">
        <button type="button" @click="copy(url)">{{copied===url?'已复制':'复制地址'}}</button>
      </div>
      <strong>能使用本机终端的 AI</strong>
      <p>也可以直接点击已连接会话右侧的「AI 接入」，把复制的提示词发给 AI，再告诉它任务目标。</p>
    </template>

    <div v-if="!codex || bridge.codex==='registered'" class="next" role="status">
      <template v-if="!running">
        <strong>本机服务已停止</strong>
        <p>启动服务后，才能让{{codex?' Codex ':' AI '}}向 WorkBuddy 派发任务。</p>
        <button type="button" class="primary" :disabled="!bridge.status || bridge.busy || (codex && bridge.codexBusy)" @click="$emit('start')">
          {{bridge.busy?'正在启动…':'启动服务'}}
        </button>
      </template>
      <template v-else-if="!connected && !allow">
        <strong>服务已启动，尚未连接助手</strong>
        <p>{{total?'在会话列表中，点击目标会话右侧的「连接」。':'添加 WorkBuddy Code IDE 中已有的会话，再点击「连接」。'}}</p>
        <button type="button" class="primary" @click="$emit('sessions')">{{total?'去选择会话':'添加会话'}}</button>
      </template>
      <template v-else>
        <strong>{{connected?`服务已启动，已连接 ${connected} 个 WorkBuddy 会话`:'服务已启动，AI 可以新建助手'}}</strong>
        <p v-if="!connected">暂无已连接的会话。可以让{{codex?' Codex ':' AI '}}通过 AgentBridge 新建一个 WorkBuddy 助手。</p>
        <template v-else-if="codex">
          <p>在 Codex 中新开对话，试着发送这句话。</p>
          <div class="field"><span>{{example}}</span>
            <button type="button" @click="copy(example)">{{copied===example?'已复制':'复制示例'}}</button>
          </div>
        </template>
        <p v-else>接入后，告诉 AI 要使用的会话名称和任务目标。</p>
      </template>
    </div>
    <p v-if="bridge.error" role="alert">{{bridge.error}}</p>

    <div v-if="codex" class="setting">
      <label><input type="checkbox" role="switch" :checked="bridge.autoRegister"
        @change="bridge.setAutoRegister(($event.target as HTMLInputElement).checked)">
        自动更新 Codex 接入地址</label>
      <p>启动服务时，为当前用户的所有 Codex 项目添加或更新地址。</p>
    </div>
    <div class="setting">
      <label><input type="checkbox" role="switch" :checked="allow" :disabled="!running || busy"
        @change="creation(($event.target as HTMLInputElement).checked)">
        允许 AI 新建 WorkBuddy 助手</label>
      <p v-if="!running">启动服务后可开启。默认只能向已连接的会话派发任务。</p>
      <p v-else-if="allow">新助手会按控制端指定的项目打开 WBC，并自动报告工作目录。首次打开时请检查 WBC 的信任提示。停止服务后权限关闭，会话保留。</p>
      <p v-else>关闭时，AI 只能使用已连接的会话。停止服务后此开关会重置。</p>
      <p class="scope">本机所有程序都能使用这项权限，请仅在可信环境中开启。</p>
      <p v-if="permissionError" role="alert">{{permissionError}}</p>
    </div>
    <details v-if="codex && bridge.codex!=='conflict'">
      <summary>手动配置 Codex（MCP）</summary>
      <p>在终端运行以下命令。已配置时无需重复执行。</p>
      <div class="field"><code>{{command}}</code>
        <button type="button" @click="copy(command)">{{copied===command?'已复制':'复制命令'}}</button>
      </div>
    </details>
    <p v-if="copyError" role="alert">{{copyError}}</p>
  </div>
</template>

<style scoped>
.mcp{font-size:13px;line-height:1.55}
.mcp strong,.mcp label{font-size:14px;font-weight:600}
.mcp p{margin:5px 0 0;line-height:1.6}
.row,.field{display:flex;align-items:center;gap:8px}
.row .plain{padding:4px 6px;color:var(--teal)}
.next{background:#f0f8f7;padding:14px;border-radius:9px;margin:10px 0 0}
.next strong{color:#115f59}
.next .primary{margin-top:10px;padding:6px 12px}
.field{padding:7px 8px 7px 10px;border-radius:7px;background:#f1f6f8;margin:8px 0 16px}
.next .field{background:white;margin-bottom:0}
.field input,.field code{flex:1;border:none;padding:0;background:none;font:13px/1.5 Consolas,monospace;overflow-wrap:anywhere}
.field button{flex:none;padding:5px 8px;color:var(--teal)}
.setting,.mcp details{margin-top:16px;border-top:1px solid var(--line);padding-top:15px}
.mcp label{display:flex;align-items:center;justify-content:space-between;flex-direction:row-reverse;cursor:pointer}
.setting input{appearance:none;cursor:pointer;flex:none;width:34px;height:20px;margin:0;padding:3px;border:none;border-radius:12px;background:#91a2af}
.setting input::before{content:"";display:block;width:14px;height:14px;border-radius:50%;background:white}
.setting input:checked{background:var(--teal)}
.setting input:checked::before{transform:translateX(14px)}
.setting input:disabled{opacity:.5;cursor:default}
.setting .scope{color:#805421;font-size:12px}
.mcp summary{color:var(--teal);cursor:pointer}
.mcp details .field{margin-bottom:0}
@media(forced-colors:active){.setting input{appearance:auto}.setting input::before{content:none}}
@media(max-height:570px){
  .setting,.mcp details{margin-top:10px;padding-top:9px}
  .next{margin-top:6px;padding:10px}
}
</style>
