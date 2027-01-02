import test from 'node:test'
import assert from 'node:assert/strict'
import { createPinia } from 'pinia'
import { useBridge } from '../src/bridge.ts'

function setup(invoke, preferences = {}) {
  globalThis.isTauri = true
  globalThis.window = { __TAURI_INTERNALS__: { invoke } }
  Object.defineProperty(globalThis, 'localStorage', { configurable: true, value: {
    getItem(key) { return preferences[key] },
    setItem(key, value) { preferences[key] = value },
  } })
  return useBridge(createPinia())
}

test('removal disables only the selected client across restarts', async () => {
  const calls = []
  const prefs = { codexAutoRegister: 'true', antigravityAutoRegister: 'true' }
  const bridge = setup((cmd, args) => {
    calls.push([cmd, args])
    if (cmd === 'set_service') return { port:args.port }
    return args.action === 'remove' ? 'missing' : 'registered'
  }, prefs)
  await bridge.configure('codex', 12821, 'remove')
  assert.equal(prefs.codexAutoRegister, 'false')
  assert.equal(prefs.antigravityAutoRegister, 'true')
  const restarted = useBridge(createPinia())
  await restarted.sync(15789)
  assert.deepEqual(calls, [
    ['codex_mcp', { port:12821, action:'remove' }],
    ['set_service', { port:15789 }],
    ['antigravity_mcp', { port:15789, action:'register' }],
  ])
  assert.equal(restarted.clients.antigravity.status, 'registered')
})

test('a late check cannot replace the result of a port update', async () => {
  const deferred = Promise.withResolvers()
  const bridge = setup((_, { action }) => action === 'check' ? deferred.promise : 'registered')
  const old = bridge.configure('antigravity', 12821, 'check')
  await bridge.configure('antigravity', 12822, 'register')
  deferred.resolve('different_port')
  await old
  assert.equal(bridge.clients.antigravity.status, 'registered')
  assert.equal(bridge.writing, false)
})

test('checking clients and starting the server do not register by default', async () => {
  const calls = []
  const bridge = setup((cmd, args) => {
    calls.push([cmd, args])
    if (cmd === 'set_service') return { port:args.port }
    return cmd === 'codex_mcp' ? 'conflict' : 'missing'
  })
  bridge.refreshClients(12821)
  await bridge.sync(12821)
  assert.deepEqual(calls, [
    ['codex_mcp', { port:12821, action:'check' }],
    ['antigravity_mcp', { port:12821, action:'check' }],
    ['set_service', { port:12821 }],
  ])
  assert.equal(bridge.clients.codex.status, 'conflict')
  assert.equal(bridge.clients.antigravity.status, 'missing')
})

test('a failure to persist opt-out stops removal', async () => {
  const bridge = setup(() => assert.fail('unexpected write'), { codexAutoRegister: 'true' })
  localStorage.setItem = () => { throw Error('unavailable') }
  await bridge.configure('codex', 12821, 'remove')
  assert.match(bridge.clients.codex.error, /无法保存/)
  assert.equal(bridge.clients.codex.auto, true)
})
