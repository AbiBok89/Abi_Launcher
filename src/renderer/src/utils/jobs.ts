import type { Result } from '@shared/types'

export type Job = { packKey: string; kind: 'check' | 'repair' | 'play' | 'install'; joinServer?: boolean }
export type QueueItem = Job & { id: number }
export const jobNames = { check: 'Проверка', repair: 'Восстановление', play: 'Запуск', install: 'Установка и обновление' }

type Pending = { item: QueueItem; start: () => void; cancel: () => void }

// One runtime writer at a time. Callers get the actual result of their own IPC
// command, including failures that occur before the first progress event.
export class JobQueue {
  private current?: QueueItem
  private sequence = 0
  private waiting: Pending[] = []
  constructor(private notify: (jobs: QueueItem[]) => void) {}
  private publish() { this.notify(this.waiting.map(x => x.item)) }
  private next() {
    if (this.current) { this.publish(); return }
    const first = this.waiting.shift()
    this.publish()
    if (first) {
      this.current = first.item
      first.start()
    }
  }
  cancel(id: number) {
    const index = this.waiting.findIndex(x => x.item.id === id)
    if (index < 0) return
    this.waiting.splice(index, 1)[0].cancel()
    this.publish()
  }
  has(key: string) {
    return this.current?.packKey === key || this.waiting.some(x => x.item.packKey === key)
  }
  run<T>(job: Job, invoke: () => Promise<Result<T>>): Promise<Result<T>> {
    if (this.has(job.packKey)) return Promise.resolve({ ok: false, error: {
      code: 'busy', title: 'Задача уже добавлена', message: 'Проверьте список загрузок.'
    } })
    const item = { ...job, id: ++this.sequence }
    return new Promise(resolve => {
      this.waiting.push({
        item,
        cancel: () => resolve({ ok: false, error: {
          code: 'cancelled', title: 'Задача отменена', message: 'Задача удалена из очереди.'
        } }),
        start: async () => {
          try {
            resolve(await invoke())
          } catch (error) {
            resolve({ ok: false, error: { code: 'unknown', title: 'Не удалось выполнить задачу', message: String(error) } })
          } finally {
            this.current = undefined
            this.next()
          }
        }
      })
      this.next()
    })
  }
}
