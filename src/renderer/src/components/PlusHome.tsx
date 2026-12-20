import { useEffect, useState } from 'react'
import {
  ArrowRight,
  ArrowUpRight,
  CheckCircle2,
  Clock,
  Copy,
  Cpu,
  Download,
  FolderOpen,
  Gamepad2,
  HardDrive,
  LayoutGrid,
  List,
  Loader2,
  MoreVertical,
  Play,
  Plus,
  RefreshCw,
  Search,
  Server,
  Signal,
  Star,
  X
} from 'lucide-react'
import type { PackView, ServerStatus, NewsItemView, PackSubfolder } from '@shared/types'
import {
  formatDateRu,
  formatLoader,
  formatMemoryGb,
  formatPackVersion,
  formatPlaytimeRu,
  formatServerAddress,
  STATUS_LABELS
} from '../utils/format'
import {
  shelfPacks,
  type LibrarySort,
  type LibraryViewMode,
  type Shelf
} from '../utils/library'
import { PackCover } from './PackCover'

interface StarProps {
  stars: string[]
  star: (key: string) => void
}
function Favorite({ pack, stars, star }: { pack: PackView } & StarProps) {
  const pinned = stars.includes(pack.key)
  const label = pinned ? 'Убрать из избранного' : 'В избранное'
  return (
    <button
      className="favorite"
      aria-label={label + ' · ' + pack.name}
      title={label}
      aria-pressed={pinned}
      onClick={() => star(pack.key)}
    >
      <Star size={18} fill={pinned ? 'currentColor' : 'none'} />
    </button>
  )
}

interface LibraryProps extends StarProps {
  packs: PackView[]
  open: (p: PackView) => void
  add: () => void
  openFolder?: (packKey: string) => void
  play?: (pack: PackView, joinServer?: boolean) => void
}

export function Library({ packs, stars, star, open, add, openFolder, play }: LibraryProps) {
  const [query, setQuery] = useState('')
  const [shelf, setShelf] = useState<Shelf>('all')
  const [sort, setSort] = useState<LibrarySort>(() => {
    try {
      const saved = localStorage.getItem('plus.library.sort')
      if (
        saved === 'default' ||
        saved === 'name' ||
        saved === 'last-played' ||
        saved === 'playtime' ||
        saved === 'minecraft'
      ) {
        return saved
      }
    } catch {
      /* ignore */
    }
    return 'default'
  })
  const [viewMode, setViewMode] = useState<LibraryViewMode>(() => {
    try {
      return localStorage.getItem('plus.library.view') === 'list' ? 'list' : 'grid'
    } catch {
      return 'grid'
    }
  })
  const [menuKey, setMenuKey] = useState<string | null>(null)

  useEffect(() => {
    try {
      localStorage.setItem('plus.library.sort', sort)
    } catch {
      /* ignore */
    }
  }, [sort])

  useEffect(() => {
    try {
      localStorage.setItem('plus.library.view', viewMode)
    } catch {
      /* ignore */
    }
  }, [viewMode])

  useEffect(() => {
    if (!menuKey) return
    const close = () => setMenuKey(null)
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') setMenuKey(null)
    }
    window.addEventListener('click', close)
    window.addEventListener('keydown', onKey)
    return () => {
      window.removeEventListener('click', close)
      window.removeEventListener('keydown', onKey)
    }
  }, [menuKey])

  const list = shelfPacks(packs, stars, shelf, query, sort)
  const [periods, setPeriods] = useState<[number,number,number] | null>(null)
  useEffect(() => {
    let current = true
    void window.abi.playStats?.().then(result => {
      if (current && result.ok && Array.isArray(result.value)) setPeriods(result.value)
    })
    return () => {current = false}
  }, [packs])
  const totalPlaytimeSeconds = packs.reduce((sum, p) => sum + (p.playtimeSeconds ?? 0), 0)
  const installedCount = packs.filter((p) => Boolean(p.installedVersion)).length
  const topPack =
    totalPlaytimeSeconds > 0
      ? [...packs].sort((a, b) => (b.playtimeSeconds ?? 0) - (a.playtimeSeconds ?? 0))[0]
      : null
  const shelfDefs: Array<[Shelf, string]> = [
    ['all', 'Все'],
    ['installed', 'Установленные'],
    ['favorites', 'Избранное'],
    ['updates', 'Обновления'],
    ['recent', 'Недавние'],
    ['not-installed', 'Неустановленные']
  ]

  const renderMenu = (p: PackView) => {
    if (menuKey !== p.key) return null
    const pinned = stars.includes(p.key)
    return (
      <div
        role="menu"
        aria-label={`Действия со сборкой ${p.name}`}
        className="shelf-menu"
        onClick={(e) => e.stopPropagation()}
      >
        <button
          role="menuitem"
          onClick={() => {
            setMenuKey(null)
            open(p)
          }}
        >
          <ArrowRight size={14} />
          <span>Открыть страницу</span>
        </button>
        {play && (
          <button
            role="menuitem"
            onClick={() => {
              setMenuKey(null)
              play(p, false)
            }}
          >
            {p.installedVersion ? <Play size={14} /> : <Download size={14} />}
            <span>{p.installedVersion ? 'Играть' : 'Установить'}</span>
          </button>
        )}
        {play && p.installedVersion && p.server && (
          <button
            role="menuitem"
            onClick={() => {
              setMenuKey(null)
              play(p, true)
            }}
          >
            <Server size={14} />
            <span>На сервер</span>
          </button>
        )}
        {openFolder && p.installedVersion && (
          <button
            role="menuitem"
            onClick={() => {
              setMenuKey(null)
              openFolder(p.key)
            }}
          >
            <FolderOpen size={14} />
            <span>Открыть папку</span>
          </button>
        )}
        <button
          role="menuitem"
          onClick={() => {
            setMenuKey(null)
            star(p.key)
          }}
        >
          <Star size={14} fill={pinned ? 'currentColor' : 'none'} />
          <span>{pinned ? 'Убрать из избранного' : 'В избранное'}</span>
        </button>
      </div>
    )
  }

  return (
    <section className="shelf">
      <div className="line">
        <h1>Библиотека</h1>
        <button className="thinBtn" onClick={add}>
          <Plus />
          Добавить сборку
        </button>
      </div>
      {(totalPlaytimeSeconds > 0 || installedCount > 0) && (
        <div
          aria-label="Локальная статистика"
          className="mt-3 flex flex-wrap items-center gap-x-4 gap-y-1 text-xs text-slate-500 dark:text-slate-400"
        >
          <span>
            Установлено: <strong className="text-slate-800 dark:text-slate-200">{installedCount}</strong> из {packs.length}
          </span>
          {totalPlaytimeSeconds > 0 && (
            <span>
              Всего в игре:{' '}
              <strong className="text-slate-800 dark:text-slate-200 font-mono-tabular">
                {formatPlaytimeRu(totalPlaytimeSeconds)}
              </strong>
            </span>
          )}
          {periods && periods[2] > 0 && <>
            <span>7 дней · {formatPlaytimeRu(periods[0]) || '0 мин'}</span>
            <span>30 дней · {formatPlaytimeRu(periods[1]) || '0 мин'}</span>
            <span title="С момента включения статистики">Завершено сессий · {periods[2]}</span>
          </>}
          {topPack && (topPack.playtimeSeconds ?? 0) > 0 && (
            <span>
              Чаще всего: <strong className="text-slate-800 dark:text-slate-200">{topPack.name}</strong>
            </span>
          )}
        </div>
      )}
      <label className="shelf-search">
        <Search />
        <input
          aria-label="Поиск сборок"
          placeholder="Название, сервер, версия Minecraft или загрузчик"
          value={query}
          onChange={(e) => setQuery(e.target.value)}
        />
        {query && (
          <button aria-label="Очистить поиск" onClick={() => setQuery('')}>
            <X />
          </button>
        )}
      </label>

      <div className="shelf-toolbar">
        <div className="filters">
          {shelfDefs.map(([id, label]) => (
            <button key={id} onClick={() => setShelf(id)} aria-pressed={shelf === id}>
              {label} <small>{shelfPacks(packs, stars, id, query, sort).length}</small>
            </button>
          ))}
        </div>

        <div className="shelf-controls">
          <select
            aria-label="Сортировка сборок"
            value={sort}
            onChange={(e) => setSort(e.target.value as LibrarySort)}
          >
            <option value="default">По умолчанию</option>
            <option value="name">По названию</option>
            <option value="last-played">По последнему запуску</option>
            <option value="playtime">По времени игры</option>
            <option value="minecraft">По версии Minecraft</option>
          </select>

          <div className="view-switch" role="group" aria-label="Вид библиотеки">
            <button
              type="button"
              aria-label="Сетка"
              aria-pressed={viewMode === 'grid'}
              title="Сетка"
              onClick={() => setViewMode('grid')}
            >
              <LayoutGrid size={15} />
            </button>
            <button
              type="button"
              aria-label="Компактный список"
              aria-pressed={viewMode === 'list'}
              title="Компактный список"
              onClick={() => setViewMode('list')}
            >
              <List size={15} />
            </button>
          </div>
        </div>
      </div>

      {viewMode === 'grid' ? (
        <div className="shelf-grid">
          {list.map((p) => (
            <article
              key={p.key}
              onContextMenu={(e) => {
                e.preventDefault()
                setMenuKey(p.key)
              }}
            >
              <button onClick={() => open(p)} className="shelf-cover">
                <PackCover src={p.coverDataUrl} name={p.name} alt="" className="card-image" />
                <div>
                  <span>
                    Minecraft {p.minecraft} · {p.loader.type}
                  </span>
                  <strong>{p.name}</strong>
                  <span>
                    {formatPackVersion(p.version)} · {STATUS_LABELS[p.status].label}
                    {(p.playtimeSeconds ?? 0) > 0
                      ? ` · ${formatPlaytimeRu(p.playtimeSeconds ?? 0)}`
                      : ''}
                  </span>
                </div>
              </button>
              <button
                type="button"
                className="card-more"
                aria-label={`Меню сборки ${p.name}`}
                title="Действия"
                onClick={(e) => {
                  e.stopPropagation()
                  setMenuKey((cur) => (cur === p.key ? null : p.key))
                }}
              >
                <MoreVertical size={16} />
              </button>
              <Favorite pack={p} stars={stars} star={star} />
              {renderMenu(p)}
            </article>
          ))}
        </div>
      ) : (
        <div className="shelf-list">
          {list.map((p) => {
            const pinned = stars.includes(p.key)
            return (
              <div
                key={p.key}
                className="shelf-row"
                onContextMenu={(e) => {
                  e.preventDefault()
                  setMenuKey(p.key)
                }}
              >
                <button className="shelf-row-main" onClick={() => open(p)}>
                  <div className="shelf-row-thumb">
                    <PackCover src={p.coverDataUrl} name={p.name} alt="" />
                  </div>
                  <div className="shelf-row-info">
                    <strong>{p.name}</strong>
                    <span>
                      MC {p.minecraft} · {formatLoader(p.loader)} · {formatPackVersion(p.version)}
                    </span>
                  </div>
                </button>
                <div className="shelf-row-meta">
                  <span className="shelf-row-status">{STATUS_LABELS[p.status].label}</span>
                  <span className="shelf-row-time">{formatPlaytimeRu(p.playtimeSeconds ?? 0)}</span>
                </div>
                <div className="shelf-row-actions">
                  <button
                    type="button"
                    aria-label={(pinned ? 'Убрать из избранного' : 'В избранное') + ' · ' + p.name}
                    aria-pressed={pinned}
                    onClick={() => star(p.key)}
                  >
                    <Star size={16} fill={pinned ? 'currentColor' : 'none'} />
                  </button>
                  <button
                    type="button"
                    aria-label={`Меню сборки ${p.name}`}
                    onClick={(e) => {
                      e.stopPropagation()
                      setMenuKey((cur) => (cur === p.key ? null : p.key))
                    }}
                  >
                    <MoreVertical size={16} />
                  </button>
                </div>
                {renderMenu(p)}
              </div>
            )
          })}
        </div>
      )}

      {!list.length && (
        <div className="shelf-empty">
          {query
            ? 'Попробуйте другое название или версию.'
            : shelf === 'favorites'
              ? 'Отметьте звёздочкой нужные сборки.'
              : shelf === 'updates'
                ? 'Сейчас нет доступных обновлений.'
                : shelf === 'recent'
                  ? 'Запустите сборку, и она появится в недавних.'
                  : 'В этом разделе пока нет сборок.'}
          <button
            onClick={() => {
              setQuery('')
              setShelf('all')
            }}
          >
            Показать все
          </button>
        </div>
      )}
    </section>
  )
}

type HeroProps = StarProps & {
  p: PackView
  compact: boolean
  label: string
  busy: boolean
  launch: (join?: boolean) => void
  canJoin: boolean
  server?: ServerStatus
}
export function GameCover({ p, compact, label, busy, launch, stars, star, canJoin, server }: HeroProps) {
  const wait = ['checking', 'launching', 'downloading'].includes(p.status)
  const running = p.status === 'running'
  const install = !p.installedVersion
  const Action = wait ? Loader2 : install || p.status === 'update-available' ? Download : Play
  return (
    <section className={'game-cover' + (compact ? ' compact' : '')}>
      <PackCover className="art" src={p.coverDataUrl} name={p.name} alt="" />
      <Favorite pack={p} stars={stars} star={star} />
      <div className="game-body">
        <div className="game-meta">
          <Gamepad2 /> Minecraft {p.minecraft}
          <i />
          {formatLoader(p.loader)}
          <i />
          {formatPackVersion(p.version)}
        </div>
        <h1>{p.name}</h1>
        {!compact && (
          <>
            <p>{p.summary || p.description}</p>
            <div className="game-actions">
              <button className="launch" disabled={wait || busy} onClick={() => launch(false)}>
                <Action className={wait ? 'animate-spin' : ''} fill={Action === Play ? 'currentColor' : 'none'} />
                {label}
              </button>
              {canJoin && !install && !running && !wait && (
                <button className="join" disabled={busy} onClick={() => launch(true)}>
                  <Server />
                  На сервер
                </button>
              )}
              {canJoin && server?.online && (
                <span className="live">
                  <Signal />
                  {server.playersOnline != null ? server.playersOnline + ' онлайн' : 'В сети'}
                  {server.latencyMs != null ? ' · ' + server.latencyMs + ' мс' : ''}
                </span>
              )}
            </div>
          </>
        )}
      </div>
    </section>
  )
}

type BriefProps = {
  p: PackView
  news: NewsItemView[]
  server?: ServerStatus
  canJoin: boolean
  pinging: boolean
  refresh: () => void
  copy: (text: string) => void
  folder: (sub: PackSubfolder) => void
  goNews: (id?: string) => void
  settings: () => void
  ram: number
  java: string
  ready: boolean
}
export function Brief({
  p,
  news,
  server,
  canJoin,
  pinging,
  refresh,
  copy,
  folder,
  goNews,
  settings,
  ram,
  java,
  ready
}: BriefProps) {
  const address = canJoin && p.server ? formatServerAddress(p.server.host, p.server.port) : ''
  return (
    <div className="brief">
      <div>
        <div className="line">
          <h2>Новости сборки</h2>
          <button className="link" onClick={() => goNews()}>
            Все новости <ArrowRight />
          </button>
        </div>
        {news.slice(0, 3).map((n) => (
          <button key={n.id} className="news-link" onClick={() => goNews(n.id)}>
            <time>{formatDateRu(n.date)}</time>
            <strong>{n.title}</strong>
            <ArrowUpRight />
          </button>
        ))}
        {!news.length && <p className="quiet">Новостей пока нет.</p>}
        <details className="about">
          <summary>О сборке</summary>
          <p>{p.description || p.summary}</p>
          <p>
            {p.source.official ? 'Официальный каталог' : 'Свой репозиторий'} · {p.source.repo}
          </p>
          <p>Рекомендуется {formatMemoryGb(p.recommendedMemoryMb)} памяти</p>
        </details>
      </div>
      <div className="brief-side">
        <div className="line">
          <h2>Параметры игры</h2>
          <button onClick={settings} className="link">
            Настроить <ArrowRight />
          </button>
        </div>
        <dl>
          <div>
            <dt>
              <Cpu />
              Память
            </dt>
            <dd>{formatMemoryGb(ram)}</dd>
          </div>
          <div>
            <dt>
              <HardDrive />
              Java
            </dt>
            <dd>{java}</dd>
          </div>
          <div title={p.lastPlayedAt ? new Date(p.lastPlayedAt).toLocaleString('ru-RU') : undefined}>
            <dt>
              <Clock />
              В игре
            </dt>
            <dd>{formatPlaytimeRu(p.playtimeSeconds ?? 0)}</dd>
          </div>
        </dl>
        {address && (
          <div className="server-box">
            <div className="line">
              <strong>
                <span className={server?.online ? 'up' : 'unknown'} />
                {pinging
                  ? 'Проверяем сервер'
                  : server?.online
                    ? 'Сервер в сети'
                    : server
                      ? 'Сервер недоступен'
                      : 'Статус неизвестен'}
              </strong>
              <button
                title="Проверить сервер"
                aria-label="Проверить сервер"
                disabled={pinging}
                onClick={refresh}
              >
                <RefreshCw className={pinging ? 'animate-spin' : ''} />
              </button>
            </div>
            <button className="address" title="Скопировать адрес" onClick={() => copy(address)}>
              {address}
              <Copy />
            </button>
          </div>
        )}
        {ready && (
          <div className="good">
            <CheckCircle2 />
            Проверки пройдены
          </div>
        )}
      </div>
      <div className="shortcuts">
        {(
          [
            ['root', 'Папка сборки'],
            ['mods', 'Моды'],
            ['saves', 'Миры'],
            ['screenshots', 'Снимки экрана'],
            ['logs', 'Логи']
          ] as const
        ).map(([dir, name]) => (
          <button className="thinBtn" key={dir} onClick={() => folder(dir)}>
            <FolderOpen />
            {name}
          </button>
        ))}
      </div>
    </div>
  )
}
