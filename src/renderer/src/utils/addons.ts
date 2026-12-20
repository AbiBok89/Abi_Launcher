import type { PackAddonItem } from '@shared/types'

function compare(a: string, b: string) {
  const x = a.split('.').map(Number), y = b.split('.').map(Number)
  for (let i = 0; i < Math.max(x.length, y.length); i++) {
    const d = (x[i] ?? 0) - (y[i] ?? 0)
    if (d) return d
  }
  return 0
}

// Only report definite mismatches for simple, numeric Minecraft versions.
export function outsideRange(version: string, range: string) {
  if (!/^\d+(?:\.\d+)*$/.test(version)) return false
  const r = range.trim()
  const exact = /^(?:=?\s*(\d+(?:\.\d+)*)|\[(\d+(?:\.\d+)*)\])$/.exec(r)
  if (exact) return compare(version, exact[1] || exact[2]) !== 0
  const interval = /^(\[|\()([\d.]*),\s*([\d.]*)(\]|\))$/.exec(r)
  if (interval) {
    const [,left,min,max,right] = interval
    return (!!min && compare(version,min) < (left === '[' ? 0 : 1)) ||
      (!!max && compare(version,max) > (right === ']' ? 0 : -1))
  }
  if (!/^(?:[<>]=?\d+(?:\.\d+)*\s*)+$/.test(r)) return false
  return [...r.matchAll(/([<>]=?)([\d.]+)/g)].some(([,op,value]) => {
    const d = compare(version, value)
    return op === '>=' ? d < 0 : op === '<=' ? d > 0 : op === '>' ? d <= 0 : d >= 0
  })
}

export function addonWarnings(items: PackAddonItem[], minecraft: string, loader: string) {
  const enabled = items.filter(i => i.enabled && i.category === 'mod')
  const provided = new Set(['java','minecraft','forge','neoforge','fabricloader','quilt_loader'])
  for (const item of enabled) {
    if (item.modId) provided.add(item.modId.toLowerCase())
    for (const alias of item.provides ?? []) provided.add(alias.toLowerCase())
  }
  const warnings: string[] = []
  for (const item of enabled) {
    const missing = (item.dependencies ?? []).filter(d => !provided.has(d.toLowerCase()))
    if (missing.length) warnings.push(item.name + ' — не найдены зависимости ' + missing.join(', '))
    if (item.gameRange && outsideRange(minecraft,item.gameRange))
      warnings.push(item.name + ' — требуется Minecraft ' + item.gameRange)
    if (item.loaderHint && item.loaderHint.toLowerCase() !== loader.toLowerCase())
      warnings.push(item.name + ' — в метаданных указан ' + item.loaderHint + ', в сборке используется ' + loader)
  }
  return warnings
}

export function dependents(items: PackAddonItem[], names: string[]) {
  const selected = new Set(names)
  const removed = new Set(items.filter(i => i.category === 'mod' && i.enabled && selected.has(i.fileName))
    .flatMap(i => [i.modId, ...(i.provides ?? [])]).filter(Boolean))
  return items.filter(i => i.category === 'mod' && i.enabled && !selected.has(i.fileName)
    && i.dependencies?.some(id => removed.has(id))).map(i => i.name)
}
