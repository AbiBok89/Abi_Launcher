import { describe, expect, it } from 'vitest'
import type { PackAddonItem, PackView } from '../src/shared/types'
import { shelfPacks } from '../src/renderer/src/utils/library'

describe('Large pack performance (1000+ items)', () => {
  it('filters and sorts 1000 packs quickly', () => {
    const packs: PackView[] = Array.from({ length: 1000 }, (_, i) => ({
      key: `pack-${i}`,
      id: `pack-${i}`,
      name: i % 10 === 0 ? `TerraFirmaGreg #${i}` : `SkyBlock Pack #${i}`,
      version: `1.0.${i}`,
      minecraft: i % 2 === 0 ? '1.20.1' : '1.21.1',
      loader: { type: i % 3 === 0 ? 'fabric' : 'forge', version: '47.2.0' },
      summary: 'Synthetic benchmark pack',
      description: 'Synthetic benchmark pack',
      source: { repo: `demo/pack-${i}`, branch: 'main', official: i % 2 === 0 },
      status: i % 5 === 0 ? 'update-available' : 'ready',
      installedVersion: i % 4 === 0 ? null : `1.0.${i}`,
      recommendedMemoryMb: 6144,
      minMemoryMb: 4096,
      coverDataUrl: null,
      server: null,
      lastError: null,
      conflicts: [],
      warnings: [],
      playtimeSeconds: i * 120,
      lastPlayedAt: `2026-12-${String((i % 20) + 1).padStart(2, '0')}T12:00:00Z`
    }))

    const t0 = performance.now()
    const filtered = shelfPacks(packs, ['pack-10', 'pack-20'], 'updates', 'terrafirma 1.20', 'playtime')
    const elapsed = performance.now() - t0

    expect(filtered.length).toBeGreaterThan(0)
    expect(elapsed).toBeLessThan(150)
  })

  it('filters, sorts, and detects duplicates across 1000 mods quickly', () => {
    const addons: PackAddonItem[] = Array.from({ length: 1000 }, (_, i) => ({
      fileName: `example-mod-${i}-1.20.1.jar`,
      name: `Example Mod ${i}`,
      category: 'mod',
      source: i < 50 ? 'user' : 'pack',
      enabled: i % 7 !== 0,
      sizeBytes: 1024 * (i + 1),
      modId: i === 999 ? 'example_mod_10' : `example_mod_${i}`,
      version: '1.0.0',
      author: i % 3 === 0 ? 'Alice' : 'Bob',
      description: 'Benchmark mod description'
    }))

    const t0 = performance.now()
    const counts = new Map<string, number>()
    for (const a of addons) {
      if (!a.enabled || !a.modId) continue
      counts.set(a.modId, (counts.get(a.modId) ?? 0) + 1)
    }
    const dupes = addons.filter((a) => a.enabled && a.modId && (counts.get(a.modId) ?? 0) > 1)
    const searched = addons
      .filter(
        (a) =>
          a.enabled &&
          (a.name.toLowerCase().includes('mod 5') || (a.author ?? '').toLowerCase().includes('alice'))
      )
      .sort((a, b) => b.sizeBytes - a.sizeBytes)
    const elapsed = performance.now() - t0

    expect(dupes.length).toBe(2)
    expect(searched.length).toBeGreaterThan(100)
    expect(elapsed).toBeLessThan(100)
  })
})
