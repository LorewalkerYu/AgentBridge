import assert from 'node:assert/strict'
import test from 'node:test'
import { copyAccessPrompt } from '../src/access.ts'

const ready = { id: '会话 "A" \\ demo', connected: true, retry: 0, busy: false, paused: false }

test('scoped access pins the directory and rejects pending or mismatched checks',async()=>{
  const cwd='d:\\Project\\Demo'
  let text=''
  for(const cwdStatus of ['checking','mismatch','unconfirmed']){
    assert.match(await copyAccessPrompt(12821,{...ready,cwd,cwdStatus},async value=>{text=value}),/目录/)
    assert.equal(text,'')
  }
  await copyAccessPrompt(12821,{...ready,cwd,cwdStatus:'verified'},async value=>{text=value})
  assert.equal(JSON.parse(text.split('\n').find(line=>line.startsWith('{"session"'))).cwd,cwd)
})

test('copies only an AI prompt with the active port and the exact session ID', async () => {
  const writes = []
  const problem = await copyAccessPrompt(15678, ready, async text => writes.push(text))
  assert.equal(problem, null)
  assert.equal(writes.length, 1)
  const [text] = writes
  assert.match(text, /^你负责指挥 WorkBuddy Code IDE/)
  assert.match(text, /127\.0\.0\.1:15678\b/)
  assert.match(text, /GET \/health/)
  assert.equal(JSON.parse(text.split('\n').find(line => line.startsWith('{"session"'))).session, ready.id)
  assert.doesNotMatch(text, /点击|复制时|启动服务|请先连接|剪贴板|粘贴给/)
  assert.match(text, /尚无任务时，只检查服务/)
  assert.match(text, /不得自动批准/)
  assert.match(text, /\/messages\/\{id\}\/ack/)
})

test('the lead AI can delegate and review multiple rounds within the assigned goal', async () => {
  let prompt = ''
  await copyAccessPrompt(12821, ready, async text => { prompt = text })
  assert.match(prompt, /已有明确的任务目标，检查服务后直接开始/)
  assert.match(prompt, /自行决定每轮派什么任务/)
  assert.match(prompt, /要求修正或派发下一步任务/)
  assert.match(prompt, /仍需验收任务结果/)
  assert.doesNotMatch(prompt, /明确要求转发|我指定的正文|向我转达回复/)
  assert.match(prompt, /等待我明确选择/)
  assert.match(prompt, /不自动重发或改投其他会话/)
})

for (const [label, port, changes, reason] of [
  ['unknown service', undefined, {}, /服务状态/],
  ['stopped service', null, { connected: false }, /启动服务/],
  ['disconnected session', 12821, { connected: false }, /会话未连接/],
  ['reconnecting session', 12821, { connected: false, retry: 1 }, /重连/],
  ['pending operation', 12821, { busy: true }, /更新/],
  ['paused queue', 12821, { paused: true }, /恢复队列/],
]) {
  test(label + ' returns dialog guidance without touching the clipboard', async () => {
    let writes = 0
    const problem = await copyAccessPrompt(port, { ...ready, ...changes }, async () => { writes++ })
    assert.equal(writes, 0)
    assert.match(problem, reason)
  })
}

test('clipboard denial yields a user-facing error', async () => {
  const problem = await copyAccessPrompt(12821, ready, async () => { throw Error('denied') })
  assert.match(problem, /剪贴板权限/)
})
test('clipboard only advertises available and allowed models, and requires a valid default',async()=>{
  let text=''
  const models={allowed:['hy4.1-flash','missing'],available:['hy4.1-flash','auto']}
  await copyAccessPrompt(12821,{...ready,models},async prompt=>{text=prompt})
  assert.match(text,/hy4\.1-flash/)
  assert.doesNotMatch(text,/auto|missing/)
  models.available=['auto']
  const problem=await copyAccessPrompt(12821,{...ready,models},async()=>assert.fail('clipboard modified'))
  assert.match(problem,/默认模型不可用/)
})
