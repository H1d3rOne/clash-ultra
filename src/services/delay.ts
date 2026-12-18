import { listen } from '@tauri-apps/api/event'
import { delayProxyByName, type ProxyDelay } from 'tauri-plugin-mihomo-api'

import {
  cmdTestProxyDelay,
  cmdTestProxyDelayBatch,
  type ProxyDelayTestBatchItem,
} from '@/services/cmds'
import { debugLog } from '@/utils/debug'

const DELAY_BATCH_EVENT = 'ultra://proxy-delay-batch-item'

interface DelayBatchItemEvent {
  batchId: number
  proxyName: string
  result?: ProxyDelayTestBatchItem['result']
  error?: string | null
}

const hashKey = (name: string, group: string) => `${group ?? ''}::${name}`

// 后端把内核超时包装成 bail!("delay test timed out after ...")，
// 前端统一识别这类错误并按 Timeout（delay=0）展示，而不是 Error。
function isTimeoutError(error: unknown): boolean {
  if (typeof error === 'string') return /time\s*d?\s*out/i.test(error)
  if (error instanceof Error) return /time\s*d?\s*out/i.test(error.message)
  if (error && typeof error === 'object') {
    const message = (error as { message?: unknown }).message
    if (typeof message === 'string') return /time\s*d?\s*out/i.test(message)
  }
  return false
}

export interface DelayUpdate {
  delay: number
  elapsed?: number
  updatedAt: number
}

const CACHE_TTL = 30 * 60 * 1000

class DelayManager {
  private cache = new Map<string, DelayUpdate>()
  private urlMap = new Map<string, string>()

  // 每个节点的监听
  private listenerMap = new Map<string, (update: DelayUpdate) => void>()

  // 每个分组的监听
  private groupListenerMap = new Map<string, () => void>()

  private pendingItemUpdates = new Map<string, DelayUpdate[]>()
  private pendingGroupUpdates = new Set<string>()
  private itemFlushScheduled = false
  private groupFlushScheduled = false

  // 批量延迟测试：单调递增的批次号 + 当前活跃批次。重复点击会开启新批次，
  // 旧批次按 batchId 过滤掉，不会覆盖新批次的结果。
  private batchSeq = 0
  private activeBatchId = 0
  private batchListenerReady: Promise<() => void> | null = null

  private ensureBatchListener() {
    if (!this.batchListenerReady) {
      this.batchListenerReady = listen<DelayBatchItemEvent>(
        DELAY_BATCH_EVENT,
        ({ payload }) => {
          if (payload.batchId !== this.activeBatchId) return
          const group = this.batchGroupMap.get(payload.batchId)
          if (!group) return

          if (payload.result) {
            this.setDelay(payload.proxyName, group, payload.result.delay, {
              elapsed: payload.result.elapsedMs,
            })
          } else {
            this.setDelay(
              payload.proxyName,
              group,
              isTimeoutError(payload.error) ? 0 : 1e6,
            )
          }
          this.queueGroupNotification(group)
        },
      ).catch((error) => {
        this.batchListenerReady = null
        console.error('[DelayManager] 批量延迟事件监听失败', error)
        throw error
      })
    }
    return this.batchListenerReady
  }

  // batchId -> group，用于事件回调定位要更新的分组
  private batchGroupMap = new Map<number, string>()

  private scheduleOnNextFrame(run: () => void): void {
    if (typeof window !== 'undefined') {
      if (typeof window.requestAnimationFrame === 'function') {
        window.requestAnimationFrame(run)
        return
      }
      if (typeof window.setTimeout === 'function') {
        window.setTimeout(run, 0)
        return
      }
    }

    Promise.resolve().then(run)
  }

  private scheduleItemFlush() {
    if (this.itemFlushScheduled) return
    this.itemFlushScheduled = true

    this.scheduleOnNextFrame(() => {
      this.itemFlushScheduled = false
      const updates = this.pendingItemUpdates
      this.pendingItemUpdates = new Map()

      updates.forEach((queue, key) => {
        const listener = this.listenerMap.get(key)
        if (!listener) return

        queue.forEach((update) => {
          try {
            listener(update)
          } catch (error) {
            console.error(
              `[DelayManager] 通知节点延迟监听器失败: ${key}`,
              error,
            )
          }
        })
      })
    })
  }

  private scheduleGroupFlush() {
    if (this.groupFlushScheduled) return
    this.groupFlushScheduled = true

    this.scheduleOnNextFrame(() => {
      this.groupFlushScheduled = false
      const groups = this.pendingGroupUpdates
      this.pendingGroupUpdates = new Set()

      groups.forEach((group) => {
        const listener = this.groupListenerMap.get(group)
        if (!listener) return
        try {
          listener()
        } catch (error) {
          console.error(
            `[DelayManager] 通知分组延迟监听器失败: ${group}`,
            error,
          )
        }
      })
    })
  }

  private queueGroupNotification(group: string) {
    this.pendingGroupUpdates.add(group)
    this.scheduleGroupFlush()
  }

  setUrl(group: string, url: string) {
    debugLog(`[DelayManager] 设置测试URL，组: ${group}, URL: ${url}`)
    this.urlMap.set(group, url)
  }

  getUrl(group: string) {
    const url = this.urlMap.get(group)
    debugLog(
      `[DelayManager] 获取测试URL，组: ${group}, URL: ${url || '未设置'}`,
    )
    // 如果未设置URL，返回默认URL
    return url || 'https://www.google.com/generate_204'
  }

  setListener(
    name: string,
    group: string,
    listener: (update: DelayUpdate) => void,
  ) {
    const key = hashKey(name, group)
    this.listenerMap.set(key, listener)
  }

  removeListener(name: string, group: string) {
    const key = hashKey(name, group)
    this.listenerMap.delete(key)
  }

  setGroupListener(group: string, listener: () => void) {
    this.groupListenerMap.set(group, listener)
  }

  removeGroupListener(group: string) {
    this.groupListenerMap.delete(group)
  }

  setDelay(
    name: string,
    group: string,
    delay: number,
    meta?: { elapsed?: number },
  ): DelayUpdate {
    const key = hashKey(name, group)
    debugLog(
      `[DelayManager] 设置延迟，代理: ${name}, 组: ${group}, 延迟: ${delay}`,
    )
    const update: DelayUpdate = {
      delay,
      elapsed: meta?.elapsed,
      updatedAt: Date.now(),
    }

    this.cache.set(key, update)

    const queue = this.pendingItemUpdates.get(key)
    if (queue) {
      queue.push(update)
    } else {
      this.pendingItemUpdates.set(key, [update])
    }
    this.scheduleItemFlush()

    return update
  }

  /// 取某个节点在任意组里最近一次有效测速结果（供代理组编辑抽屉显示"上一波延迟"）。
  getLatestDelayByName(name: string): number | undefined {
    const target = name.trim()
    if (!target) return undefined
    let best: number | undefined
    let bestAt = 0
    const now = Date.now()
    for (const [key, entry] of this.cache) {
      const cachedName = key.slice(key.indexOf('::') + 2)
      if (cachedName !== target && !cachedName.endsWith(` - ${target}`))
        continue
      if (now - entry.updatedAt > CACHE_TTL) continue
      if (entry.delay <= 0 || entry.delay >= 1e6) continue
      if (entry.updatedAt > bestAt) {
        bestAt = entry.updatedAt
        best = entry.delay
      }
    }
    return best
  }

  getDelayUpdate(name: string, group: string) {
    const key = hashKey(name, group)
    const entry = this.cache.get(key)
    if (!entry) return undefined

    if (Date.now() - entry.updatedAt > CACHE_TTL) {
      this.cache.delete(key)
      return undefined
    }

    return { ...entry }
  }

  getDelay(name: string, group: string) {
    const update = this.getDelayUpdate(name, group)
    return update ? update.delay : -1
  }

  /// 暂时修复provider的节点延迟排序的问题
  getDelayFix(proxy: IProxyItem, group: string) {
    const update = this.getDelayUpdate(proxy.name, group)
    if (update && (update.delay >= 0 || update.delay === -2)) {
      return update.delay
    }

    // 添加 history 属性的安全检查
    if (proxy.history && proxy.history.length > 0) {
      // 0ms以error显示
      return proxy.history[proxy.history.length - 1].delay || 1e6
    }
    return -1
  }

  async checkDelay(
    name: string,
    group: string,
    timeout: number,
    profileUid?: string,
  ): Promise<DelayUpdate> {
    debugLog(
      `[DelayManager] 开始测试延迟，代理: ${name}, 组: ${group}, 超时: ${timeout}ms`,
    )

    // 先将状态设置为测试中
    this.setDelay(name, group, -2)

    const startTime = Date.now()

    try {
      const url = this.getUrl(group)
      debugLog(`[DelayManager] 调用API测试延迟，代理: ${name}, URL: ${url}`)

      if (profileUid) {
        const result = await cmdTestProxyDelay(name, url, timeout, profileUid)
        const elapsedTime = Date.now() - startTime
        if (elapsedTime < 500) {
          await new Promise((resolve) => setTimeout(resolve, 500 - elapsedTime))
        }

        return this.setDelay(name, group, result.delay, {
          elapsed: result.elapsedMs,
        })
      }

      let timedOut = false
      const timeoutPromise = new Promise<ProxyDelay>((resolve) => {
        setTimeout(() => {
          timedOut = true
          resolve({ delay: 0 })
        }, timeout)
      })

      // 恢复使用 mihomo 原生 delay API。临时 listener 方案会频繁 reload
      // 运行时配置，和测速入口互相影响，导致延迟/测速都不稳定。
      const result = await Promise.race([
        delayProxyByName(name, url, timeout),
        timeoutPromise,
      ])

      // 确保至少显示500ms的加载动画
      const elapsedTime = Date.now() - startTime
      if (elapsedTime < 500) {
        await new Promise((resolve) => setTimeout(resolve, 500 - elapsedTime))
      }

      const delay =
        timedOut || result.delay >= timeout
          ? 0
          : result.delay > 0
            ? result.delay
            : 1e6
      const elapsed = elapsedTime
      debugLog(`[DelayManager] 延迟测试完成，代理: ${name}, 结果: ${delay}ms`)

      return this.setDelay(name, group, delay, { elapsed })
    } catch (error) {
      // 确保至少显示500ms的加载动画
      await new Promise((resolve) => setTimeout(resolve, 500))
      console.error(`[DelayManager] 延迟测试出错，代理: ${name}`, error)
      const delay = isTimeoutError(error) ? 0 : 1e6
      const elapsed = Date.now() - startTime

      return this.setDelay(name, group, delay, { elapsed })
    }
  }

  async checkListDelay(
    nameList: string[],
    group: string,
    timeout: number,
    concurrency = 36,
    profileUid?: string,
  ) {
    debugLog(
      `[DelayManager] 批量测试延迟开始，组: ${group}, 数量: ${nameList.length}, 并发数: ${concurrency}`,
    )
    const names = Array.from(new Set(nameList.filter(Boolean)))
    // 设置正在延迟测试中
    names.forEach((name) => this.setDelay(name, group, -2))

    const startTime = Date.now()
    const listener = this.groupListenerMap.get(group)

    if (profileUid && names.length > 0) {
      // 每次点击都开启新批次；旧批次的结果（事件 + 最终聚合）都会被过滤掉
      const batchId = ++this.batchSeq
      this.activeBatchId = batchId
      this.batchGroupMap.set(batchId, group)

      try {
        await this.ensureBatchListener()
        const url = this.getUrl(group)
        const results = await cmdTestProxyDelayBatch(
          names,
          url,
          timeout,
          Math.min(concurrency, names.length, 20),
          profileUid,
          batchId,
        )
        // 事件已经逐个推送过结果；这里只补齐没有收到事件的节点（如批次中途被取消）
        // 且必须确认自己仍是活跃批次，否则不应覆盖新批次的进行中状态
        if (this.activeBatchId === batchId) {
          this.applyBatchDelayResults(results, group, names)
          if (listener) {
            this.queueGroupNotification(group)
          }
        }
      } catch (error) {
        console.error(`[DelayManager] 批量测试延迟出错，组: ${group}`, error)
        if (this.activeBatchId === batchId) {
          const delay = isTimeoutError(error) ? 0 : 1e6
          names.forEach((name) => this.setDelay(name, group, delay))
        }
      } finally {
        this.batchGroupMap.delete(batchId)
      }

      const totalTime = Date.now() - startTime
      debugLog(
        `[DelayManager] 批量测试延迟完成，组: ${group}, 批次: ${batchId}, 总耗时: ${totalTime}ms`,
      )
      return
    }

    let index = 0
    const actualConcurrency = Math.min(concurrency, names.length, 20)
    debugLog(`[DelayManager] 实际并发数: ${actualConcurrency}`)

    const help = async (): Promise<void> => {
      const currName = names[index++]
      if (!currName) return

      try {
        this.setDelay(currName, group, -2)

        if (index > 1) {
          await new Promise((resolve) =>
            setTimeout(resolve, Math.random() * 200),
          )
        }

        await this.checkDelay(currName, group, timeout)
        if (listener) {
          this.queueGroupNotification(group)
        }
      } catch (error) {
        console.error(
          `[DelayManager] 批量测试单个代理出错，代理: ${currName}`,
          error,
        )
        this.setDelay(currName, group, isTimeoutError(error) ? 0 : 1e6)
      }

      return help()
    }

    const promiseList: Promise<void>[] = []
    for (let i = 0; i < actualConcurrency; i++) {
      promiseList.push(help())
    }

    await Promise.all(promiseList)

    const totalTime = Date.now() - startTime
    debugLog(
      `[DelayManager] 批量测试延迟完成，组: ${group}, 总耗时: ${totalTime}ms`,
    )
  }

  private applyBatchDelayResults(
    results: ProxyDelayTestBatchItem[],
    group: string,
    names: string[],
  ) {
    const returned = new Set<string>()
    results.forEach((item) => {
      returned.add(item.proxyName)
      if (item.result) {
        this.setDelay(item.proxyName, group, item.result.delay, {
          elapsed: item.result.elapsedMs,
        })
        return
      }

      this.setDelay(item.proxyName, group, isTimeoutError(item.error) ? 0 : 1e6)
    })

    names.forEach((name) => {
      if (returned.has(name)) return
      this.setDelay(name, group, 1e6)
    })
  }

  formatDelay(delay: number, timeout = 10000) {
    if (delay === -1) return '-'
    if (delay === -2) return 'testing'
    if (delay === 0 || (delay >= timeout && delay <= 1e5)) return 'Timeout'
    if (delay > 1e5) return 'Error'
    return `${delay}`
  }

  formatDelayColor(delay: number, timeout = 10000) {
    if (delay < 0) return ''
    if (delay === 0 || delay >= timeout) return 'error.main'
    if (delay >= 10000) return 'error.main'
    if (delay >= 400) return 'warning.main'
    if (delay >= 250) return 'primary.main'
    return 'success.main'
  }
}

export default new DelayManager()
