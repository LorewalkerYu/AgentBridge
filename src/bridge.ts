import { defineStore } from 'pinia'
import { invoke, isTauri } from '@tauri-apps/api/core'

interface Status { port: number | null; version: string }
type CodexStatus = 'missing' | 'different_port' | 'registered' | 'conflict'
const codexLabels = {
  registered: '已配置', missing: '未配置', different_port: '需更新地址', conflict: '需检查配置',
}
export const useBridge = defineStore('bridge', {
  state: () => ({
    status: null as Status | null, busy: false, error: '',
    codex: null as CodexStatus | null, codexBusy: false, codexError: '',
    autoRegister: localStorage.getItem('codexAutoRegister') === 'true',
    codexRequest: 0,
  }),
  getters: {
    codexLabel: state => state.codexBusy ? '检测中…' : state.codex ? codexLabels[state.codex]
      : state.codexError ? '检测失败' : '未检测',
  },
  actions: {
    async checkCodex(port: number, register = false) {
      if (!isTauri()) return
      // An earlier read can finish after a port change or an explicit registration.
      const request = ++this.codexRequest
      this.codexBusy = true
      this.codexError = ''
      try {
        const status = await invoke<CodexStatus>('codex_mcp', { port, register })
        if (request === this.codexRequest) this.codex = status
      } catch (err) {
        if (request !== this.codexRequest) return
        this.codex = null
        this.codexError = String(err)
      } finally {
        if (request === this.codexRequest) this.codexBusy = false
      }
    },
    setAutoRegister(enabled: boolean) {
      try {
        localStorage.setItem('codexAutoRegister', String(enabled))
        this.autoRegister = enabled
      } catch { this.codexError = '无法保存自动注册设置' }
    },
    async sync(port?: number | null) {
      if (this.busy) return
      if (!isTauri()) { this.error = '浏览器预览模式。请从桌面应用管理本机服务。'; return }
      this.busy = true
      this.error = ''
      try {
        this.status = port === undefined ? await invoke<Status>('bridge_status')
          : await invoke<Status>('set_service', { port })
        if (port && this.status.port && this.autoRegister) {
          await this.checkCodex(this.status.port, true)
          if (this.codex !== 'registered') this.error = 'Codex 自动配置未完成，请在左侧「控制端」中点击 Codex 查看详情。'
        }
      } catch (err) { this.error = String(err) }
      finally { this.busy = false }
    }
  }
})
