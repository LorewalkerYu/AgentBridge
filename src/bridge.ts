import { defineStore } from 'pinia'
import { invoke, isTauri } from '@tauri-apps/api/core'

interface Status { port: number | null; version: string }
export const clientNames = { codex: 'Codex', antigravity: 'Antigravity' }
export type ClientId = keyof typeof clientNames
export const clientIds = Object.keys(clientNames) as ClientId[]
export const clientLabels = {
  registered: '已配置', missing: '未配置', different_port: '需更新地址',
  conflict: '自定义配置', unavailable: '未检测到',
}
type Registration = keyof typeof clientLabels
type Operation = 'check' | 'register' | 'remove'
function clientState(id: ClientId) {
  return {
    status: null as Registration | null, pending: null as Operation | null,
    error: '', auto: localStorage.getItem(id + 'AutoRegister') === 'true', request: 0,
  }
}

export const useBridge = defineStore('bridge', {
  state: () => ({
    status: null as Status | null, busy: false, error: '',
    clients: { codex: clientState('codex'), antigravity: clientState('antigravity') },
  }),
  getters: {
    writing: state => Object.values(state.clients).some(c => c.pending && c.pending !== 'check'),
  },
  actions: {
    refreshClients(port: number) {
      for (const id of clientIds) void this.configure(id, port, 'check')
    },
    setAuto(id: ClientId, enabled: boolean) {
      try {
        localStorage.setItem(id + 'AutoRegister', String(enabled))
        this.clients[id].auto = enabled
        return true
      } catch {
        this.clients[id].error = '无法保存自动接入设置'
        return false
      }
    },
    async configure(id: ClientId, port: number, action: Operation) {
      const client = this.clients[id]
      if (!isTauri() || (client.pending && client.pending !== 'check')) return
      // Disable automatic re-registration before removing the client, even across restarts.
      if (action === 'remove' && client.auto && !this.setAuto(id, false)) return
      const request = ++client.request
      client.pending = action
      client.error = ''
      try {
        const status = await invoke<Registration>(id + '_mcp', { port, action })
        if (request === client.request) client.status = status
      } catch (err) {
        if (request !== client.request) return
        client.status = null
        client.error = String(err)
      } finally {
        if (request === client.request) client.pending = null
      }
    },
    async sync(port?: number | null) {
      if (this.busy || this.writing) return
      if (!isTauri()) { this.error = '浏览器预览模式。请从桌面应用管理本机服务。'; return }
      this.busy = true
      this.error = ''
      try {
        this.status = port === undefined ? await invoke<Status>('bridge_status')
          : await invoke<Status>('set_service', { port })
        const runningPort = this.status.port
        if (port && runningPort) {
          const auto = clientIds.filter(id => this.clients[id].auto)
          await Promise.all(auto.map(id => this.configure(id, runningPort, 'register')))
          const failed = auto.filter(id => this.clients[id].status !== 'registered')
          if (failed.length) this.error = failed.map(id => clientNames[id]).join('、') + ' 自动接入未完成，请在「MCP 服务器 → 快速接入」查看详情。'
        }
      } catch (err) { this.error = String(err) }
      finally { this.busy = false }
    }
  }
})
