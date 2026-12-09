import { useMemo } from 'react'
import type { Rule } from 'tauri-plugin-mihomo-api'

import { useVerge } from '@/hooks/use-app-config'
import { useRuntimeConfig } from '@/hooks/use-clash'
import { useProfiles } from '@/hooks/use-profiles'
import { useRulesData } from '@/providers/app-data-context'

export interface SourcedRule extends Rule {
  /** 规则所属订阅名（同一订阅只保留一份，不带端口名） */
  source: string
  /** 用于区分主订阅与其他订阅的着色 */
  sourceKind: 'main' | 'port'
  lineNo: number
}

/**
 * 聚合所有正在使用订阅的规则，按订阅去重，同一订阅只显示一份。
 *
 * 数据来源（两者都是后端合成后的最终规则，天然涵盖无规则订阅套模板、
 * 给订阅新增规则、用户补充规则等所有情况）：
 * - 顶层 rules（内核 /rules）= 主订阅规则
 * - 端口代理的 sub-rules = 绑定订阅的规则副本
 *
 * 去重键用订阅 uid 而非名字：main 侧取 current.uid，端口侧取
 * subscriptionUid。名字仅用于展示，统一从 profiles 的真实名解析，
 * 快照 subscriptionName 只作回退。这样改名/快照过期不会重复，
 * 不同订阅同名也不会被误合并。
 *
 * 映射链路：listener.rule -> 端口代理 id -> subscriptionUid -> 订阅名
 */
export const useAllRules = (shouldFetch: boolean = true): SourcedRule[] => {
  const { rules = [] } = useRulesData()
  const { data: runtimeConfig } = useRuntimeConfig(shouldFetch)
  const { verge } = useVerge()
  const { profiles, current } = useProfiles()

  return useMemo(() => {
    const result: SourcedRule[] = []
    /** 已显示的订阅 uid（无 uid 时用 listener key 兜底） */
    const seen = new Set<string>()

    // uid -> 真实订阅名（非快照）
    const uid2name = new Map<string, string>()
    for (const item of profiles?.items ?? []) {
      if (item?.uid) uid2name.set(item.uid, item.name?.trim() ?? '')
    }

    // 1. 顶层规则 = 主订阅（合成结果已含模板/用户补充/用户新增规则）
    const mainUid = current?.uid ?? ''
    const mainName = current?.name?.trim() ?? uid2name.get(mainUid) ?? ''
    rules.forEach((rule, index) => {
      result.push({
        ...rule,
        source: mainName,
        sourceKind: 'main',
        lineNo: index + 1,
      })
    })
    if (mainUid) seen.add(mainUid)

    const subRules = runtimeConfig?.['sub-rules']
    const listeners = runtimeConfig?.listeners
    const displayNames = runtimeConfig?.['x-ultra-proxy-display-names']
    const portProxies = verge?.port_proxies ?? []

    if (!subRules || !listeners) {
      return result
    }

    // 端口代理 id -> { uid, 快照名 }
    const proxyInfo = new Map<string, { uid: string; name: string }>()
    for (const proxy of portProxies) {
      if (!proxy.id) continue
      proxyInfo.set(proxy.id, {
        uid: proxy.subscriptionUid ?? '',
        name: proxy.subscriptionName?.trim() ?? '',
      })
    }

    // 2. 端口代理子规则：按订阅 uid 去重，同一订阅只保留一份
    for (const listener of listeners) {
      const ruleKey = (listener as { rule?: string }).rule
      if (!ruleKey) continue

      // listener.rule 形如 port-proxy-<portProxyId>
      const proxyId = ruleKey.startsWith('port-proxy-')
        ? ruleKey.slice('port-proxy-'.length)
        : ruleKey
      const info = proxyInfo.get(proxyId)
      const uid = info?.uid ?? ''
      // 名字统一取 profiles 真实名，快照仅作回退
      const source = (uid ? uid2name.get(uid) : '') || info?.name || ''
      // 有 uid 时用 uid 去重，避免改名后同一订阅显示两份；无 uid 时用 listener key
      const dedupeKey = uid || ruleKey
      if (seen.has(dedupeKey)) continue

      const ruleStrings = subRules[ruleKey]
      if (!Array.isArray(ruleStrings) || ruleStrings.length === 0) continue
      seen.add(dedupeKey)

      ruleStrings.forEach((raw, index) => {
        const parsed = parseRuleString(raw, displayNames)
        if (!parsed) return
        result.push({
          ...parsed,
          source,
          sourceKind: 'port',
          lineNo: index + 1,
        })
      })
    }

    return result
  }, [rules, runtimeConfig, verge, profiles, current])
}

/**
 * 解析 "TYPE,PAYLOAD,PROXY[,no-resolve]" 为 Rule 结构。
 * displayNames 是后端在加端口前缀时记录的「带前缀名 -> 原始名」精确映射：
 * 命中则把代理策略还原为订阅里定义的原始组名，未命中（如 DIRECT/REJECT）保持原样。
 */
const parseRuleString = (
  raw: string,
  displayNames?: Record<string, string>,
): Rule | null => {
  if (typeof raw !== 'string') return null
  const parts = raw.split(',').map((part) => part.trim())
  if (parts.length < 3) return null

  const [type, payload, proxy] = parts
  if (!type || payload === undefined || !proxy) return null

  return {
    type: type as Rule['type'],
    index: 0,
    payload,
    proxy: displayNames?.[proxy] ?? proxy,
    size: 0,
  }
}
