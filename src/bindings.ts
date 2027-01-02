export const sourceLabels = { manual: '手动添加', mcp: 'MCP 新建', unknown: '未记录' }
export type SessionSource = keyof typeof sourceLabels
export interface Binding { id: string; alias: string; source: SessionSource; cwd?: string; allowedModels?: string[] }
export const directoryLabels = {
  unknown:'未指定', specified:'待核对', checking:'核对中…', verified:'核对一致',
  reported:'助手报告', mismatch:'目录不符', unconfirmed:'未能核对',
}
export type DirectoryStatus = keyof typeof directoryLabels
export function canDispatch(cwd: string | undefined, status?: DirectoryStatus) {
  return cwd ? status==='verified' : status!=='checking'
}

// Older versions saved only id and alias. A name is not evidence of origin.
export function bindingOf({id, alias, source, cwd, allowedModels}: Omit<Binding, 'source'|'cwd'> & {source?: unknown; cwd?: unknown}): Binding {
  return { id, alias, source: source === 'mcp' || source === 'manual' ? source : 'unknown',
    ...(Array.isArray(allowedModels) && allowedModels.every(id=>typeof id==='string') ? {allowedModels:[...allowedModels]} : {}),
    ...(typeof cwd==='string' && cwd.trim() ? {cwd:cwd.trim()} : {}) }
}
