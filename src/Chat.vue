<script setup lang="ts">
import { ref, watch, onMounted } from 'vue'
const modal = ref<HTMLDialogElement>()
const view = ref<HTMLElement>()
function bottom(){ if(view.value) view.value.scrollTop = view.value.scrollHeight }
onMounted(() => { modal.value?.showModal(); bottom() })
const props = defineProps<{
  title: string;
  messages: { id: string; text: string; reply: string | null; status: string; manual: boolean; model?:string; directoryCheck?: boolean }[];
  draft: string;
  connected: boolean;
  blocked?: string;
}>();
const emit = defineEmits<{
  close: [];
  'update:draft': [string];
  send: [];
}>();

function onInput(e: Event) {
  emit('update:draft', (e.target as HTMLTextAreaElement).value);
}
function onKeydown(e: KeyboardEvent) {
  if (e.key === 'Enter' && !e.shiftKey && !e.isComposing) {
    e.preventDefault();
    if (props.connected && !props.blocked && props.draft.trim()) emit('send');
  }
}
watch(() => [props.messages.length,props.messages.at(-1)?.status],bottom,{flush:'post'})
function onCancel() {
  // 关闭弹窗不中断任务；父组件 v-if 控制挂载
  modal.value?.close();
  emit('close');
}
</script>

<template>
  <dialog class="chat" ref="modal" @cancel.prevent="onCancel">
    <header class="head">
      <div class="grow">
        <h2 class="clip">{{ title }}</h2>
        <small>{{ connected ? '已连接' : '未连接' }}</small>
      </div>
      <button class="flat" aria-label="关闭对话" @click="onCancel">✕</button>
    </header>

    <div class="view" ref="view">
      <p v-if="!messages.length" class="empty">本次运行暂无对话记录</p>
      <template v-for="m in messages" :key="m.id">
        <div class="bubble" :class="m.manual ? 'mine' : ''">
          <div class="meta" :class="m.manual ? 'right' : ''">
            <span class="who">{{ m.directoryCheck ? '核对工作目录' : m.manual ? '我' : '调用方' }}</span>
            <span class="status">{{m.model}}　{{ m.status }}</span>
          </div>
          <p>{{ m.text }}</p>
        </div>
        <div v-if="m.reply !== null" class="bubble bot">
          <div class="meta"><span class="who">WorkBuddy Code IDE</span><span class="status">{{ m.status }}</span></div>
          <p>{{ m.reply }}</p>
        </div>

      </template>
    </div>

    <div class="notice"><slot/></div>
    <footer class="compose">
      <textarea autofocus
        :value="draft"
        :disabled="!connected || !!blocked"
        :placeholder="connected ? blocked || '输入消息…' : '会话未连接'"
        aria-label="输入消息"
        @input="onInput"
        @keydown="onKeydown"
      ></textarea>
      <div class="row">
        <small class="grow">Enter 发送 · Shift + Enter 换行</small>
        <button class="primary" :disabled="!connected || !!blocked || !draft.trim()" @click="emit('send')">发送</button>
      </div>
    </footer>
  </dialog>
</template>

<style scoped>
dialog.chat {
  width: min(660px, 94vw);
  height: min(710px, 90dvh);
  padding: 0;
  border: 1px solid #dfe5ed;
  border-radius: 14px;
  background: #fff;
  color: #203044;
  box-shadow: 0 24px 90px rgba(20, 37, 65, 0.32);
  display: flex;
  flex-direction: column;
  overflow: hidden;
}
dialog.chat::backdrop { background: rgba(20, 37, 65, 0.32); }

.head {
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 16px 24px 10px;
  border-bottom: 1px solid #eef1f6;
}
.head .grow { flex: 1; min-width: 0; }
.head h2 {
  margin: 0;
  font-size: 17px;
  font-weight: 600;
  color: #1d3a3d;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.head small { color: #097c65; font-size: 12px; }
.flat {
  border: 0;
  background: none;
  padding: 6px 9px;
  border-radius: 8px;
  cursor: pointer;
  color: #63758a;
  font: inherit;
}
.flat:hover { background: #eef4f3; color: #097c65; }

.view {
  flex: 1;
  min-height: 0;
  overflow: auto;
  padding: 18px 24px;
  overflow-wrap: anywhere;
}
.empty { text-align: center; color: #63758a; padding: 36px 0; }

.bubble { margin: 5px 0 17px; max-width: 86%; }
.bubble.mine { margin-left: auto; }
.bubble p {
  margin: 0;
  padding: 9px 13px;
  border-radius: 3px 12px 12px;
  background: #f1f4f8;
  white-space: pre-wrap;
  line-height: 1.7;
}
.bubble.mine p {
  background: #0b5f5a;
  color: #eafaf6;
  border-radius: 12px 3px 12px 12px;
}
.bubble.bot p {
  background: #e8f4f1;
  border-radius: 12px 12px 12px 3px;
}
.meta {
  display: flex;
  gap: 8px;
  align-items: baseline;
  margin-bottom: 4px;
  font-size: 12px;
  color: #63758a;
}
.meta.right { justify-content: flex-end; }
.who { font-weight: 600; color: #1d3a3d; }
.notice{margin:0 20px}
.notice :deep(.task-notice){max-height:32vh}
.pending {
  display: block;
  margin: -10px 0 14px;
  color: #9a5907;
  font-size: 12px;
}

.compose {
  margin: 0 20px 18px;
  border: 1px solid #ccd6e5;
  border-radius: 12px;
  padding: 10px 12px;
}
.compose:focus-within { border-color: #0b7f78; box-shadow: 0 0 0 3px rgba(11, 127, 120, 0.08); }
.compose textarea {
  display: block;
  width: 100%;
  height: 62px;
  border: 0;
  padding: 4px;
  resize: none;
  outline: none;
  font: inherit;
  color: inherit;
  background: none;
}
.row { display: flex; align-items: center; gap: 8px; }
.row .grow { flex:1 }
.row small { color: #63758a; font-size: 12px; }
.primary {
  background: #0b5f5a;
  border: 0;
  color: #fff;
  border-radius: 8px;
  padding: 7px 16px;
  cursor: pointer;
  font: inherit;
}
.primary:hover { background: #094c48; }
.primary:disabled { opacity: 0.45; cursor: default; }
</style>
