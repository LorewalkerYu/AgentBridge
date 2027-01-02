<script setup lang="ts">
import {ref} from 'vue'
import type { Message } from './workspace'
const props=defineProps<{message:Message;seconds:number}>()
const copied=ref('')
async function copyId(){
  try { await navigator.clipboard.writeText(props.message.id); copied.value='已复制' }
  catch { copied.value='请手动复制' }
}
</script>
<template>
  <div v-if="message.status==='pending_approval' && message.approval" class="task-notice">
    <strong>WBC 等待审批 · {{seconds}} 秒</strong>
    <div>{{message.approval.request.title||'工具调用'}}</div>
    <pre v-if="message.approval.request.rawInput?.command">{{message.approval.request.rawInput.command}}</pre>
    <div>可选操作　{{message.approval.options.map(o=>o.name||o.optionId).join(' / ')}}</div>
    <details><summary>查看完整审批请求</summary><pre>{{JSON.stringify(message.approval,null,2)}}</pre></details>
    <div>请在 Codex 或其他控制端明确选择。可以让它用消息 ID 查询审批。等待期间不会超时，也可取消任务。</div>
    <div class="copy"><code>{{message.id}}</code><button type="button" @click="copyId">{{copied||'复制消息 ID'}}</button></div>
    <slot/>
  </div>
  <div v-else-if="message.status==='running' && seconds>=60" class="task-notice">
    已有 {{seconds}} 秒未收到 WBC 进度。尚未收到 ACP 审批请求，请检查 IDE 是否有权限或工作区信任弹窗。
    <slot/>
  </div>
</template>
<style scoped>
.task-notice{margin:10px 0;padding:12px 14px;background:#fff7e6;color:#724308;border:1px solid #edd2a6;border-radius:9px;font-size:13px;line-height:1.6;overflow-wrap:anywhere;max-height:38vh;overflow:auto}
.task-notice>*+*{margin-top:6px}
summary{cursor:pointer}
pre{padding:7px;background:#fffdfa;border-radius:5px;white-space:pre-wrap;overflow-wrap:anywhere;max-height:160px;overflow:auto}
.copy{display:flex;align-items:center;gap:8px;flex-wrap:wrap}
.copy button{padding:4px 7px}
</style>
