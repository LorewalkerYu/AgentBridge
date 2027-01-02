<script setup lang="ts">
import { computed, nextTick, ref, shallowRef, watch, onMounted, onUnmounted } from 'vue'
import { invoke } from '@tauri-apps/api/core'
import { workspace, labels, type Message, type Session } from './workspace'
import { copyAccessPrompt } from './access'
import { canDispatch, directoryLabels, sourceLabels, type SessionSource } from './bindings'
import ModelSettings from './ModelSettings.vue'
import TaskNotice from './TaskNotice.vue'
import Chat from './Chat.vue'
import CloseChoice from './CloseChoice.vue'
import McpPanel from './McpPanel.vue'
import './board.css'

const {bridge,bindings,active,sessions,port,toggle,action,error,state,tray}=workspace()
const search=ref(''), scope=ref(''), kind=ref(''), selected=ref('')
const current=computed(()=>sessions.value.find(s=>s.id===selected.value))
const shown=computed(()=>sessions.value.filter(s=>[s.alias,s.id,sourceLabels[s.source],s.cwd,s.reportedCwd].join(' ').toLowerCase().includes(search.value.trim().toLowerCase())))
const directoryInput=ref('')
const directoryName=(s:Session)=>s.cwd || s.reportedCwd || ''
const directoryTip=(s:Session)=>[s.cwd?'指定目录 '+s.cwd:'未指定工作目录',s.reportedCwd?'助手报告 '+s.reportedCwd:'','点击查看配置'].filter(Boolean).join('\n')
async function verify(s:Session){
  warning.value=''
  if(!await action(s,'verify_directory')) warning.value=error.value
}
const sourceInput=ref<SessionSource>('unknown')
const connected=computed(()=>sessions.value.filter(s=>s.connected).length)
const drafts=ref<Record<string,string>>(Object.create(null))
const chat=ref(false)
const tab=ref('general'), selection=ref<string[]>([]), original=ref<string[]>([])
const now=ref(Date.now())
let ticker:number
onMounted(()=>{ticker=window.setInterval(()=>now.value=Date.now(),1000)})
onUnmounted(()=>window.clearInterval(ticker))
const elapsed=(m:Message)=>Math.max(0,Math.floor((now.value-(m.lastActivity??m.sent))/1000))
const stale=(s:Session)=>s.running?.status==='running' && elapsed(s.running)>=60
const needsModel=(s:Session)=>!!s.models && !s.models.available.includes(s.models.allowed[0])
const pending=computed(()=>sessions.value.filter(s=>s.running?.status==='pending_approval'))
const attention=computed(()=>[...pending.value,...sessions.value.filter(stale)])
const statusText=(m:Message)=>m.problem==='timeout'?'超时 · 结果未知':m.problem==='model_selection_failed'?'模型未确认，未发送':m.problem==='model_unavailable'?'模型不可用，未发送':labels[m.status]
const activity=(s:Session)=>s.models?.change?'切换模型':s.running?(stale(s)?'暂无进度':labels[s.running.status]):needsModel(s)?'待选模型':s.paused?'已暂停':s.connected?'空闲':'—'
const messages=computed(()=>current.value?.messages.map(m=>({...m,status:statusText(m)})) || [])
const clock=(time:number)=>new Date(time).toTimeString().slice(0,8)
const records=computed(()=> (state.value?.sessions || []).flatMap(s=>s.messages.flatMap(m=>[
  {id:m.id,session:s.id,alias:s.alias,time:m.sent,kind:'in',source:m.directoryCheck?'核对 →':m.manual?'手动 →':'API →',text:m.directoryCheck?'查询助手当前工作目录':m.text,status:statusText(m)},
  ...(m.reply!==null?[{id:m.id+'-out',session:s.id,alias:s.alias,time:m.ended??m.sent,kind:'out',source:'← 回复',text:m.reply,status:m.manual?'已返回':m.ack?'已确认':'待确认'}]:[])
])).sort((a,b)=>b.time-a.time))
// Clearing a row must never acknowledge a result or remove the underlying task.
// Requests and replies have distinct IDs so a later reply is still visible.
const cleared=shallowRef(new Set<string>())
const history=computed(()=>records.value.filter(row=>!cleared.value.has(row.id)))
const frozen=shallowRef<typeof history.value>()
const traffic=computed(()=>(frozen.value??history.value).filter(r=>(!scope.value||scope.value===r.session)&&(!kind.value||kind.value===r.kind)))
const toClear=shallowRef(new Set<string>())
function confirmClear(){
  toClear.value=new Set(traffic.value.map(row=>row.id))
  open('清空通信历史')
}
function clearHistory(){
  const ids=toClear.value
  if(frozen.value) frozen.value=frozen.value.filter(row=>!ids.has(row.id))
  cleared.value=new Set(records.value.filter(row=>ids.has(row.id)||cleared.value.has(row.id)).map(row=>row.id))
  toast(`已清空 ${ids.size} 条通信记录`)
}
watch(active,()=>{
  frozen.value=undefined
  cleared.value=new Set()
})
const modal=ref<HTMLDialogElement>(), panel=ref(''), input=ref(''), warning=ref(''), notice=ref('')
const controller = computed(() => panel.value==='接入管理')
const accessPage = ref<'manual'|'server'>('manual')
function manage(page:typeof accessPage.value) {
  accessPage.value=page
  open('接入管理')
}
const sessionList = ref<HTMLElement>()
function chooseSession() {
  if (!sessions.value.length) return open('添加会话')
  search.value = ''
  modal.value?.close()
  nextTick(() => sessionList.value?.querySelector<HTMLButtonElement>('[data-connect]:enabled')?.focus())
}
let timer:number
function toast(text:string){notice.value=text;clearTimeout(timer);timer=window.setTimeout(()=>notice.value='',2800)}
function open(name:string,s?:Session){
  selected.value=s?.id??'';panel.value=name;warning.value=''
  tab.value=s && needsModel(s)?'models':'general'
  const allowed=s?.models?.allowed??[]
  const visible=allowed.filter(id=>s?.models?.available.includes(id))
  selection.value=visible.length && visible[0]===allowed[0]?visible:['',...visible]
  original.value=[...selection.value]
  sourceInput.value=s?.source??'unknown'
  directoryInput.value=s?.cwd??''
  input.value=name==='端口设置'?String(port.value):s?.alias??''
  nextTick(()=>modal.value?.showModal())
}
function clearClosedPanel() {
  // A queued close event may arrive after this dialog has already reopened.
  if (modal.value?.open) return
  toClear.value=new Set()
  warning.value=''
  panel.value=''
}
function showChat(s:Session){selected.value=s.id;chat.value=true}
async function send(){
  const s=current.value
  if(!s || !s.connected || s.busy || needsModel(s) || !canDispatch(s.cwd,s.cwdStatus)) return
  const text=drafts.value[s.id]
  if(text?.trim() && await action(s,'send',text) && drafts.value[s.id]===text) drafts.value[s.id]=''
}
async function copy(s:Session){
  notice.value=''
  const problem = await copyAccessPrompt(
    bridge.busy ? undefined : bridge.status?.port,
    s,
    prompt => navigator.clipboard.writeText(prompt),
  )
  if (problem) {
    open('AI 接入',s)
    warning.value=problem
    return
  }
  toast(`已复制「${s.alias}」的提示词，可直接粘贴给 AI`)
}
async function save(){
  if(controller.value || (panel.value==='端口设置' && bridge.writing)) return
  const name=panel.value,s=current.value,value=String(input.value).trim()
  const exists=(t:string)=>bindings.value.some(b=>b.id!==s?.id && (b.id===t||b.alias===t))
  warning.value=''
  let cwd=s?.cwd
  if(name==='添加会话'||(name==='会话配置' && s && !s.connected && !s.retry)){
    const path=directoryInput.value.trim()
    if(path!==cwd){
      try { cwd=path?await invoke<string>('normalize_directory',{cwd:path}):undefined }
      catch(e){return warning.value=String(e)}
      if(panel.value!==name || current.value?.id!==s?.id) return
    }
  }
  if(name==='添加会话'){
    if(!value||new TextEncoder().encode(value).length>128||/[\x00-\x1f]/.test(value))return warning.value='请输入有效会话 ID'
    if(exists(value))return warning.value='该 ID 已添加或与已有别名冲突'
    const base=`会话 ${value.slice(-8)}`;let alias=base
    for(let i=2;exists(alias);i++)alias=`${base} (${i})`
    bindings.value.push({id:value,alias,source:'manual',cwd});search.value=''
  }else if(name==='会话配置' && s){
    if(!value||exists(value)){
      tab.value='general'
      return warning.value='请填写不与其他会话重复的别名'
    }
    const chosen=[...selection.value]
    const changed=JSON.stringify(chosen)!==JSON.stringify(original.value) || (tab.value==='models' && !!s.models?.mcpDefault)
    if(changed && !selection.value[0]){
      tab.value='models'
      return warning.value='请勾选模型并选择默认模型'
    }
    if(value!==s.alias && active.value && !await action(s,'rename',value))return warning.value=error.value
    const b=bindings.value.find(b=>b.id===s.id)
    if(b){
      b.alias=value
      if(changed) {
        if(!await action(s,'models',JSON.stringify(chosen)))return warning.value=error.value
        b.allowedModels=chosen
        toast(s.cwd && s.cwdStatus==='specified'?'已保存模型，请在常规设置中核对目录':'已保存此会话的可用模型')
      }
      if(!s.connected && !s.retry) b.cwd=cwd
      if (b.source==='unknown' && !s.connected && !s.retry) b.source=sourceInput.value
    }
  }else if(name==='移除会话' && s){
    bindings.value=bindings.value.filter(b=>b.id!==s.id);delete drafts.value[s.id];if(scope.value===s.id)scope.value=''
  }else if(name==='端口设置' && !active.value){
    const n=Number(value);if(!Number.isInteger(n)||n<1||n>65535)return warning.value='端口范围为 1 – 65535'
    try { localStorage.setItem('port',String(n));port.value=n } catch {return warning.value='端口保存失败'}
    return manage('server')
  }else if(name==='停止服务')await toggle()
  else if(name==='清空通信历史')clearHistory()
  else if(name==='断开连接' && s)await action(s,'disconnect')
  else if(name==='清空排队' && s)await action(s,'clear')
  if(panel.value===name && (current.value?.id===s?.id || name==='移除会话')) modal.value?.close()
}
</script>

<template>
<header class="bar"><svg width="33" height="33" viewBox="0 0 32 32"><rect width="32" height="32" rx="9" fill="#165d5b"/><path d="M5 23H27M7 23Q16 -6 25 23M13 12V23M19 12V23" fill="none" stroke="#9ef4d4" stroke-width="2"/></svg><b>AgentBridge</b>
  <span class="grow"></span><span class="pill" :class="{on:active}"><i/>{{active?'服务运行中':'服务已停止'}}</span>
  <button :disabled="bridge.busy || bridge.writing || !bridge.status" :class="{primary:!active}" @click="active?open('停止服务'):toggle()">{{active?'停止服务':'启动服务'}}</button>
  <button class="plain" @click="manage('server')">接入管理</button>
</header>
<aside aria-label="AI 角色">
  <h2>接入管理 <small>分派任务</small></h2>
  <button class="controller" aria-haspopup="dialog" @click="manage('manual')">
    <svg aria-hidden="true" width="26" height="26" viewBox="0 0 26 26" fill="none">
      <rect width="26" height="26" rx="7" fill="#506380"/>
      <path d="M9 9h11v12H9zM16 7V5H6v12h1m5-4h5m-5 4h3" stroke="white" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"/>
    </svg>
    <span>手动接入<small>复制 AI 提示词</small></span>
  </button>
  <button class="controller" aria-haspopup="dialog" @click="manage('server')">
    <svg aria-hidden="true" width="26" height="26" viewBox="0 0 26 26" fill="none">
      <rect width="26" height="26" rx="7" fill="#166e78"/>
      <path d="M5.5 6h15v5.5h-15zM5.5 14.5h15V20h-15zM9 9h1M9 17h1" stroke="white" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"/>
    </svg>
    <span>MCP 服务器<small :class="{live:active}">{{!bridge.status?'检测中':active?'运行中':'已停止'}} · {{bridge.status?.port ?? port}}</small></span>
  </button>
  <h2>执行端 <small>处理任务</small></h2>
  <div role="group" aria-labelledby="wbc-name">
    <div class="source">
      <svg aria-hidden="true" width="26" height="26" viewBox="0 0 26 26" fill="none">
        <rect width="26" height="26" rx="7" fill="currentColor"/>
        <g stroke="white" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round">
          <rect x="4.5" y="5.5" width="17" height="12.5" rx="2"/>
          <path d="M11 9.5 8.5 12l2.5 2.5m4-5 2.5 2.5-2.5 2.5M13 18v2.5M10 21h6"/>
        </g>
      </svg>
      <span><span id="wbc-name">WorkBuddy Code IDE</span><small>{{connected}} 个会话已连接</small></span>
    </div>
    <button class="plain source-guide" aria-haspopup="dialog" @click="open('操作指引')">
      <svg aria-hidden="true" width="16" height="16" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.3" stroke-linejoin="round">
        <path d="M8 4Q5 2 1.5 3v9Q5 11 8 13q3-2 6.5-1V3Q11 2 8 4v9"/>
      </svg>
      操作指引
    </button>
  </div>
</aside>
<main>
  <div v-if="error||bridge.error" role="alert">{{error||bridge.error}} <button class="plain" @click="error='';bridge.error=''">关闭</button></div>
  <div class="attention" v-if="attention.length" aria-label="需要关注的会话">
    <button v-for="s in attention" :key="s.id" @click="open('消息队列',s)">
      <strong>{{stale(s)?'暂无进度':'等待审批'}} · {{elapsed(s.running!)}} 秒</strong>
      <span class="grow clip">{{s.alias}}　{{stale(s)?'请检查 WBC 窗口是否有弹窗':s.running?.approval?.request.title||'WBC 请求使用工具'}}</span>
      <span>查看详情 ›</span>
    </button>
  </div>
  <section>
    <div class="tools"><h2>会话连接</h2><span class="pill">{{connected}} / {{sessions.length}} 已连接</span><span class="grow"/><input type="search" v-model="search" placeholder="搜索会话 / 目录"><button class="primary" @click="open('添加会话')">＋ 添加会话</button></div>
    <div v-if="sessions.length && !active && bridge.status" class="service-hint" role="status">
      <span id="connection-hint">{{bridge.busy ? '正在启动服务…' : '服务未启动。请先启动服务，再点击会话右侧的「连接」。'}}</span>
      <button v-if="!bridge.busy" :disabled="bridge.writing" @click="toggle()">启动服务</button>
    </div>
    <div ref="sessionList" class="scroll"><div class="grid link heading"><span>名称 / 会话 ID</span><span class="origin-heading">会话来源</span><span>工作目录</span><span>连接状态</span><span class="activity">当前活动</span><span>排队</span><span>操作</span></div>
      <div v-for="s in shown" :key="s.id" class="grid link item" tabindex="0" @click="showChat(s)" @keydown.enter.self="showChat(s)">
        <div class="identity"><b :title="s.alias">{{s.alias}}</b><small :title="s.id">{{s.id}}</small><small class="compact">{{sourceLabels[s.source]}}</small></div>
        <span class="origin" :class="s.source" :title="s.source==='unknown'?'旧版未记录来源，断开后可在配置中补录':sourceLabels[s.source]">{{sourceLabels[s.source]}}</span>
        <button class="directory plain" :class="s.cwdStatus" :title="directoryTip(s)" @click.stop="open('会话配置',s)">
          <span v-if="directoryName(s)" class="clip"><bdi>{{directoryName(s)}}</bdi></span>
          <small>{{directoryLabels[s.cwdStatus]}}</small>
        </button>
        <span :class="{live:s.connected}"><i/>{{s.retry?`重连 ${s.retry}/3`:s.busy?'处理中':s.connected?'已连接':'未连接'}}<small class="compact" :class="{attentionText:s.running?.approval||stale(s)||needsModel(s)}">{{s.connected?activity(s):''}}</small></span>
        <span class="activity" :class="{attentionText:s.running?.approval||stale(s)||needsModel(s)}">{{activity(s)}}</span>
        <span><button v-if="s.running || s.queued.length || s.paused" class="soft" @click.stop="open('消息队列',s)">{{s.queued.length||(s.paused?'暂停':'管理')}}</button><template v-else>—</template></span>
        <div class="actions" @click.stop><button class="soft" title="复制给其他 AI 的会话提示词" @click="copy(s)">AI 接入</button><button class="plain" :disabled="s.busy" @click="open('会话配置',s)">配置</button><button :data-connect="!s.connected && !s.retry ? '' : undefined" :disabled="!active||s.busy||bridge.busy" :aria-describedby="!active && bridge.status ? 'connection-hint' : undefined" :title="!active && bridge.status ? '请先启动服务' : undefined" @click="s.connected||s.retry?open('断开连接',s):action(s,'connect')">{{s.connected||s.retry?'断开':'连接'}}</button></div>
      </div>
      <div class="blank" v-if="!sessions.length">
        <strong>点击「添加会话」，粘贴 WorkBuddy Code IDE 中已有的会话 ID</strong>
        使用 IDE 自带的 ACP 接口，无需另装 npm CLI。
      </div>
      <div class="blank" v-else-if="!shown.length">没有匹配的会话</div>
    </div>
  </section>
  <section>
    <div class="tools"><h2>通信历史</h2><span class="pill" :class="{on:active&&!frozen}">{{frozen?'已暂停':active?'实时':'离线'}}</span><span class="grow"/>
      <select aria-label="会话筛选" v-model="scope"><option value="">全部会话</option><option v-for="s in sessions" :key="s.id" :value="s.id">{{s.alias}}</option></select>
      <select aria-label="方向筛选" v-model="kind"><option value="">全部方向</option><option value="in">请求 →</option><option value="out">← 回复</option></select>
      <button :disabled="!active" @click="frozen=frozen?undefined:history">{{frozen?'恢复滚动':'暂停滚动'}}</button>
      <button :disabled="!traffic.length" title="清空当前筛选范围内的通信记录" @click="confirmClear">清空历史</button>
    </div>
    <div class="scroll"><div class="grid traffic heading"><span>时间</span><span>会话</span><span>方向</span><span>消息内容</span><span>状态</span></div>
      <div v-for="r in traffic" :key="r.id" class="grid traffic"><time>{{clock(r.time)}}</time><span class="clip" :title="r.alias">{{r.alias}}</span><span :class="{live:r.kind==='out'}">{{r.source}}</span><span class="body">{{r.text}}</span><span>{{r.status}}</span></div>
      <div class="blank" v-if="!traffic.length">{{frozen?'已暂停滚动，点击「恢复滚动」查看最新记录':history.length?'暂无匹配的通信记录':'暂无通信记录'}}</div>
    </div>
  </section>
</main>
<footer class="foot"><span>{{active?'本机服务 · 仅限可信环境':'服务已停止 · 可先添加会话'}}</span><span>消息仅保留在内存中</span><span class="grow"/><CloseChoice v-if="tray" :running="active" :connected="connected" />{{history.length}} 条记录　 v{{bridge.status?.version||'0.2.0'}}</footer>
<div v-if="notice" class="toast" role="status">{{notice}}</div>
<Chat v-if="chat && current" :title="current.alias" :messages="messages" :draft="drafts[selected]||''" :connected="current.connected" :blocked="current.models?.change?'正在切换模型，请稍候':needsModel(current)?'请先在会话配置中选择默认模型':canDispatch(current.cwd,current.cwdStatus)?'':'工作目录'+directoryLabels[current.cwdStatus]+'，请在配置中查看'" @update:draft="drafts[selected]=$event" @close="chat=false" @send="send">
  <TaskNotice v-if="current.running" :key="current.running.id" :message="current.running" :seconds="elapsed(current.running)">
    <button type="button" :disabled="current.busy" @click="action(current,'cancel',current.running.id)">请求取消</button>
  </TaskNotice>
</Chat>
<dialog ref="modal" class="panel" :class="{ 'access-panel':controller, 'config-panel':panel==='会话配置', 'control-panel': controller || panel==='会话配置' || panel==='消息队列' }" aria-labelledby="panel-title" @close="clearClosedPanel">
  <form @submit.prevent="save">
    <div class="tools"><h2 id="panel-title">{{panel==='操作指引'?'WorkBuddy Code IDE 操作指引':panel}}</h2><span class="grow"/><button type="button" class="plain" aria-label="关闭" @click="modal?.close()">✕</button></div>
    <template v-if="panel==='添加会话'">
      <label>WorkBuddy Code IDE 会话 ID<input autofocus v-model="input" placeholder="粘贴 IDE 中已有的会话 ID" maxlength="128" required></label>
      <label class="project-input">工作目录（选填）<input v-model="directoryInput" placeholder="例如 D:\Project\MyApp"></label>
      <p>填写该会话所属的项目文件夹。连接时会打开对应的 WBC 窗口，并向助手发送一条只读消息核对路径。留空则使用最近的 WBC 窗口。</p>
      <p>添加后{{active?'':'先启动服务，再'}}点击会话右侧的「连接」。首次打开项目时，请在 WBC 中检查工作区信任提示。</p>
    </template>
    <template v-else-if="panel==='会话配置' && current">
      <div class="tabs">
        <button type="button" :class="tab==='general'?'soft':'plain'" @click="tab='general'">常规</button>
        <button type="button" :class="tab==='models'?'soft':'plain'" @click="tab='models'">可用模型{{current.models?' · '+selection.filter(Boolean).length:''}}</button>
        <span class="clip grow" :title="current.alias">{{current.alias}}</span>
      </div>
      <ModelSettings v-if="tab==='models'" v-model="selection" :catalog="current.models" />
      <template v-else>
      <p class="session-id">{{current.id}}</p>
      <label>本地别名<input v-model="input" maxlength="64" required></label>
      <label class="project-input">工作目录（选填）<input v-model="directoryInput" :readonly="current.connected || !!current.retry" placeholder="留空使用最近的 WBC 窗口"></label>
      <div class="project-info">
        <template v-if="current.connected">
          <div class="directory-state" :class="current.cwdStatus"><strong>{{directoryLabels[current.cwdStatus]}}</strong>
            <button type="button" :disabled="needsModel(current) || !!current.running || current.busy || current.paused || current.cwdStatus==='checking'" @click="verify(current)">核对目录</button>
          </div>
          <p v-if="current.reportedCwd">助手报告　{{current.reportedCwd}}</p>
          <p v-if="current.cwdStatus==='mismatch' || current.cwdStatus==='unconfirmed'" role="alert">{{current.cwdStatus==='mismatch'?'报告路径与指定目录不同。':'未取得有效的目录查询结果。'}}{{current.cwd?'已暂停派发。':''}}请检查 WBC 窗口后重新核对。</p>
          <p>核对会让助手只读查询当前路径。断开后可修改指定目录。</p>
        </template>
        <p v-else>填写项目绝对路径后，连接时会让助手只读核对工作目录。留空使用最近的 WBC 窗口，不自动核对。</p>
      </div>
      <template v-if="current.source==='unknown'">
        <label>补录会话来源<select v-model="sourceInput" :disabled="current.connected || !!current.retry">
          <option value="unknown">未记录</option><option value="manual">手动添加</option><option value="mcp">MCP 新建</option>
        </select></label>
        <p>旧版未记录来源。断开后可补录一次，不确定时请保留「未记录」。</p>
      </template>
      <p v-else>会话来源　{{sourceLabels[current.source]}}</p>
      <button type="button" :disabled="current.connected || !!current.retry" @click="panel='移除会话'">移除会话</button>
      <button type="button" :disabled="!current.connected" @click="panel='消息队列'">消息队列</button>
      </template>
    </template>
    <template v-else-if="panel==='消息队列' && current"><p>{{current.alias}} · {{current.queued.length}} 条待发送</p>
      <div v-if="current.running" class="queue-task">
        <TaskNotice :key="current.running.id" :message="current.running" :seconds="elapsed(current.running)" />
        <p class="task-text">{{labels[current.running.status]}} · {{current.running.model}} · {{current.running.directoryCheck?'核对工作目录':current.running.text}}</p>
        <button type="button" :disabled="current.busy||current.running.status==='cancelling'" @click="action(current,'cancel',current.running.id)">请求取消</button></div>
      <button type="button" :disabled="current.busy" @click="action(current,current.paused?'resume':'pause')">{{current.paused?'恢复队列':'暂停队列'}}</button> <button type="button" :disabled="!current.queued.length" @click="panel='清空排队'">清空排队</button>
      <p class="queue" v-for="m in current.queued" :key="m.id"><span class="grow">{{m.text}}</span><button type="button" @click="action(current,'remove',m.id)">移除</button></p>
    </template>
    <template v-else-if="panel==='端口设置'"><label>本机端口 · 127.0.0.1<input type="number" min="1" max="65535" required v-model="input" :disabled="active"></label><p>停止服务后可修改端口。本机程序无需凭据即可访问消息接口，请仅在可信环境中使用。</p>
    </template>
    <McpPanel v-else-if="controller" v-model:page="accessPage" :port="bridge.status?.port ?? port"
      :sessions="sessions" @start="toggle" @stop="open('停止服务')" @settings="open('端口设置')" @sessions="chooseSession" />
    <p v-else-if="panel==='AI 接入'">未复制「{{current?.alias}}」的 AI 提示词。</p>
    <div v-else-if="panel==='操作指引'" class="guide">
      <h3>连接前准备</h3>
      <p>安装并登录支持 ACP 的 WorkBuddy Code IDE。AgentBridge 使用 IDE 自带的 <code>buddycn.cmd --acp</code>，无需另装 npm CLI。当前版本不直接连接 VS 插件或 npm CLI 会话。</p>
      <h3>连接已有会话</h3>
      <ol>
        <li>在 IDE 中确认可以打开目标会话，复制会话 ID。</li>
        <li>点击「添加会话」，粘贴 ID，建议填写项目根目录。首次打开时请在 WBC 中核对工作区信任提示。</li>
        <li>指定目录后，连接和重连会自动请求助手报告当前路径。核对一致后才能派发任务。点击工作目录可查看助手报告或重新核对。</li>
        <li>启动服务，点击会话右侧的「连接」。这一步可能打开 IDE 窗口。看到「已连接」后，单击会话行即可对话。</li>
      </ol>
      <h3>通信与审批</h3>
      <p>在「MCP 服务器 → 快速接入」中配置 Codex 或 Antigravity，再到新对话里指定会话和任务。也可点会话行的「AI 接入」，把提示词发给能运行本机终端的 AI。</p>
      <p>打开会话的「配置 → 可用模型」限制控制端的选择范围。默认允许两个 Hy4.1 Flash 模型，其中带 -paid 的可能产生费用。</p>
      <p>收到审批请求后，点击顶部「等待审批」查看详情，由你选择，接入的 AI 回传决定。超过 60 秒没有进度时，请检查 WBC 窗口。点击排队栏可管理或取消消息。</p>
      <p>关闭对话不影响通信，暂停滚动不影响排队。若请求超时，请先在 IDE 中核对执行结果，再重连。</p>
    </div>
    <p v-else-if="panel==='停止服务'">将断开 {{connected}} 个连接并清空全部内存记录，包含未确认的回复。HTTP 和 MCP 将同时停止，保留会话和客户端配置。停止通信不代表 WBC 已停止操作。</p>
    <p v-else-if="panel==='断开连接'">将停止当前会话的通信，待发消息不再投递。断开不代表 WBC 已停止操作。</p>
    <p v-else-if="panel==='移除会话'">仅删除本地绑定，不删除 WBC 会话。已有通信记录保留至服务停止。</p>
    <p v-else-if="panel==='清空排队'">仅移除待发送消息，不中断当前通信。</p>
    <template v-else-if="panel==='清空通信历史'">
      <p>清空{{scope||kind?'当前筛选范围内':'列表中'}}的 <b>{{toClear.size}}</b> 条记录？{{frozen?'暂停后收到的新记录会保留。':''}}</p>
      <p>仅清空通信历史列表。会话对话、排队任务和未取回的回复都会保留，新消息仍会显示。</p>
    </template>
    <p role="alert" v-if="warning">{{warning}}</p>
    <div v-if="panel==='清空通信历史'" class="end">
      <button type="button" @click="modal?.close()">取消</button>
      <button type="submit" class="primary">确认清空</button>
    </div>
    <div v-else-if="!controller" class="end"><button type="button" @click="modal?.close()">关闭</button><button v-if="!['操作指引','消息队列','AI 接入'].includes(panel)" class="primary" :disabled="bridge.busy||(panel==='端口设置'&&bridge.writing)||current?.busy||(panel==='会话配置'&&tab==='models'&&!!current?.connected&&!selection[0])">{{panel==='添加会话'?'添加':panel.endsWith('配置')||panel.endsWith('设置')?'保存':'确认'}}</button></div>
  </form>
</dialog>
</template>
