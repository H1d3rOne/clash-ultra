import { AddRounded, EditRounded } from '@mui/icons-material'
import { alpha, Box, IconButton, Tab, Tabs, Tooltip } from '@mui/material'
import yaml from 'js-yaml'
import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { useTranslation } from 'react-i18next'

import { BasePage } from '@/components/base'
import { ProviderButton } from '@/components/proxy/provider-button'
import { ProxyGroups } from '@/components/proxy/proxy-groups'
import { useVerge } from '@/hooks/use-app-config'
import { useListen } from '@/hooks/use-listen'
import { useProfiles } from '@/hooks/use-profiles'
import {
  useClashConfigData,
  useProxiesData,
} from '@/providers/app-data-context'
import { enhanceProfiles, patchProfile, readProfileFile } from '@/services/cmds'
import { queryClient } from '@/services/query-client'
import { UNIVERSAL_RECOMMENDED_RULE_TEMPLATE } from '@/utils/default-rule-template'

type RawProfileConfig = {
  proxies?: Array<string | { name?: string; type?: string; history?: any[] }>
  'proxy-providers'?: Record<string, unknown>
  'proxy-groups'?: Array<{
    name?: string
    type?: string
    now?: string
    proxies?: Array<string | { name?: string }>
    all?: Array<string | { name?: string }>
    use?: Array<string | { name?: string }>
    icon?: string
    url?: string
    testUrl?: string
  }>
  rules?: unknown[]
}

type RawGroupNode = string | { name?: string }
type RawProxyGroup = NonNullable<RawProfileConfig['proxy-groups']>[number]

type RawSeqConfig<T> = {
  prepend?: T[]
  append?: T[]
  delete?: unknown[]
}

type ProfileProxyView = {
  key: string
  type: 'profile'
  label: string
  profile: IProfileItem
}

type PortProxyView = {
  key: string
  type: 'port'
  label: string
  profile: IProfileItem
  portProxy: IVergePortProxy
  runtimePrefix: string
}

type ProxyView = ProfileProxyView | PortProxyView

const CLASH_MODE_SET = new Set(['rule', 'global', 'direct'])

const toProxyItem = (proxy: {
  name: string
  type?: string
  history?: any[]
}): IProxyItem =>
  ({
    name: proxy.name,
    type: proxy.type || 'Unknown',
    udp: false,
    xudp: false,
    tfo: false,
    mptcp: false,
    smux: false,
    history: proxy.history || [],
  }) as IProxyItem

const getNamedItemName = (item: unknown) => {
  if (typeof item === 'string') return item
  if (item && typeof item === 'object' && 'name' in item) {
    const name = (item as { name?: unknown }).name
    return typeof name === 'string' ? name : undefined
  }
  return undefined
}

const normalizeDeleteSeq = (input?: unknown): string[] => {
  if (!Array.isArray(input)) return []

  return Array.from(
    new Set(
      input
        .map(getNamedItemName)
        .filter((name): name is string => Boolean(name)),
    ),
  )
}

const applySequenceLayer = <T,>(
  items: T[] | undefined,
  seq?: RawSeqConfig<T> | null,
) => {
  const prepend = Array.isArray(seq?.prepend) ? seq.prepend : []
  const append = Array.isArray(seq?.append) ? seq.append : []
  const deleteSet = new Set(normalizeDeleteSeq(seq?.delete))
  const baseItems = Array.isArray(items) ? items : []

  return [
    ...prepend,
    ...baseItems.filter((item) => {
      const name = getNamedItemName(item)
      return !name || !deleteSet.has(name)
    }),
    ...append,
  ]
}

const expandStringList = (
  values: RawGroupNode[] | undefined,
  proxyNames: string[],
  providerNames: string[],
) => {
  if (!Array.isArray(values)) return values

  const expanded = values.flatMap((item) => {
    if (item === '__ALL_PROXIES__') return proxyNames
    if (item === '__ALL_PROXY_PROVIDERS__') return providerNames
    return [item]
  })

  return expanded.filter(
    (item): item is RawGroupNode =>
      item !== '__ALL_PROXIES__' && item !== '__ALL_PROXY_PROVIDERS__',
  )
}

const buildFallbackTemplateGroup = (
  proxyNames: string[],
  providerNames: string[],
): RawProxyGroup => ({
  name: '节点选择',
  type: 'select',
  ...(proxyNames.length ? { proxies: proxyNames } : {}),
  ...(providerNames.length ? { use: providerNames } : {}),
})

const expandTemplateGroups = (
  template: string | undefined,
  proxyNames: string[],
  providerNames: string[],
): RawProxyGroup[] => {
  try {
    const parsed = yaml.load(
      template?.trim() || UNIVERSAL_RECOMMENDED_RULE_TEMPLATE,
    ) as RawProfileConfig | null
    const groups = Array.isArray(parsed?.['proxy-groups'])
      ? parsed['proxy-groups']
      : []

    return groups.map((group) => ({
      ...group,
      proxies: expandStringList(group.proxies, proxyNames, providerNames),
      all: expandStringList(group.all, proxyNames, providerNames),
      use: expandStringList(group.use, proxyNames, providerNames),
    }))
  } catch {
    return [buildFallbackTemplateGroup(proxyNames, providerNames)]
  }
}

const isPlaceholderSingleGroupProfile = (parsed: RawProfileConfig) => {
  const rules = parsed.rules
  const rulesOk =
    Array.isArray(rules) &&
    rules.length === 1 &&
    String(rules[0]).trim() === 'MATCH,节点选择'
  if (!rulesOk) return false

  const groups = parsed['proxy-groups']
  if (!Array.isArray(groups) || groups.length !== 1) return false

  return groups[0]?.name === '节点选择' && groups[0]?.type === 'select'
}

const applyDefaultRuleTemplateForDisplay = (
  parsed: RawProfileConfig,
  template?: string,
) => {
  const hasRules = Array.isArray(parsed.rules) && parsed.rules.length > 0
  // 兼容旧版剪贴板导入：写死的「节点选择」单组 + 单条 MATCH 规则，
  // 本质上仍是纯节点配置，需展开完整默认规则模板。
  const placeholder = hasRules && isPlaceholderSingleGroupProfile(parsed)
  if (hasRules && !placeholder) return parsed

  const proxyNames = (parsed.proxies ?? [])
    .map(getNamedItemName)
    .filter((name): name is string => Boolean(name))
  const providerNames = Object.keys(parsed['proxy-providers'] ?? {})
  // 占位配置丢弃写死的单组（模板自带「节点选择」组），避免组名冲突后
  // 保留一个只有全部节点、没有自动选择/故障转移的旧组。
  const baseGroups =
    placeholder || !Array.isArray(parsed['proxy-groups'])
      ? []
      : parsed['proxy-groups']

  if (
    proxyNames.length === 0 &&
    providerNames.length === 0 &&
    baseGroups.length === 0
  ) {
    return parsed
  }

  const existing = new Set(
    baseGroups
      .map((group) => group.name)
      .filter((name): name is string => Boolean(name)),
  )
  const templateGroups = expandTemplateGroups(
    template,
    proxyNames,
    providerNames,
  )
  const mergedGroups = [...baseGroups]

  for (const group of templateGroups) {
    if (group.name && existing.has(group.name)) continue
    if (group.name) existing.add(group.name)
    mergedGroups.push(group)
  }

  return {
    ...parsed,
    'proxy-groups': mergedGroups,
  }
}

const parseProfileGroups = (parsed: RawProfileConfig): IProxyGroupItem[] => {
  const proxyMap = new Map<string, IProxyItem>()

  for (const proxy of parsed?.proxies ?? []) {
    const name = getNamedItemName(proxy)
    if (name) {
      proxyMap.set(
        name,
        toProxyItem(
          typeof proxy === 'string' ? { name } : ({ ...proxy, name } as any),
        ),
      )
    }
  }

  const groups = (parsed?.['proxy-groups'] ?? [])
    .map((group) => {
      const rawNodes = group.proxies ?? group.all ?? group.use ?? []
      const all = rawNodes
        .map((node) => (typeof node === 'string' ? node : node?.name))
        .filter((name): name is string => Boolean(name))
        .map((name) => proxyMap.get(name) ?? toProxyItem({ name }))

      if (!group.name || all.length === 0) return null

      return {
        name: group.name,
        type: group.type || 'Selector',
        udp: false,
        xudp: false,
        tfo: false,
        mptcp: false,
        smux: false,
        history: [],
        now: group.now || all[0]?.name || '',
        all,
        icon: group.icon,
        testUrl: group.testUrl || group.url,
      } as IProxyGroupItem
    })
    .filter((group): group is IProxyGroupItem => Boolean(group))

  // 通过「编辑节点」加到 proxies（含增强层）但没被任何 proxy-group 引用的节点，
  // 在节点页会完全消失（编辑节点面板只取 proxies，所以那边能看到）。
  // 把这些「孤儿节点」补进第一个 select 组，保证新加节点在节点页可见可选。
  const referenced = new Set<string>()
  for (const group of groups) {
    for (const node of group.all) {
      if (node?.name) referenced.add(node.name)
    }
  }
  const orphanNames = [...proxyMap.keys()].filter(
    (name) => !referenced.has(name),
  )
  if (orphanNames.length > 0) {
    const orphanNodes = orphanNames.map((name) => proxyMap.get(name)!)
    const target = groups.find((group) =>
      ['select', 'Selector'].includes(group.type),
    )
    if (target) {
      target.all = [...target.all, ...orphanNodes]
    } else {
      groups.unshift({
        name: '节点选择',
        type: 'select',
        udp: false,
        xudp: false,
        tfo: false,
        mptcp: false,
        smux: false,
        history: [],
        now: orphanNodes[0]?.name || '',
        all: orphanNodes,
        icon: undefined,
        testUrl: undefined,
      } as IProxyGroupItem)
    }
  }

  return groups
}

// 把订阅自身保存的 select 组选择（profile.selected）应用到静态解析的代理组，
// 让"预设节点"在节点页立即显示为选中态。仅处理 select 组且节点仍在组内。
const applySelectedToStaticGroups = (
  groups: IProxyGroupItem[],
  selected?: Array<{ name?: string; now?: string }>,
): IProxyGroupItem[] => {
  if (!selected?.length) return groups
  const selectedMap = new Map<string, string>()
  for (const entry of selected) {
    if (entry.name && entry.now) selectedMap.set(entry.name, entry.now)
  }
  if (!selectedMap.size) return groups

  return groups.map((group) => {
    if (!['select', 'Selector'].includes(group.type)) return group
    const savedNow = selectedMap.get(group.name)
    if (!savedNow || !group.all.some((node) => node.name === savedNow)) {
      return group
    }
    return { ...group, now: savedNow }
  })
}

const readSeqConfig = async <T,>(uid?: string) => {
  if (!uid) return null

  const content = await readProfileFile(uid)
  return yaml.load(content) as RawSeqConfig<T> | null
}

const readYamlConfig = async <T,>(uid?: string) => {
  if (!uid) return null

  const content = await readProfileFile(uid)
  return yaml.load(content) as T | null
}

const getPortProxyDisplayName = (portProxy: IVergePortProxy) =>
  portProxy.name?.trim() ||
  (portProxy.port ? String(portProxy.port) : portProxy.id || '端口代理')

const getPortProxyViewLabel = (
  profile: IProfileItem,
  portProxy: IVergePortProxy,
) => `${profile.name || profile.uid}(${getPortProxyDisplayName(portProxy)})`

const PROXY_ACTIVE_VIEW_STORAGE_KEY = 'proxy-active-view-key'

const ProxyPage = () => {
  const { t } = useTranslation()
  const { verge, mutateVerge, patchVerge } = useVerge()
  const { profiles } = useProfiles()
  const { proxies: proxiesData } = useProxiesData()
  const { clashConfig } = useClashConfigData()

  const profileItems = useMemo(() => profiles?.items ?? [], [profiles?.items])
  const currentProfileUid = profiles?.current ?? ''
  // 恢复上次手动选择的标签页；组件卸载重挂（切换菜单页）后仍保持
  const [storedActiveViewKey] = useState(() =>
    localStorage.getItem(PROXY_ACTIVE_VIEW_STORAGE_KEY),
  )
  const [activeViewKey, setActiveViewKey] = useState(
    () => storedActiveViewKey ?? '',
  )
  // 与 localStorage 恢复的标签页保持一致：已有记忆说明是上次手动选的，
  // 组件重挂后不能被 preferredViewKey（第一个订阅）覆盖。
  const manualViewSelectRef = useRef(storedActiveViewKey !== null)
  const [profileGroupsMap, setProfileGroupsMap] = useState<
    Record<string, IProxyGroupItem[]>
  >({})
  const [groupBuilderOpen, setGroupBuilderOpen] = useState(false)
  const [groupBuilderEditMode, setGroupBuilderEditMode] = useState(false)

  const normalizedMode = clashConfig?.mode?.toLowerCase()
  const currentMode =
    normalizedMode && CLASH_MODE_SET.has(normalizedMode)
      ? normalizedMode
      : 'rule'

  const enabledProfiles = useMemo(() => {
    const enabledUidSet = new Set(verge?.enabled_profile_uids ?? [])
    return profileItems.filter(
      (item) =>
        ['remote', 'local', 'combo'].includes(item.type ?? '') &&
        enabledUidSet.has(item.uid),
    )
  }, [profileItems, verge?.enabled_profile_uids])
  const enabledProfileUidSet = useMemo(
    () => new Set(enabledProfiles.map((item) => item.uid)),
    [enabledProfiles],
  )
  const isPortProxyModeActive =
    !verge?.enable_system_proxy && !verge?.enable_tun_mode
  const enabledPortProxies = useMemo(
    () =>
      (verge?.port_proxies ?? []).filter(
        (portProxy) =>
          portProxy.enabled !== false &&
          Boolean(portProxy.port) &&
          Boolean(portProxy.subscriptionUid),
      ),
    [verge?.port_proxies],
  )
  const portProxyViews = useMemo<PortProxyView[]>(() => {
    if (!isPortProxyModeActive) return []

    const profileMap = new Map(enabledProfiles.map((item) => [item.uid, item]))
    const activePortProxies = enabledPortProxies.filter((portProxy) =>
      profileMap.has(portProxy.subscriptionUid!),
    )
    const portProxyCountByProfileUid = new Map<string, number>()
    activePortProxies.forEach((portProxy) => {
      const uid = portProxy.subscriptionUid!
      portProxyCountByProfileUid.set(
        uid,
        (portProxyCountByProfileUid.get(uid) ?? 0) + 1,
      )
    })

    return activePortProxies.map((portProxy, index) => {
      const profile = profileMap.get(portProxy.subscriptionUid!)!
      const runtimeLabel = getPortProxyViewLabel(profile, portProxy)
      const portProxyCount = portProxyCountByProfileUid.get(profile.uid) ?? 0
      const label =
        portProxyCount > 1 ? runtimeLabel : profile.name || profile.uid
      return {
        key: `port:${portProxy.id || `${portProxy.port ?? index}`}`,
        type: 'port' as const,
        label,
        profile,
        portProxy,
        runtimePrefix: `${runtimeLabel} - `,
      }
    })
  }, [enabledPortProxies, enabledProfiles, isPortProxyModeActive])

  const portProxyViewsByProfileUid = useMemo(() => {
    const viewMap = new Map<string, PortProxyView[]>()
    portProxyViews.forEach((view) => {
      const views = viewMap.get(view.profile.uid) ?? []
      views.push(view)
      viewMap.set(view.profile.uid, views)
    })
    return viewMap
  }, [portProxyViews])

  const createProfileView = useCallback(
    (profile: IProfileItem): ProfileProxyView => ({
      key: `profile:${profile.uid}`,
      type: 'profile',
      label: profile.name || profile.uid,
      profile,
    }),
    [],
  )

  const profileViews = useMemo<ProfileProxyView[]>(
    () => enabledProfiles.map(createProfileView),
    [createProfileView, enabledProfiles],
  )

  const proxyViews = useMemo<ProxyView[]>(
    () =>
      enabledProfiles.flatMap<ProxyView>((profile) => {
        const portViews = portProxyViewsByProfileUid.get(profile.uid)
        return portViews?.length ? portViews : [createProfileView(profile)]
      }),
    [createProfileView, enabledProfiles, portProxyViewsByProfileUid],
  )
  const showProfileTabs = proxyViews.length > 1
  const runningProfileUid = verge?.enable_system_proxy
    ? verge.system_proxy_profile_uid
    : verge?.enable_tun_mode
      ? verge.tun_proxy_profile_uid
      : ''
  const effectiveRunningProfileUid = useMemo(() => {
    if (!verge?.enable_system_proxy && !verge?.enable_tun_mode) return ''
    if (runningProfileUid && enabledProfileUidSet.has(runningProfileUid)) {
      return runningProfileUid
    }
    if (currentProfileUid && enabledProfileUidSet.has(currentProfileUid)) {
      return currentProfileUid
    }
    return enabledProfiles[0]?.uid ?? ''
  }, [
    currentProfileUid,
    enabledProfileUidSet,
    enabledProfiles,
    runningProfileUid,
    verge?.enable_system_proxy,
    verge?.enable_tun_mode,
  ])
  const usedProfileUidSet = useMemo(() => {
    const usedUidSet = new Set<string>()

    if (isPortProxyModeActive) {
      for (const portProxy of verge?.port_proxies ?? []) {
        if (portProxy.enabled !== false && portProxy.subscriptionUid) {
          usedUidSet.add(portProxy.subscriptionUid)
        }
      }
      return usedUidSet
    }

    if (effectiveRunningProfileUid) {
      usedUidSet.add(effectiveRunningProfileUid)
    }

    return usedUidSet
  }, [effectiveRunningProfileUid, isPortProxyModeActive, verge?.port_proxies])
  const preferredViewKey = useMemo(() => {
    if (!showProfileTabs) return ''
    if (isPortProxyModeActive) {
      return proxyViews[0]?.key ?? ''
    }
    return (
      profileViews.find(
        (view) => view.profile.uid === effectiveRunningProfileUid,
      )?.key ??
      proxyViews[0]?.key ??
      ''
    )
  }, [
    profileViews,
    proxyViews,
    isPortProxyModeActive,
    effectiveRunningProfileUid,
    showProfileTabs,
  ])
  const activeViewExists = useMemo(
    () => proxyViews.some((item) => item.key === activeViewKey),
    [activeViewKey, proxyViews],
  )
  const effectiveActiveViewKey = showProfileTabs
    ? activeViewExists
      ? activeViewKey
      : preferredViewKey
    : proxyViews[0]?.key || ''
  const loadProfileGroups = useCallback(
    async (item: IProfileItem) => {
      try {
        const [content, proxiesSeq, groupsSeq, mergeConfig, globalMergeConfig] =
          await Promise.all([
            readProfileFile(item.uid),
            readSeqConfig<NonNullable<RawProfileConfig['proxies']>[number]>(
              item.option?.proxies,
            ).catch(() => null),
            readSeqConfig<
              NonNullable<RawProfileConfig['proxy-groups']>[number]
            >(item.option?.groups).catch(() => null),
            readYamlConfig<RawProfileConfig>(item.option?.merge).catch(
              () => null,
            ),
            readYamlConfig<RawProfileConfig>('Merge').catch(() => null),
          ])
        const parsed = (yaml.load(content) as RawProfileConfig | null) ?? {}
        const proxyProviders = Object.assign(
          {},
          parsed['proxy-providers'] ?? {},
          mergeConfig?.['proxy-providers'] ?? {},
          globalMergeConfig?.['proxy-providers'] ?? {},
        )
        const withProxyLayer = {
          ...parsed,
          'proxy-providers': proxyProviders,
          proxies: applySequenceLayer(parsed.proxies, proxiesSeq),
        }
        const withTemplate = applyDefaultRuleTemplateForDisplay(
          withProxyLayer,
          verge?.default_rule_template,
        )
        const effective = {
          ...withTemplate,
          'proxy-groups': applySequenceLayer(
            withTemplate['proxy-groups'],
            groupsSeq,
          ),
        }
        return applySelectedToStaticGroups(
          parseProfileGroups(effective),
          item.selected,
        )
      } catch (error) {
        console.error('Failed to read subscription profile:', item.uid, error)
        return []
      }
    },
    [verge?.default_rule_template],
  )

  useEffect(() => {
    const root = document.documentElement
    root.setAttribute('data-ultra-active-page', 'proxies')

    return () => {
      if (root.getAttribute('data-ultra-active-page') === 'proxies') {
        root.removeAttribute('data-ultra-active-page')
      }
    }
  }, [])

  useEffect(() => {
    // profiles 与 verge 都就绪后再判断，避免组件重挂时 verge 晚到，
    // enabledProfiles 为空导致 showProfileTabs=false 而误清刚恢复的标签页记忆
    if (!profiles || !verge) return

    if (!showProfileTabs) {
      manualViewSelectRef.current = false
      localStorage.removeItem(PROXY_ACTIVE_VIEW_STORAGE_KEY)
      // eslint-disable-next-line @eslint-react/set-state-in-effect
      setActiveViewKey('')
      return
    }

    if (!activeViewExists) {
      // 恢复的标签页已失效（订阅被删/端口代理变更），回退并清理记忆
      manualViewSelectRef.current = false
      localStorage.removeItem(PROXY_ACTIVE_VIEW_STORAGE_KEY)
      // eslint-disable-next-line @eslint-react/set-state-in-effect
      setActiveViewKey(preferredViewKey)
      return
    }

    if (!manualViewSelectRef.current && activeViewKey !== preferredViewKey) {
      setActiveViewKey(preferredViewKey)
    }
  }, [
    profiles,
    verge,
    activeViewExists,
    activeViewKey,
    preferredViewKey,
    showProfileTabs,
  ])

  const profileGroupsLoadIdRef = useRef(0)
  const reloadProfileGroups = useCallback(async () => {
    const loadId = ++profileGroupsLoadIdRef.current
    if (!showProfileTabs) {
      setProfileGroupsMap({})
      return
    }
    const entries = await Promise.all(
      enabledProfiles.map(async (item) => {
        if (item.uid === currentProfileUid) return [item.uid, []] as const
        return [item.uid, await loadProfileGroups(item)] as const
      }),
    )
    // 只接受最后一次加载结果，避免切走再切回时的在途请求覆盖新数据
    if (loadId === profileGroupsLoadIdRef.current) {
      setProfileGroupsMap(Object.fromEntries(entries))
    }
  }, [currentProfileUid, enabledProfiles, loadProfileGroups, showProfileTabs])

  useEffect(() => {
    void reloadProfileGroups()
  }, [reloadProfileGroups])

  // 订阅内容变更（编辑节点/规则/代理组保存）后静态解析的订阅 Tab 缓存
  // 不随 getProxies 变化，需显式重读：否则被端口代理使用的订阅加节点后，
  // 要切走订阅再切回才显示。两个事件都覆盖：
  // - profile-content-changed：前端保存后主动发，即时且自包含
  // - refresh-clash-config：后端内核重合成（订阅更新/切换等）时发
  const { addListener } = useListen()
  useEffect(() => {
    let disposed = false
    const unlisteners: Array<() => void> = []
    const onChanged = () => {
      if (!disposed) void reloadProfileGroups()
    }
    for (const event of [
      'ultra://profile-content-changed',
      'ultra://refresh-clash-config',
    ]) {
      addListener(event, onChanged)
        .then((fn) => {
          if (disposed) fn()
          else unlisteners.push(fn)
        })
        .catch((error) =>
          console.error('[Proxies] 监听配置刷新事件失败:', error),
        )
    }
    return () => {
      disposed = true
      unlisteners.forEach((fn) => fn())
    }
  }, [addListener, reloadProfileGroups])

  const activeView = proxyViews.find(
    (item) => item.key === effectiveActiveViewKey,
  )
  const activeProfile =
    activeView?.type === 'profile' ? activeView.profile : undefined
  const activePortView = activeView?.type === 'port' ? activeView : undefined
  const useRuntimeGroups =
    !showProfileTabs ||
    !activeView ||
    activeView.type === 'port' ||
    activeView.profile.uid === currentProfileUid
  // 非当前订阅、且未绑定端口代理的普通订阅 Tab：走静态解析 + 预设选择模式
  const presetModeActiveView =
    activeView?.type === 'profile' && !useRuntimeGroups ? activeView : undefined
  const overrideGroups = useMemo(() => {
    if (!activeView) return undefined
    if (activeView.type === 'port') {
      return (proxiesData?.groups ?? []).filter((group: IProxyGroupItem) =>
        group.name?.startsWith(activeView.runtimePrefix),
      )
    }
    if (useRuntimeGroups) return undefined
    return profileGroupsMap[activeView.profile.uid] ?? []
  }, [activeView, profileGroupsMap, proxiesData?.groups, useRuntimeGroups])
  // 代理组编辑抽屉用的延迟表：取自运行时节点上一次测速缓存（history 最后一条）。
  // 静态订阅视图里的节点是裸名，运行时节点名可能带订阅/端口前缀，因此两种名字都登记。
  const nodeDelayMap = useMemo(() => {
    const map = new Map<string, number>()
    for (const proxy of proxiesData?.proxies ?? []) {
      const name = String(proxy?.name ?? '').trim()
      if (!name) continue
      const history = proxy.history
      const last = history?.length
        ? history[history.length - 1]?.delay
        : undefined
      if (typeof last !== 'number' || last <= 0) continue
      map.set(name, last)
      // 去掉运行时前缀："订阅名(端口名) - xxx" / "订阅名 - xxx"
      const sep = name.lastIndexOf(' - ')
      if (sep >= 0) {
        const bare = name.slice(sep + 3).trim()
        if (bare && !map.has(bare)) map.set(bare, last)
      }
    }
    return map
  }, [proxiesData?.proxies])

  const getGroupDisplayName = useCallback(
    (groupName: string) => {
      if (activeView?.type !== 'port') return groupName
      if (!groupName.startsWith(activeView.runtimePrefix)) return groupName
      return groupName.slice(activeView.runtimePrefix.length) || groupName
    },
    [activeView],
  )
  const excludeRuntimeGroupPrefixes = useMemo(() => {
    if (
      !useRuntimeGroups ||
      !showProfileTabs ||
      !activeView ||
      activeView.type === 'port'
    ) {
      return []
    }

    const subscriptionPrefixes = enabledProfiles
      .filter((item) => item.uid !== activeView.profile.uid)
      .map((item) => item.name || item.uid)
      .filter(Boolean)
      .map((name) => `${name} - `)
    const portPrefixes = portProxyViews.map((view) => view.runtimePrefix)

    return [...subscriptionPrefixes, ...portPrefixes]
  }, [
    activeView,
    enabledProfiles,
    portProxyViews,
    showProfileTabs,
    useRuntimeGroups,
  ])
  const runtimeNodeScope = useMemo(() => {
    if (
      !useRuntimeGroups ||
      !showProfileTabs ||
      activeView?.type !== 'profile'
    ) {
      return undefined
    }

    const prefixes = [
      `${activeView.profile.name || activeView.profile.uid} - `,
      ...portProxyViews
        .filter((view) => view.profile.uid === activeView.profile.uid)
        .map((view) => view.runtimePrefix),
    ]
    return { prefixes, allowUnprefixed: true }
  }, [activeView, portProxyViews, showProfileTabs, useRuntimeGroups])
  const currentProfile = profileItems.find(
    (item) => item.uid === currentProfileUid,
  )
  // 端口视图也要拿到其绑定订阅 uid：删除节点时用「完整名优先」判断节点是否
  // 直接属于该订阅（端口视图节点名只有订阅级前缀，没有端口前缀）。
  const activeProfileForNodeAction = activePortView
    ? activePortView.profile
    : useRuntimeGroups
      ? (currentProfile ?? activeProfile)
      : activeProfile
  // 运行时视图（含端口视图）的节点名带订阅前缀，删除/导出要回到源头订阅文件。
  // 前缀表与内核命名规则一致：普通订阅 `{订阅名} - `，端口代理 `{订阅名}({端口名}) - `。
  // 按长度降序做最长匹配，避免一个订阅名是另一个前缀时误判。
  const nodeSourceResolver = useMemo(() => {
    if (!useRuntimeGroups || !currentProfileUid) return undefined

    // uid -> 增强层文件 uid（导入节点/代理组存放在这里，不在订阅主文件）
    const enhanceUidByProfile = new Map<string, string>()
    const groupsEnhanceUidByProfile = new Map<string, string>()
    for (const profile of enabledProfiles) {
      if (profile.option?.proxies) {
        enhanceUidByProfile.set(profile.uid, profile.option.proxies)
      }
      if (profile.option?.groups) {
        groupsEnhanceUidByProfile.set(profile.uid, profile.option.groups)
      }
    }

    const prefixes: Array<{ prefix: string; uid: string }> = []
    for (const view of portProxyViews) {
      prefixes.push({ prefix: view.runtimePrefix, uid: view.profile.uid })
    }
    for (const profile of enabledProfiles) {
      prefixes.push({
        prefix: `${profile.name || profile.uid} - `,
        uid: profile.uid,
      })
    }
    prefixes.sort((a, b) => b.prefix.length - a.prefix.length)

    const fallbackUid = activeView?.profile?.uid || currentProfileUid
    const resolve = (uid: string, rawName: string) => ({
      uid,
      rawName,
      proxiesEnhanceUid: enhanceUidByProfile.get(uid),
      groupsEnhanceUid: groupsEnhanceUidByProfile.get(uid),
    })
    return (runtimeName: string) => {
      for (const { prefix, uid } of prefixes) {
        if (runtimeName.startsWith(prefix)) {
          return resolve(uid, runtimeName.slice(prefix.length))
        }
      }
      // 无前缀的运行时节点属于当前视图订阅，名字即订阅文件里的裸名
      return resolve(fallbackUid, runtimeName)
    }
  }, [
    useRuntimeGroups,
    currentProfileUid,
    portProxyViews,
    enabledProfiles,
    activeView,
  ])
  // 组合订阅的节点是成员合成快照，删源头文件会在下次合成时被覆盖，暂不支持删除。
  const nodeDeleteDisabled = activeView?.profile?.type === 'combo'
  // 端口视图同样持有 profile，正在被端口代理使用的订阅也要能新增代理组。
  // 两种视图的 profile 都指向同一订阅，因此共用同一份 groups/proxies 增强层。
  const activeProfileForGroupBuilder =
    activeView?.profile ??
    (!showProfileTabs ? proxyViews[0]?.profile : undefined)
  const canBuildProxyGroup = Boolean(
    activeProfileForGroupBuilder?.option?.groups,
  )
  const groupBuilderDisabledReason = !activeProfileForGroupBuilder
    ? '请先切换到订阅 Tab'
    : !activeProfileForGroupBuilder.option?.groups
      ? '当前订阅缺少代理组增强层'
      : ''

  // 端口视图展示的是带运行时前缀的节点名，直接写进增强层会产生错误引用。
  // 传给抽屉前先把前缀去掉，保存时写入订阅原始节点名。
  const groupBuilderAvailableGroups = useMemo(() => {
    if (activeView?.type !== 'port') return undefined
    const prefix = activeView.runtimePrefix
    const stripPrefix = (name: string) =>
      name.startsWith(prefix) ? name.slice(prefix.length) : name
    const sourceGroups: IProxyGroupItem[] = overrideGroups ?? []
    return sourceGroups.map((group: IProxyGroupItem) => ({
      ...group,
      name: stripPrefix(group.name),
      all: (group.all ?? []).map((node: IProxyItem) => ({
        ...node,
        name: stripPrefix(node.name),
      })),
    }))
  }, [activeView, overrideGroups])

  const handleProfileContentChanged = useCallback(async () => {
    if (!activeProfileForNodeAction) return
    if (activeProfileForNodeAction.uid === currentProfileUid) return

    const groups = await loadProfileGroups(activeProfileForNodeAction)
    setProfileGroupsMap((prev) => ({
      ...prev,
      [activeProfileForNodeAction.uid]: groups,
    }))
  }, [activeProfileForNodeAction, currentProfileUid, loadProfileGroups])

  const handlePortViewProxySelected = useCallback(
    async (group: IProxyGroupItem, proxy: IProxyItem) => {
      if (activeView?.type !== 'port' || !group?.name || !proxy?.name) return

      const nextPortProxies = (verge?.port_proxies ?? []).map((item) => {
        const samePortProxy = activeView.portProxy.id
          ? item.id === activeView.portProxy.id
          : item.port === activeView.portProxy.port &&
            item.name === activeView.portProxy.name
        if (!samePortProxy) return item

        const selected = [...(item.selected ?? [])]
        const selectedIndex = selected.findIndex(
          (entry) => entry.name === group.name,
        )
        const nextSelected = { name: group.name, now: proxy.name }
        if (selectedIndex >= 0) {
          selected[selectedIndex] = nextSelected
        } else {
          selected.push(nextSelected)
        }

        return { ...item, selected }
      })

      mutateVerge((prev) =>
        prev ? { ...prev, port_proxies: nextPortProxies } : prev,
      )
      await patchVerge({ port_proxies: nextPortProxies })
    },
    [activeView, mutateVerge, patchVerge, verge?.port_proxies],
  )

  // 未绑定端口代理的订阅 Tab：预设节点到该订阅自身的 selected，
  // 不调用内核 API。该订阅将来被激活或绑到端口代理时由后端注入到 select 组。
  const handlePresetProxySelected = useCallback(
    async (group: IProxyGroupItem, proxy: IProxyItem) => {
      if (
        presetModeActiveView?.type !== 'profile' ||
        !group?.name ||
        !proxy?.name
      ) {
        return
      }
      const uid = presetModeActiveView.profile.uid
      const profile = profileItems.find((item) => item.uid === uid)
      if (!profile) return

      const selected = [...(profile.selected ?? [])]
      const selectedIndex = selected.findIndex(
        (entry) => entry.name === group.name,
      )
      const nextSelected = { name: group.name, now: proxy.name }
      if (selectedIndex >= 0) {
        selected[selectedIndex] = nextSelected
      } else {
        selected.push(nextSelected)
      }

      await patchProfile(uid, { selected })
      queryClient.setQueryData<IProfilesConfig>(['getProfiles'], (prev) =>
        prev
          ? {
              ...prev,
              items: prev.items?.map((item) =>
                item.uid === uid ? { ...item, selected } : item,
              ),
            }
          : prev,
      )
      // 立即更新当前静态组的选中态，避免等待重新解析
      setProfileGroupsMap((prev) => ({
        ...prev,
        [uid]: (prev[uid] ?? []).map((item) =>
          item.name === group.name ? { ...item, now: proxy.name } : item,
        ),
      }))
    },
    [presetModeActiveView, profileItems],
  )

  const handleGroupBuilderSaved = useCallback(async () => {
    if (!activeProfileForGroupBuilder) return

    const uid = activeProfileForGroupBuilder.uid
    // 正在被系统/TUN 代理或端口代理应用的订阅要立即重建运行时配置，
    // 端口代理模式下新增的代理组才能带上对应前缀出现在内核中。
    if (uid === currentProfileUid || usedProfileUidSet.has(uid)) {
      await enhanceProfiles()
    }

    if (uid === currentProfileUid) return

    const groups = await loadProfileGroups(activeProfileForGroupBuilder)
    setProfileGroupsMap((prev) => ({
      ...prev,
      [uid]: groups,
    }))
  }, [
    activeProfileForGroupBuilder,
    currentProfileUid,
    loadProfileGroups,
    usedProfileUidSet,
  ])

  return (
    <BasePage
      full
      className="proxies-page-shell"
      contentStyle={{ height: '100%' }}
      title={t('layout.components.navigation.tabs.proxies')}
      header={
        <Box sx={{ display: 'flex', alignItems: 'center', gap: 1 }}>
          <Tooltip
            title={
              canBuildProxyGroup
                ? '给当前订阅 Tab 新增代理组'
                : groupBuilderDisabledReason
            }
          >
            <span>
              <IconButton
                size="small"
                aria-label="新增代理组"
                disabled={!canBuildProxyGroup}
                onClick={() => {
                  setGroupBuilderEditMode(false)
                  setGroupBuilderOpen(true)
                }}
              >
                <AddRounded />
              </IconButton>
            </span>
          </Tooltip>
          <Tooltip
            title={
              canBuildProxyGroup
                ? '选择并编辑当前订阅的代理组节点'
                : groupBuilderDisabledReason
            }
          >
            <span>
              <IconButton
                size="small"
                aria-label="编辑代理组"
                disabled={!canBuildProxyGroup}
                onClick={() => {
                  setGroupBuilderEditMode(true)
                  setGroupBuilderOpen(true)
                }}
              >
                <EditRounded />
              </IconButton>
            </span>
          </Tooltip>
          <ProviderButton />
        </Box>
      }
    >
      <Box sx={{ height: '100%', display: 'flex', flexDirection: 'column' }}>
        {showProfileTabs && (
          <Box sx={{ px: 1, pt: 0.5, pb: 0.5 }}>
            <Tabs
              value={effectiveActiveViewKey}
              onChange={(_, value) => {
                manualViewSelectRef.current = true
                localStorage.setItem(PROXY_ACTIVE_VIEW_STORAGE_KEY, value)
                setActiveViewKey(value)
              }}
              variant="scrollable"
              scrollButtons="auto"
            >
              {proxyViews.map((item) => {
                const isProfileUsed = usedProfileUidSet.has(item.profile.uid)

                return (
                  <Tab
                    key={item.key}
                    value={item.key}
                    label={item.label}
                    sx={(theme) => {
                      const isDark = theme.palette.mode === 'dark'
                      const success = theme.palette.success.main
                      const successLight = theme.palette.success.light

                      return {
                        position: 'relative',
                        mx: 0.25,
                        borderRadius: '999px',
                        transition:
                          'background 160ms ease, box-shadow 160ms ease',
                        ...(isProfileUsed
                          ? {
                              border: `1px solid ${alpha(success, isDark ? 0.48 : 0.38)}`,
                              color: `${success} !important`,
                              fontWeight: 800,
                              background: `linear-gradient(135deg, ${alpha(success, isDark ? 0.24 : 0.14)}, ${alpha(successLight, isDark ? 0.1 : 0.08)})`,
                              boxShadow: `0 8px 20px ${alpha(success, 0.12)}`,
                            }
                          : {}),
                        '&.Mui-selected': {
                          ...(isProfileUsed
                            ? {
                                color: `${success} !important`,
                                background: `linear-gradient(135deg, ${alpha(success, isDark ? 0.32 : 0.2)}, ${alpha(successLight, isDark ? 0.14 : 0.12)})`,
                                boxShadow: `0 10px 24px ${alpha(success, 0.2)}`,
                              }
                            : {}),
                        },
                        '&&:hover': isProfileUsed
                          ? {
                              borderColor: alpha(success, isDark ? 0.7 : 0.6),
                              background: `linear-gradient(135deg, ${alpha(success, isDark ? 0.44 : 0.32)}, ${alpha(successLight, isDark ? 0.24 : 0.18)})`,
                              boxShadow: `0 12px 28px ${alpha(success, isDark ? 0.28 : 0.2)}`,
                            }
                          : {
                              backgroundColor: alpha(
                                theme.palette.primary.main,
                                isDark ? 0.18 : 0.12,
                              ),
                            },
                        ...(isProfileUsed
                          ? {
                              '&::after': {
                                content: '""',
                                position: 'absolute',
                                left: '50%',
                                bottom: 4,
                                width: 6,
                                height: 6,
                                borderRadius: '50%',
                                transform: 'translateX(-50%)',
                                backgroundColor: success,
                                boxShadow: `0 0 10px ${alpha(success, 0.9)}`,
                              },
                            }
                          : {}),
                      }
                    }}
                  />
                )
              })}
            </Tabs>
          </Box>
        )}
        <Box sx={{ flex: 1, minHeight: 0 }}>
          <ProxyGroups
            key={showProfileTabs ? activeView?.key : 'runtime'}
            mode={currentMode}
            overrideGroups={overrideGroups}
            excludeRuntimeGroupPrefixes={excludeRuntimeGroupPrefixes}
            runtimeNodeScope={runtimeNodeScope}
            getGroupDisplayName={getGroupDisplayName}
            sortProfileUid={
              activePortView?.portProxy.id
                ? activePortView.profile.uid
                : activeProfileForNodeAction?.uid
            }
            sortPortId={activePortView?.portProxy.id}
            profileUid={activeProfileForNodeAction?.uid}
            resolveNodeSource={nodeSourceResolver}
            nodeDeleteDisabled={nodeDeleteDisabled}
            readOnly={false}
            skipSelectionSave={
              activeView?.type === 'port' || Boolean(presetModeActiveView)
            }
            presetMode={Boolean(presetModeActiveView)}
            groupBuilderOpen={groupBuilderOpen}
            groupBuilderProfile={activeProfileForGroupBuilder}
            groupBuilderAvailableGroups={groupBuilderAvailableGroups}
            nodeDelayMap={nodeDelayMap}
            onGroupBuilderClose={() => setGroupBuilderOpen(false)}
            onGroupBuilderSaved={handleGroupBuilderSaved}
            onProxySelected={
              activeView?.type === 'port'
                ? handlePortViewProxySelected
                : presetModeActiveView
                  ? handlePresetProxySelected
                  : undefined
            }
            onProfileContentChanged={handleProfileContentChanged}
            groupBuilderEditMode={groupBuilderEditMode}
          />
        </Box>
      </Box>
    </BasePage>
  )
}

export default ProxyPage
