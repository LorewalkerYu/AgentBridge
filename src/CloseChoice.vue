<script setup lang="ts">
import { Channel, invoke } from '@tauri-apps/api/core'
import { onMounted, ref } from 'vue'

defineProps<{ running: boolean, connected: number }>()
const choices = {
  ask: '每次询问',
  tray: '最小化到托盘',
  quit: '退出程序',
}
type Preference = keyof typeof choices
function preference(): Preference {
  try {
    const value = localStorage.getItem('closeAction')
    if (value === 'tray' || value === 'quit') return value
  } catch { /* With storage disabled the user can still choose each time. */ }
  return 'ask'
}

const current = ref(preference())
const selected = ref<Preference>('ask')
const dialog = ref<HTMLDialogElement>()
const editing = ref(false)
const remember = ref(false)
const busy = ref(false)
const error = ref('')
const ready = ref(false)

function open(settings: boolean) {
  if (busy.value || dialog.value?.open) return
  editing.value = settings
  selected.value = current.value
  remember.value = false
  error.value = ''
  dialog.value?.showModal()
}

function save(value: Preference) {
  try {
    localStorage.setItem('closeAction', value)
    current.value = value
    return true
  } catch {
    error.value = '无法保存关闭方式。可取消勾选「记住我的选择」后再试。'
    return false
  }
}

async function close(action: Exclude<Preference, 'ask'>, persist = false) {
  if (busy.value || (persist && !save(action))) return
  busy.value = true
  try {
    await invoke('close_main', { action })
    dialog.value?.close()
  } catch (e) {
    busy.value = false
    open(false)
    error.value = String(e)
  } finally {
    busy.value = false
  }
}

onMounted(async () => {
  const events = new Channel<null>(() => {
    if (busy.value || dialog.value?.open) return
    if (current.value === 'ask') open(false)
    else void close(current.value)
  })
  try {
    await invoke('watch_close', { events })
    ready.value = true
  } catch {
    ready.value = false
  }
})
</script>

<template>
  <button v-if="ready" class="plain preference" type="button" aria-haspopup="dialog" title="更改主窗口 × 和 Alt + F4 的行为"
    @click="open(true)">关闭方式 · {{choices[current]}} <span aria-hidden="true">⌄</span></button>
  <span v-else>关闭窗口将退出程序</span>
  <dialog ref="dialog" class="panel close-choice" aria-labelledby="close-title" @cancel="busy && $event.preventDefault()">
    <div class="tools">
      <h2 id="close-title">{{editing?'关闭方式':'关闭 AgentBridge？'}}</h2>
      <span class="grow"></span>
      <button class="plain" type="button" aria-label="取消" :disabled="busy" @click="dialog?.close()">✕</button>
    </div>
    <template v-if="editing">
      <label>点击主窗口 × 或按 Alt + F4 时
        <select v-model="selected">
          <option v-for="(label,key) in choices" :key="key" :value="key">{{label}}</option>
        </select>
      </label>
      <p v-if="selected==='quit'">关闭时将直接退出，停止本机服务并清空内存中的消息。</p>
      <p v-else-if="selected==='tray'">关闭后服务继续运行。单击托盘图标可恢复窗口，右键可退出程序。</p>
      <p v-else>每次关闭时选择最小化到托盘或退出程序。</p>
    </template>
    <template v-else>
      <p v-if="running">服务运行中，已连接 {{connected}} 个会话。</p>
      <p><b>最小化到托盘</b>　{{running?'服务和会话继续运行。':''}}单击托盘图标可恢复窗口。</p>
      <p><b>退出程序</b>　{{running?'停止服务、断开会话并清空内存中的消息。':'结束 AgentBridge 进程，保留本地配置。'}}</p>
      <label class="remember"><input type="checkbox" v-model="remember" :disabled="busy">记住我的选择</label>
      <small>之后可在主窗口底部的「关闭方式」中修改。</small>
    </template>
    <p role="alert" v-if="error">{{error}}</p>
    <div class="end">
      <button type="button" :disabled="busy" @click="dialog?.close()">取消</button>
      <button v-if="editing" type="button" class="primary" @click="save(selected) && dialog?.close()">保存</button>
      <template v-else>
        <button type="button" :disabled="busy" @click="close('quit',remember)">退出程序</button>
        <button type="button" data-tray class="primary" :disabled="busy" @click="close('tray',remember)">最小化到托盘</button>
      </template>
    </div>
  </dialog>
</template>

<style scoped>
.preference{color:var(--teal);font-size:12px;padding:3px 6px}
.close-choice{font-size:14px;color:#213446;width:min(456px,93vw)}
.close-choice .tools{padding-bottom:6px}
.close-choice p{margin:8px 0;font-size:13px}
.close-choice b{color:#213446}
.close-choice .remember{display:flex;align-items:center;cursor:pointer;margin:18px 0 4px;font-size:13px}
.remember input{margin:0;accent-color:var(--teal)}
.close-choice small{color:var(--mute);font-size:12px}
.close-choice .end{margin-top:18px}
</style>
