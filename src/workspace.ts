import { computed, onMounted, onUnmounted, ref, shallowRef, watch } from 'vue'
import { invoke, isTauri } from '@tauri-apps/api/core'
import { useBridge } from './bridge'
import { bindingOf, type Binding, type DirectoryStatus } from './bindings'

export const labels = { queued:'排队中', running:'回复中', completed:'已完成', failed:'通信失败', cancelled:'已取消', cancelling:'取消中', pending_approval:'等待审批' }
export interface Message {
  lastActivity?:number; model?:string
  approval?:{id:string;request:{title?:string;rawInput?:{command?:string}};options:{optionId:string;name?:string}[]}
  id:string; text:string; reply:string|null; status:keyof typeof labels
  problem?:string; manual:boolean; directoryCheck?:boolean; ack:boolean; sent:number; ended:number|null
}
export interface Catalog {available:string[]; allowed:string[]; current?:string; mcpDefault?:string|null; change?:{model:string}}
interface Live extends Binding {
  models?:Catalog
  retry:number; connected:boolean; paused:boolean; messages:Message[]
  cwdStatus:DirectoryStatus; reportedCwd?:string; verificationId?:string
}
interface Snapshot { revision:number; sessions:Live[] }
export interface Session extends Live { busy:boolean; running?:Message; queued:Message[] }

export function workspace() {
  const bridge = useBridge()
  const tray = ref(false)
  const port = ref(Number(localStorage.getItem('port')) || 12821)
  const bindings = ref<Binding[]>([])
  const error = ref('')
  try { bindings.value = JSON.parse(localStorage.getItem('bindings') || '[]').map(bindingOf) }
  catch { error.value = '无法读取本地会话配置' }
  // Keep the intended project only. A reported path belongs to one live connection.
  watch(bindings, list => {
    try { localStorage.setItem('bindings', JSON.stringify(list.map(bindingOf))) }
    catch { error.value = '本地配置保存失败' }
  }, {deep:true})
  const active = computed(()=>bridge.status?.port != null)
  watch(() => bridge.status && (bridge.status.port ?? port.value), current => {
    if (current) void bridge.refreshClients(current)
  })
  const state = shallowRef<Snapshot>()
  const busy = ref(new Set<string>())
  const sessions = computed<Session[]>(()=> bindings.value.map(b=>{
    const live = state.value?.sessions.find(s=>s.id===b.id)
    const messages = live?.messages || []
    return {...b, models:live?.connected ? live.models : undefined, messages,retry:live?.retry??0, connected:!!live?.connected, paused:!!live?.paused, busy:busy.value.has(b.id)||!!live?.models?.change,
      cwdStatus:live?.connected ? live.cwdStatus ?? 'unknown' : b.cwd ? 'specified' : 'unknown',
      reportedCwd:live?.connected ? live.reportedCwd : undefined,
      verificationId:live?.verificationId,
      running:messages.find(m=>['running','pending_approval','cancelling'].includes(m.status)),queued:messages.filter(m=>m.status==='queued')}
  }))
  let refreshing = false, timer:number, epoch=0
  async function refresh() {
    if (refreshing || !active.value) return
    refreshing=true
    const generation=epoch
    try {
      const next = await invoke<Snapshot|null>('snapshot',{revision:state.value?.revision ?? null})
      if (!next || generation!==epoch) return
      state.value=next
      for (const s of next.sessions) {
        if (s.connected && !bindings.value.some(b=>b.id===s.id)) bindings.value.push(bindingOf(s))
        for (const m of s.messages) {
          if (m.manual && !m.ack && m.status==='completed') await invoke('confirm_reply',{mid:m.id})
        }
      }
    } catch(e) { if (generation===epoch) error.value=String(e) }
    finally { refreshing=false }
  }
  onMounted(async()=>{
    timer=window.setInterval(refresh,750)
    if (isTauri()) tray.value=await invoke<boolean>('tray_available').catch(()=>false)
    await bridge.sync()
    if (bridge.status?.port) port.value=bridge.status.port
    await refresh()
  })
  onUnmounted(()=>window.clearInterval(timer))
  async function toggle() {
    error.value=''
    await bridge.sync(active.value ? null : port.value)
    if (!active.value) {epoch++; state.value=undefined}
    else await refresh()
  }
  async function action(s:Session, action:string, value?:string) {
    if (busy.value.has(s.id)) return false
    busy.value.add(s.id); error.value=''
    try {
      if(action==='connect') await invoke('connect_session',{id:s.id,alias:s.alias,source:s.source,cwd:s.cwd??null,allowedModels:s.allowedModels??null})
      else if(action==='send') await invoke('send_text',{id:s.id,text:value})
      else await invoke('control',{id:s.id,action,value:value??null})
      await refresh()
      return true
    } catch(e) {error.value=String(e);return false}
    finally {busy.value.delete(s.id)}
  }
  return {bridge,bindings,active,sessions,port,toggle,action,error,state,tray}
}
