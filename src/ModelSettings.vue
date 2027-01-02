<script setup lang="ts">
import { computed, ref } from 'vue'
import type { Catalog } from './workspace'

const props=defineProps<{catalog?:Catalog}>()
const selection=defineModel<string[]>({required:true})
const query=ref('')
const visible=computed(()=>{
  const ids=props.catalog?.available??[]
  const allowed=props.catalog?.allowed??[]
  return [...allowed.filter(id=>ids.includes(id)),...ids.filter(id=>!allowed.includes(id))]
    .filter(id=>id.toLowerCase().includes(query.value.trim().toLowerCase()))
})
const enabled=computed(()=>selection.value.filter(id=>props.catalog?.available.includes(id)))
function toggle(id:string){
  if(enabled.value.includes(id)){
    // Removing the default must not silently promote a paid option.
    selection.value=selection.value[0]===id ? ['',...enabled.value.slice(1)] : selection.value.filter(item=>item!==id)
  }else selection.value=[...selection.value,id]
}
function choose(id:string){
  selection.value=[id,...enabled.value.filter(item=>item!==id)]
}
function reset(){
  query.value=''
  const ids=props.catalog?.available??[]
  selection.value=[ids.includes('hy4.1-flash')?'hy4.1-flash':'',...ids.filter(id=>id==='hy4.1-flash-paid')]
}
</script>

<template>
  <p v-if="!catalog">连接会话后可读取 WBC 模型列表。首次只允许 hy4.1-flash 和 hy4.1-flash-paid。</p>
  <p v-else-if="!catalog.available.length" role="alert">WBC 没有返回模型列表，已暂停派发。请检查登录状态和 IDE 版本后重连。</p>
  <div class="models" v-else>
    <p>控制端只能选择已勾选的模型。MCP 可临时切换后续任务的模型。手动对话和目录核对始终使用下方默认模型。</p>
    <label>默认模型
      <select :value="enabled.includes(selection[0])?selection[0]:''" @change="choose(($event.target as HTMLSelectElement).value)">
        <option disabled value="">请从已勾选的模型中选择</option>
        <option v-for="id in enabled" :value="id" :key="id">{{id}}</option>
      </select>
    </label>
    <div class="filter">
      <input type="search" class="grow" v-model="query" placeholder="搜索模型 ID" aria-label="搜索模型">
      <span>已选 {{enabled.length}} / {{catalog.available.length}}</span>
      <button type="button" class="plain" @click="reset">恢复默认</button>
    </div>
    <div class="choices">
      <label v-for="id in visible" :key="id">
        <input type="checkbox" :checked="enabled.includes(id)" @change="toggle(id)">
        <bdi class="grow">{{id}}</bdi>
        <small v-if="id.endsWith('-paid')">付费</small>
        <small v-else-if="id==='auto'">由 WBC 自动选择</small>
        <span v-if="id===selection[0]" class="live">默认</span>
      </label>
      <p v-if="!visible?.length">没有匹配的模型</p>
    </div>
    <p>WBC 上次确认的模型　{{catalog.current||'未知'}}</p>
    <p v-if="catalog.mcpDefault">MCP 临时默认　{{catalog.mcpDefault}}。保存模型设置或重新连接后清除。</p>
    <div class="cost" v-if="enabled.some(id=>id.endsWith('-paid'))">已允许控制端选择付费模型。费用以 WBC 为准。</div>
  </div>
</template>
<style scoped>
.models{font-size:13px}
.models p{margin:8px 0}
.models select{width:100%}
.filter,.models .choices label{display:flex;align-items:center;gap:9px}
.filter{margin:12px 0 6px;color:var(--mute)}
.filter button{color:var(--teal);padding-inline:3px}
.choices{height:clamp(106px,calc(90vh - 428px),270px);overflow:auto;border:1px solid var(--line);border-radius:9px}
.choices label{padding:8px;cursor:pointer;overflow-wrap:anywhere}
.choices label:hover{background:#f6f9fc}
.choices label:has(:checked){background:#edf8f6}
.choices input{accent-color:var(--teal)}
.choices small,.cost{color:#96500d;font-size:12px}
.choices p{text-align:center}
@media(max-height:600px){
  .models p{margin:5px 0;font-size:12px}
  .filter{margin-top:6px}
}
</style>
