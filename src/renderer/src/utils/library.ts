import type { PackView, ProgressEvent } from '@shared/types'

export type Shelf = 'all' | 'installed' | 'favorites' | 'updates' | 'recent' | 'not-installed'
export type LibrarySort = 'default' | 'name' | 'last-played' | 'playtime' | 'minecraft'
export type LibraryViewMode = 'grid' | 'list'

export function selectPack(packs: PackView[], remembered: string | null) {
  const saved = packs.find(p => p.key === remembered)
  if (saved) return saved.key
  const latest = [...packs]
    .filter(p => p.installedVersion && p.lastPlayedAt)
    .sort((a, b) => Date.parse(b.lastPlayedAt!) - Date.parse(a.lastPlayedAt!))[0]
  return (latest ?? packs.find(p => p.installedVersion) ?? packs[0])?.key ?? null
}

function compareMcVersion(a: string, b: string): number {
  const pa = a.split(/[^0-9]+/).filter(Boolean).map(Number)
  const pb = b.split(/[^0-9]+/).filter(Boolean).map(Number)
  const len = Math.max(pa.length, pb.length)
  for (let i = 0; i < len; i++) {
    const diff = (pb[i] ?? 0) - (pa[i] ?? 0)
    if (diff !== 0) return diff
  }
  return a.localeCompare(b, 'ru')
}

export function shelfPacks(
  packs: PackView[],
  stars: string[],
  shelf: Shelf,
  text: string,
  sort: LibrarySort = 'default'
) {
  const keywords = text.toLowerCase().trim().split(/\s+/).filter(Boolean)
  const filtered = packs.filter(p => {
    if (shelf === 'installed' && !p.installedVersion) return false
    if (shelf === 'not-installed' && p.installedVersion) return false
    if (shelf === 'favorites' && !stars.includes(p.key)) return false
    if (shelf === 'updates' && p.status !== 'update-available' && p.status !== 'conflict') return false
    if (shelf === 'recent' && !p.lastPlayedAt) return false
    if (!keywords.length) return true
    const fields = [p.name, p.server?.host, p.minecraft, p.loader.type, p.version, p.source.repo]
      .join(' ')
      .toLowerCase()
    return keywords.every(word => fields.includes(word))
  })

  return filtered.sort((a, b) => {
    const favDiff = Number(stars.includes(b.key)) - Number(stars.includes(a.key))
    if (sort === 'name') {
      return a.name.localeCompare(b.name, 'ru', { numeric: true })
    }
    if (sort === 'last-played') {
      const da = a.lastPlayedAt ? Date.parse(a.lastPlayedAt) : 0
      const db = b.lastPlayedAt ? Date.parse(b.lastPlayedAt) : 0
      return db - da || a.name.localeCompare(b.name, 'ru', { numeric: true })
    }
    if (sort === 'playtime') {
      return (b.playtimeSeconds ?? 0) - (a.playtimeSeconds ?? 0) || a.name.localeCompare(b.name, 'ru')
    }
    if (sort === 'minecraft') {
      return compareMcVersion(a.minecraft, b.minecraft) || a.name.localeCompare(b.name, 'ru')
    }
    if (shelf === 'recent') {
      const da = a.lastPlayedAt ? Date.parse(a.lastPlayedAt) : 0
      const db = b.lastPlayedAt ? Date.parse(b.lastPlayedAt) : 0
      return db - da || favDiff
    }
    return favDiff
  })
}

export function readFavorites() {
  try {
    const keys: unknown = JSON.parse(localStorage.getItem('plus.favorites') || '[]')
    return Array.isArray(keys) ? keys.filter((k): k is string => typeof k === 'string') : []
  } catch {
    return []
  }
}

export function remainingTime(event: ProgressEvent): string {
  if (event.stage !== 'download' || !(event.bytesTotal > event.bytesDone) || !(event.speed > 0)) {
    return ''
  }
  const s = Math.ceil((event.bytesTotal - event.bytesDone) / event.speed)
  if (!Number.isFinite(s)) return ''
  return s >= 60 ? '≈ ' + Math.ceil(s / 60) + ' мин' : '≈ ' + s + ' с'
}
