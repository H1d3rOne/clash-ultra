import { ExpandMoreRounded } from '@mui/icons-material'
import {
  Alert,
  Box,
  Chip,
  Drawer,
  IconButton,
  Menu,
  MenuItem,
  Snackbar,
  Typography,
} from '@mui/material'
import { useTheme } from '@mui/material/styles'
import { useQuery } from '@tanstack/react-query'
import { defaultRangeExtractor, useVirtualizer } from '@tanstack/react-virtual'
import { writeText } from '@tauri-apps/plugin-clipboard-manager'
import { useLockFn } from 'ahooks'
import yaml from 'js-yaml'
import {
  type Key,
  type MouseEvent,
  type MouseEvent as ReactMouseEvent,
  type RefObject,
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from 'react'
import { useTranslation } from 'react-i18next'
import { useLocation } from 'react-router'
import { delayGroup, healthcheckProxyProvider } from 'tauri-plugin-mihomo-api'

import { BaseEmpty } from '@/components/base'
import { useVerge } from '@/hooks/use-app-config'
import { useProxySelection } from '@/hooks/use-proxy-selection'
import { useVisibility } from '@/hooks/use-visibility'
import { useProxiesData } from '@/providers/app-data-context'
import {
  calcuProxies,
  readProfileFile,
  saveNodeSortPreference,
  saveProfileFile,
  updateProxyChainConfigInRuntime,
} from '@/services/cmds'
import delayManager from '@/services/delay'
import { showNotice } from '@/services/notice-service'
import speedManager from '@/services/speed'
import { debugLog } from '@/utils/debug'
import { proxiesToShareText } from '@/utils/uri-serializer'

import { ScrollTopButton } from '../layout/scroll-top-button'

import { SORT_KEYS } from './node-sort-preference'
import { ProxyChain } from './proxy-chain'
import { ProxyGroupBuilderDrawer } from './proxy-group-builder-drawer'
import {
  DEFAULT_HOVER_DELAY,
  ProxyGroupNavigator,
} from './proxy-group-navigator'
import { ProxyRender } from './proxy-render'
import type { HeadState } from './use-head-state'
import { type IRenderItem, useRenderList } from './use-render-list'

function useStableCallback<T extends (...args: any[]) => any>(fn: T): T {
  const ref = useRef(fn)
  ref.current = fn
  return useCallback((...args: Parameters<T>) => ref.current(...args), []) as T
}

interface Props {
  mode: string
  isChainMode?: boolean
  chainConfigData?: string | null
  overrideGroups?: IProxyGroupItem[]
  excludeRuntimeGroupPrefixes?: string[]
  /** 运行时组只显示属于当前订阅范围的节点，处理 include-all 跨订阅展开 */
  runtimeNodeScope?: { prefixes: string[]; allowUnprefixed: boolean }
  getGroupDisplayName?: (groupName: string) => string
  sortProfileUid?: string
  sortPortId?: string
  profileUid?: string
  /** 按运行时节点名反查其源头订阅 uid、订阅文件内的裸节点名，以及 proxies 增强层 uid */
  resolveNodeSource?: (runtimeName: string) =>
    | {
        uid: string
        rawName: string
        proxiesEnhanceUid?: string
        groupsEnhanceUid?: string
      }
    | undefined
  /** 组合订阅等场景下禁用删除（快照会被重新合成覆盖） */
  nodeDeleteDisabled?: boolean
  readOnly?: boolean
  skipSelectionSave?: boolean
  /** 预设模式：点击节点只记录到订阅自身，不调用内核运行时 API */
  presetMode?: boolean
  chainLayout?: 'inline' | 'drawer'
  onProxySelected?: (
    group: IProxyGroupItem,
    proxy: IProxyItem,
  ) => void | Promise<void>
  groupBuilderOpen?: boolean
  groupBuilderProfile?: IProfileItem
  /** 端口视图下已去掉运行时前缀的代理组，用于写入订阅增强层 */
  groupBuilderAvailableGroups?: IProxyGroupItem[]
  /** 节点名 -> 上一次测速延迟，供代理组编辑抽屉展示 */
  nodeDelayMap?: Map<string, number>
  /** 编辑代理组模式：在抽屉内下拉选择要编辑的组 */
  groupBuilderEditMode?: boolean
  onGroupBuilderClose?: () => void
  onGroupBuilderSaved?: (groupName: string) => void | Promise<void>
  onProfileContentChanged?: () => void | Promise<void>
}

interface ProxyChainItem {
  id: string
  name: string
  type?: string
  delay?: number
}

type ProfileConfigForNodeAction = Record<string, any> & {
  proxies?: Array<Record<string, any>>
  'proxy-groups'?: Array<Record<string, any>>
  rules?: any[]
  'sub-rules'?: Record<string, any>
}

const PRESET_PROXY_NAMES = [
  'DIRECT',
  'REJECT',
  'REJECT-DROP',
  'PASS',
  'COMPATIBLE',
]
const PRESET_PROXY_NAME_SET = new Set(PRESET_PROXY_NAMES)

const getProxyName = (item: unknown) => {
  if (typeof item === 'string') return item
  if (item && typeof item === 'object' && 'name' in item) {
    const name = (item as { name?: unknown }).name
    return typeof name === 'string' ? name : undefined
  }
  return undefined
}

const replaceRuleTarget = (
  rule: unknown,
  deletedNames: Set<string>,
): unknown => {
  if (typeof rule !== 'string') return rule

  const parts = rule.split(',')
  if (parts.length < 2) return rule

  const targetIndex =
    parts.length >= 3 && parts[parts.length - 1]?.trim() === 'no-resolve'
      ? parts.length - 2
      : parts.length - 1
  const target = parts[targetIndex]?.trim()
  if (!target || !deletedNames.has(target)) return rule

  parts[targetIndex] = 'DIRECT'
  return parts.join(',')
}

const removeNodesFromProfileConfig = (
  config: ProfileConfigForNodeAction,
  nodeNames: string[],
) => {
  const requestedNames = Array.from(
    new Set(nodeNames.filter((name) => !PRESET_PROXY_NAME_SET.has(name))),
  )
  const requestedNameSet = new Set(requestedNames)
  const proxies = Array.isArray(config.proxies) ? config.proxies : []
  const deletedNames = new Set<string>()

  config.proxies = proxies.filter((proxy) => {
    const name = getProxyName(proxy)
    if (name && requestedNameSet.has(name)) {
      deletedNames.add(name)
      return false
    }
    return true
  })

  if (deletedNames.size === 0) {
    return {
      deletedNames: [] as string[],
      missingNames: requestedNames,
    }
  }

  const updateProxyNameList = (list: unknown) => {
    if (!Array.isArray(list)) return list

    const next = list.filter((item) => {
      const name = getProxyName(item)
      return !name || !deletedNames.has(name)
    })

    return next.length > 0 ? next : ['DIRECT']
  }

  if (Array.isArray(config['proxy-groups'])) {
    config['proxy-groups'] = config['proxy-groups'].map((group) => {
      if (!group || typeof group !== 'object') return group
      const nextGroup = { ...group }

      if (Array.isArray(nextGroup.proxies)) {
        nextGroup.proxies = updateProxyNameList(nextGroup.proxies)
      }
      if (Array.isArray(nextGroup.all)) {
        nextGroup.all = updateProxyNameList(nextGroup.all)
      }
      if (
        typeof nextGroup.now === 'string' &&
        deletedNames.has(nextGroup.now)
      ) {
        const firstName = getProxyName(nextGroup.proxies?.[0])
        nextGroup.now = firstName ?? 'DIRECT'
      }

      return nextGroup
    })
  }

  if (Array.isArray(config.rules)) {
    config.rules = config.rules.map((rule) =>
      replaceRuleTarget(rule, deletedNames),
    )
  }

  if (config['sub-rules'] && typeof config['sub-rules'] === 'object') {
    config['sub-rules'] = Object.fromEntries(
      Object.entries(config['sub-rules']).map(([name, rules]) => [
        name,
        Array.isArray(rules)
          ? rules.map((rule) => replaceRuleTarget(rule, deletedNames))
          : rules,
      ]),
    )
  }

  if (Array.isArray(config.proxies)) {
    config.proxies = config.proxies.map((proxy) => {
      if (
        proxy &&
        typeof proxy === 'object' &&
        typeof proxy['dialer-proxy'] === 'string' &&
        deletedNames.has(proxy['dialer-proxy'])
      ) {
        const nextProxy = { ...proxy }
        delete nextProxy['dialer-proxy']
        return nextProxy
      }
      return proxy
    })
  }

  return {
    deletedNames: Array.from(deletedNames),
    missingNames: requestedNames.filter((name) => !deletedNames.has(name)),
  }
}

// 从 proxies 增强层（{prepend, append, delete}）里移除指定节点。
// 增强层节点既可能在 prepend/append 中，也可能已在 delete 列表里；返回实际移除的数量。
const removeNodesFromProxySeq = (
  seq: Record<string, any>,
  rawNames: Set<string>,
) => {
  let removed = 0
  for (const key of ['prepend', 'append'] as const) {
    if (!Array.isArray(seq[key])) continue
    const next = seq[key].filter((proxy: unknown) => {
      const name = getProxyName(proxy)
      if (name && rawNames.has(name)) {
        removed += 1
        return false
      }
      return true
    })
    seq[key] = next
  }
  return removed
}

export const ProxyGroups = (props: Props) => {
  const { t } = useTranslation()
  const { pathname } = useLocation()
  const {
    mode,
    isChainMode = false,
    chainConfigData,
    overrideGroups,
    excludeRuntimeGroupPrefixes,
    runtimeNodeScope,
    getGroupDisplayName,
    sortProfileUid,
    sortPortId,
    profileUid,
    resolveNodeSource,
    nodeDeleteDisabled = false,
    readOnly = false,
    skipSelectionSave = false,
    presetMode = false,
    chainLayout = 'drawer',
    groupBuilderOpen = false,
    groupBuilderProfile,
    groupBuilderAvailableGroups,
    nodeDelayMap,
    groupBuilderEditMode = false,
    onGroupBuilderClose,
    onGroupBuilderSaved,
    onProxySelected,
    onProfileContentChanged,
  } = props
  const pageVisible = useVisibility()
  const { verge } = useVerge()
  const lightweightOptimizations =
    verge?.enable_ui_lightweight_optimizations ?? true
  const pollingEnabled =
    !overrideGroups && (lightweightOptimizations ? pageVisible : true)

  // Drive polling on the shared TQ cache; data is read via granular context below.
  // UI lightweight mode pauses it while the app window is hidden to avoid background IPC and render churn.
  useQuery({
    queryKey: ['getProxies'],
    queryFn: calcuProxies,
    refetchInterval: pollingEnabled ? 3000 : false,
    refetchIntervalInBackground: !lightweightOptimizations,
    staleTime: 1500,
    gcTime: 60_000,
    refetchOnWindowFocus: false,
    refetchOnReconnect: false,
    enabled: pollingEnabled,
  })

  const [proxyChain, setProxyChain] = useState<ProxyChainItem[]>(() => {
    try {
      const saved = localStorage.getItem('proxy-chain-items')
      if (saved) {
        return JSON.parse(saved)
      }
    } catch {
      // ignore
    }
    return []
  })
  const [selectedGroup, setSelectedGroup] = useState<string | null>(null)

  useEffect(() => {
    if (proxyChain.length > 0) {
      localStorage.setItem('proxy-chain-items', JSON.stringify(proxyChain))
    } else {
      localStorage.removeItem('proxy-chain-items')
    }
  }, [proxyChain])
  const [ruleMenuAnchor, setRuleMenuAnchor] = useState<null | HTMLElement>(null)
  const [duplicateWarning, setDuplicateWarning] = useState<{
    open: boolean
    message: string
  }>({ open: false, message: '' })
  const [selectedNodeNames, setSelectedNodeNames] = useState<
    Record<string, string[]>
  >({})
  const lastSelectedNodeRef = useRef<Record<string, string>>({})

  const { proxies: proxiesData } = useProxiesData()
  const shouldFilterRuntimeGroups =
    !overrideGroups && Boolean(excludeRuntimeGroupPrefixes?.length)
  const groups = useMemo(() => {
    const sourceGroups = overrideGroups ?? proxiesData?.groups
    if (!sourceGroups) return sourceGroups
    if (!shouldFilterRuntimeGroups) return sourceGroups
    const excludedPrefixes = excludeRuntimeGroupPrefixes ?? []

    return sourceGroups.filter((group: IProxyGroupItem) => {
      const name = group?.name ?? ''
      return !excludedPrefixes.some((prefix) => name.startsWith(prefix))
    })
  }, [
    excludeRuntimeGroupPrefixes,
    overrideGroups,
    proxiesData?.groups,
    shouldFilterRuntimeGroups,
  ])
  const renderOverrideGroups = useMemo(() => {
    const sourceGroups = shouldFilterRuntimeGroups ? groups : overrideGroups
    if (!sourceGroups) return sourceGroups
    if (!runtimeNodeScope) return sourceGroups

    const isInScope = (name: string) => {
      if (runtimeNodeScope.prefixes.some((prefix) => name.startsWith(prefix))) {
        return true
      }
      return runtimeNodeScope.allowUnprefixed && !name.includes(' - ')
    }

    return sourceGroups.map((group: IProxyGroupItem) => {
      const all = (group.all ?? []).filter((proxy: IProxyItem) =>
        isInScope(proxy.name),
      )
      const now = all.some((proxy: IProxyItem) => proxy.name === group.now)
        ? group.now
        : (all[0]?.name ?? '')
      return { ...group, all, now }
    })
  }, [groups, overrideGroups, runtimeNodeScope, shouldFilterRuntimeGroups])
  const availableGroups = useMemo(() => {
    if (!groups) return []
    // 在链式代理模式下，仅显示支持选择节点的 Selector 代理组
    return isChainMode
      ? groups.filter((g: any) => g.type === 'Selector')
      : groups
  }, [groups, isChainMode])

  const defaultRuleGroup = useMemo(() => {
    if (isChainMode && mode === 'rule' && availableGroups.length > 0) {
      return availableGroups[0].name
    }
    return null
  }, [availableGroups, isChainMode, mode])

  const activeSelectedGroup = useMemo(
    () => selectedGroup ?? defaultRuleGroup,
    [selectedGroup, defaultRuleGroup],
  )

  const { renderList, onProxies, onHeadState } = useRenderList(
    mode,
    isChainMode,
    activeSelectedGroup,
    renderOverrideGroups,
    sortProfileUid,
    sortPortId,
  )

  const onUserHeadState = useCallback(
    (group: string, patch: Partial<HeadState>) => {
      if (sortProfileUid && patch.sortType !== undefined) {
        void saveNodeSortPreference(
          sortProfileUid,
          sortPortId,
          group,
          SORT_KEYS[patch.sortType],
        ).catch((error) => showNotice.error(error))
        return
      }
      onHeadState(group, patch)
    },
    [sortProfileUid, sortPortId, onHeadState],
  )

  const getGroupHeadState = useCallback(
    (groupName: string) => {
      const headItem = renderList.find(
        (item) => item.type === 1 && item.group?.name === groupName,
      )
      return headItem?.headState
    },
    [renderList],
  )

  // 速度更新（含单节点测速）后，若处于速度排序则触发列表重新排序
  const speedGroupNamesKey = useMemo(
    () =>
      renderList
        .filter((item) => item.type === 1)
        .map((item) => item.group?.name)
        .filter(Boolean)
        .join('\u0000'),
    [renderList],
  )
  useEffect(() => {
    const groups = speedGroupNamesKey ? speedGroupNamesKey.split('\u0000') : []
    const makeListener = (groupName: string) => () => {
      const headState = getGroupHeadState(groupName)
      if (headState?.sortType === 3) {
        onHeadState(groupName, { sortType: headState.sortType })
      }
    }
    const listeners = groups.map((g) => {
      const listener = makeListener(g)
      speedManager.setGroupListener(g, listener)
      return { g, listener }
    })
    return () => {
      listeners.forEach(({ g }) => speedManager.removeGroupListener(g))
    }
  }, [speedGroupNamesKey, getGroupHeadState, onHeadState])

  // 统代理选择
  const { handleProxyGroupChange } = useProxySelection({
    onSuccess: () => {
      onProxies()
    },
    onError: (error) => {
      console.error('代理切换失败', error)
      onProxies()
    },
  })

  const timeout = verge?.default_latency_timeout || 10000
  const speedTestTimeout = speedManager.normalizeTimeout(
    verge?.default_speed_test_timeout,
  )
  const speedTestConcurrency = speedManager.normalizeConcurrency(
    verge?.default_speed_test_concurrency,
  )

  const getSelectedNodeNames = useCallback(
    (groupName: string) => selectedNodeNames[groupName] ?? [],
    [selectedNodeNames],
  )

  const getSelectedNodeCount = useCallback(
    (groupName: string) => getSelectedNodeNames(groupName).length,
    [getSelectedNodeNames],
  )

  const isNodeMultiSelected = useCallback(
    (groupName: string, nodeName: string) =>
      getSelectedNodeNames(groupName).includes(nodeName),
    [getSelectedNodeNames],
  )

  const clearSelectedNodes = useCallback((groupName: string) => {
    setSelectedNodeNames((prev) => {
      const next = { ...prev }
      delete next[groupName]
      return next
    })
    delete lastSelectedNodeRef.current[groupName]
  }, [])

  const selectSingleNode = useCallback(
    (groupName: string, nodeName: string) => {
      setSelectedNodeNames((prev) => ({ ...prev, [groupName]: [nodeName] }))
      lastSelectedNodeRef.current[groupName] = nodeName
    },
    [],
  )

  const getRenderedNodeNames = useCallback(
    (groupName: string) => {
      const names = renderList
        .filter(
          (item) =>
            item.group?.name === groupName &&
            (item.type === 2 || item.type === 4),
        )
        .flatMap((item) =>
          item.type === 4
            ? (item.proxyCol ?? []).map((proxy) => proxy.name)
            : item.proxy?.name
              ? [item.proxy.name]
              : [],
        )
        .filter((name): name is string => Boolean(name))
      return Array.from(new Set(names))
    },
    [renderList],
  )

  const toggleNodeSelection = useCallback(
    (
      groupName: string,
      nodeName: string,
      event?: ReactMouseEvent<HTMLDivElement>,
    ) => {
      setSelectedNodeNames((prev) => {
        const current = prev[groupName] ?? []
        if (event?.shiftKey) {
          const renderedNames = getRenderedNodeNames(groupName)
          const anchorName = lastSelectedNodeRef.current[groupName] ?? nodeName
          const anchorIndex = renderedNames.indexOf(anchorName)
          const targetIndex = renderedNames.indexOf(nodeName)

          if (anchorIndex >= 0 && targetIndex >= 0) {
            const [start, end] =
              anchorIndex <= targetIndex
                ? [anchorIndex, targetIndex]
                : [targetIndex, anchorIndex]
            const rangeNames = renderedNames.slice(start, end + 1)
            const next = Array.from(new Set([...current, ...rangeNames]))
            return { ...prev, [groupName]: next }
          }
        }

        const next = current.includes(nodeName)
          ? current.filter((name) => name !== nodeName)
          : [...current, nodeName]
        lastSelectedNodeRef.current[groupName] = nodeName
        return { ...prev, [groupName]: next }
      })
    },
    [getRenderedNodeNames],
  )

  const parentRef = useRef<HTMLDivElement>(null)
  const scrollPositionRef = useRef<Record<string, number>>({})
  const scrollTopRef = useRef(0)
  const showScrollTopRef = useRef(false)
  const activeStickyIndexRef = useRef<number | null>(null)
  const restoredScrollKeyRef = useRef<string | null>(null)
  const [showScrollTop, setShowScrollTop] = useState(false)
  const scrollPositionKey = useMemo(
    () =>
      isChainMode
        ? `${mode}:chain:${activeSelectedGroup ?? 'all'}`
        : `${mode}:normal`,
    [activeSelectedGroup, isChainMode, mode],
  )
  const stickyGroupIndexes = useMemo(
    () =>
      renderList.flatMap((item, index) =>
        item.type === 0 && !item.group.hidden ? [index] : [],
      ),
    [renderList],
  )

  const rangeExtractor = useCallback(
    (range: Parameters<typeof defaultRangeExtractor>[0]) => {
      let activeStickyIndex: number | undefined
      for (let i = stickyGroupIndexes.length - 1; i >= 0; i -= 1) {
        const index = stickyGroupIndexes[i]
        if (index <= range.startIndex) {
          activeStickyIndex = index
          break
        }
      }
      activeStickyIndexRef.current = activeStickyIndex ?? null

      const indexes = defaultRangeExtractor(range)
      return activeStickyIndex == null || indexes.includes(activeStickyIndex)
        ? indexes
        : [activeStickyIndex, ...indexes]
    },
    [stickyGroupIndexes],
  )

  const virtualizer = useVirtualizer({
    count: renderList.length,
    getScrollElement: () => parentRef.current,
    estimateSize: () => 56,
    overscan: 8,
    getItemKey: (index) => renderList[index]?.key ?? index,
    rangeExtractor,
  })
  const virtualItems = virtualizer.getVirtualItems()
  const activeStickyIndex = activeStickyIndexRef.current

  // 从 localStorage 恢复滚动位置
  useLayoutEffect(() => {
    if (renderList.length === 0) return
    const node = parentRef.current
    if (!node) return
    if (
      restoredScrollKeyRef.current === scrollPositionKey &&
      node.scrollTop === scrollTopRef.current
    ) {
      return
    }

    try {
      const savedPositions = localStorage.getItem('proxy-scroll-positions')
      if (savedPositions) {
        const positions = JSON.parse(savedPositions)
        scrollPositionRef.current = positions
        const savedPosition = positions[scrollPositionKey]

        if (savedPosition !== undefined) {
          node.scrollTop = savedPosition
          scrollTopRef.current = savedPosition
          const nextShowScrollTop = savedPosition > 100
          showScrollTopRef.current = nextShowScrollTop
          queueMicrotask(() => setShowScrollTop(nextShowScrollTop))
        }
      }
    } catch (e) {
      console.error('Error restoring scroll position:', e)
    }
    restoredScrollKeyRef.current = scrollPositionKey
  }, [pathname, renderList.length, scrollPositionKey])

  // 改为使用节流函数保存滚动位置
  const saveScrollPosition = useCallback(
    (scrollTop: number) => {
      try {
        scrollPositionRef.current[scrollPositionKey] = scrollTop
        localStorage.setItem(
          'proxy-scroll-positions',
          JSON.stringify(scrollPositionRef.current),
        )
      } catch (e) {
        console.error('Error saving scroll position:', e)
      }
    },
    [scrollPositionKey],
  )

  const saveScrollPositionThrottled = useMemo(
    () => throttle(saveScrollPosition, 500),
    [saveScrollPosition],
  )

  const handleScroll = useCallback(
    (event: Event) => {
      const target = event.target as HTMLElement | null
      const nextScrollTop = target?.scrollTop ?? 0
      const nextShowScrollTop = nextScrollTop > 100
      scrollTopRef.current = nextScrollTop

      if (showScrollTopRef.current !== nextShowScrollTop) {
        showScrollTopRef.current = nextShowScrollTop
        setShowScrollTop(nextShowScrollTop)
      }

      saveScrollPositionThrottled(nextScrollTop)
    },
    [saveScrollPositionThrottled],
  )

  // 添加和清理滚动事件监听器
  useEffect(() => {
    const node = parentRef.current
    if (!node) return

    const listener = handleScroll as EventListener
    const options: AddEventListenerOptions = { passive: true }

    node.addEventListener('scroll', listener, options)

    return () => {
      if (restoredScrollKeyRef.current === scrollPositionKey) {
        saveScrollPosition(scrollTopRef.current)
      }
      node.removeEventListener('scroll', listener, options)
    }
  }, [handleScroll, saveScrollPosition, scrollPositionKey])

  // 滚动到顶部
  const scrollToTop = useCallback(() => {
    parentRef.current?.scrollTo?.({
      top: 0,
      behavior: 'smooth',
    })
    scrollTopRef.current = 0
    saveScrollPosition(0)
  }, [saveScrollPosition])

  // 关闭重复节点警告
  const handleCloseDuplicateWarning = useCallback(() => {
    setDuplicateWarning({ open: false, message: '' })
  }, [])

  const currentGroup = useMemo(() => {
    if (!activeSelectedGroup) return null
    return (
      availableGroups.find(
        (group: any) => group.name === activeSelectedGroup,
      ) ?? null
    )
  }, [activeSelectedGroup, availableGroups])

  // 处理代理组选择菜单
  const handleGroupMenuOpen = (event: React.MouseEvent<HTMLElement>) => {
    setRuleMenuAnchor(event.currentTarget)
  }

  const handleGroupMenuClose = () => {
    setRuleMenuAnchor(null)
  }

  const handleGroupSelect = (groupName: string) => {
    setSelectedGroup(groupName)
    handleGroupMenuClose()

    if (isChainMode && mode === 'rule') {
      updateProxyChainConfigInRuntime(null)
      localStorage.removeItem('proxy-chain-group')
      localStorage.removeItem('proxy-chain-exit-node')
      localStorage.removeItem('proxy-chain-items')
      setProxyChain([])
    }
  }

  const handleChangeProxy = useCallback(
    (group: IProxyGroupItem, proxy: IProxyItem) => {
      if (readOnly) return

      if (isChainMode) {
        // 使用函数式更新来避免状态延迟问题
        setProxyChain((prev) => {
          // 检查是否已经存在相同名称的代理，防止重复添加
          if (prev.some((item) => item.name === proxy.name)) {
            const warningMessage = t('proxies.page.chain.duplicateNode')
            setDuplicateWarning({
              open: true,
              message: warningMessage,
            })
            return prev // 返回原来的状态，不做任何更改
          }

          // 安全获取延迟数据，如果没有延迟数据则设为 undefined
          const delay =
            proxy.history && proxy.history.length > 0
              ? proxy.history[proxy.history.length - 1].delay
              : undefined

          const chainItem: ProxyChainItem = {
            id: `${proxy.name}_${Date.now()}`,
            name: proxy.name,
            type: proxy.type,
            delay: delay,
          }

          return [...prev, chainItem]
        })
        return
      }

      const selectableTypes = presetMode
        ? ['Selector', 'URLTest', 'Fallback', 'select', 'url-test', 'fallback']
        : ['Selector', 'URLTest', 'Fallback']
      if (!selectableTypes.includes(group.type)) return

      // 预设模式：该订阅的配置未加载进内核运行时，只记录选择到订阅自身，
      // 不调用内核 API（否则会误改当前订阅的节点）。
      if (!presetMode) {
        handleProxyGroupChange(group, proxy, skipSelectionSave)
      }
      if (onProxySelected) {
        void Promise.resolve(onProxySelected(group, proxy)).catch((error) => {
          showNotice.error(error)
        })
      }
    },
    [
      handleProxyGroupChange,
      isChainMode,
      onProxySelected,
      presetMode,
      readOnly,
      skipSelectionSave,
      t,
    ],
  )

  const getNodeActionTargetNames = useCallback(
    (groupName: string, nodeName: string, useSelectedBatch: boolean) => {
      const selectedNames = useSelectedBatch
        ? getSelectedNodeNames(groupName)
        : []
      const targetNames = selectedNames.length > 0 ? selectedNames : [nodeName]

      return Array.from(new Set(targetNames.filter(Boolean)))
    },
    [getSelectedNodeNames],
  )

  const readProfileConfigForNodeAction = useCallback(async (uid: string) => {
    if (!uid) {
      throw new Error('未找到目标订阅配置，无法操作节点')
    }

    const content = await readProfileFile(uid)
    const parsed = yaml.load(content)
    if (!parsed || typeof parsed !== 'object' || Array.isArray(parsed)) {
      throw new Error('目标订阅配置不是有效的 YAML 对象')
    }

    return parsed as ProfileConfigForNodeAction
  }, [])

  // 运行时视图（含端口视图）的节点名带订阅前缀，删除/导出必须回到源头订阅文件。
  // 按源头 uid 分组，值为订阅文件内的裸节点名 + 该订阅 proxies 增强层 uid。
  // 解析不到时回退到旧的 profileUid 单文件逻辑。
  // exactNamesInView 是当前视图订阅（主文件 + 增强层）里的完整节点名：命中时说明该
  // 名字本身就是订阅里的原名（如组合筛选里的 `verified.yaml - xxx`），优先归属当前视图。
  type ActionTargetGroup = {
    rawNames: string[]
    enhanceUid?: string
    groupsEnhanceUid?: string
  }
  const resolveActionTargets = useCallback(
    async (runtimeNames: string[]) => {
      const grouped = new Map<string, ActionTargetGroup>()
      const addTarget = (
        uid: string,
        rawName: string,
        enhanceUid?: string,
        groupsEnhanceUid?: string,
      ) => {
        const entry = grouped.get(uid) ?? {
          rawNames: [],
          enhanceUid,
          groupsEnhanceUid,
        }
        entry.rawNames.push(rawName)
        if (enhanceUid) entry.enhanceUid = enhanceUid
        if (groupsEnhanceUid) entry.groupsEnhanceUid = groupsEnhanceUid
        grouped.set(uid, entry)
      }

      // 增强层 uid 兜底：静态视图（非当前订阅 Tab）下 resolveNodeSource 为 undefined，
      // 此时用当前视图订阅自身的 option.proxies / option.groups，否则删除/导出只会
      // 查订阅主文件，漏掉存放在增强层里的导入节点。
      const fallbackProxiesEnhanceUid =
        profileUid && groupBuilderProfile?.uid === profileUid
          ? groupBuilderProfile.option?.proxies
          : undefined
      const fallbackGroupsEnhanceUid =
        profileUid && groupBuilderProfile?.uid === profileUid
          ? groupBuilderProfile.option?.groups
          : undefined
      const proxiesEnhanceOf = (name: string) =>
        resolveNodeSource?.(name)?.proxiesEnhanceUid ??
        fallbackProxiesEnhanceUid
      const groupsEnhanceOf = (name: string) =>
        resolveNodeSource?.(name)?.groupsEnhanceUid ?? fallbackGroupsEnhanceUid

      let exactNamesInView: Set<string> | undefined
      if (profileUid) {
        try {
          const viewConfig = await readProfileConfigForNodeAction(profileUid)
          const names = new Set(
            (Array.isArray(viewConfig.proxies) ? viewConfig.proxies : [])
              .map((proxy) => getProxyName(proxy))
              .filter((name): name is string => Boolean(name)),
          )
          // 当前视图订阅的增强层节点也算"完整名命中"
          const enhanceUid = proxiesEnhanceOf(runtimeNames[0] ?? '')
          if (enhanceUid) {
            try {
              const seq = await readProfileConfigForNodeAction(enhanceUid)
              for (const key of ['prepend', 'append'] as const) {
                for (const proxy of Array.isArray(seq?.[key]) ? seq[key] : []) {
                  const name = getProxyName(proxy)
                  if (name) names.add(name)
                }
              }
            } catch {
              // 增强层读取失败时忽略，仅用主文件名判断
            }
          }
          exactNamesInView = names
        } catch {
          exactNamesInView = undefined
        }
      }

      // 层次1根治：读每个目标订阅的节点名集合，确认解析出的裸名确实存在于
      // 订阅文件（主文件 + 增强层）。若不存在（如带前缀名没被正确去掉），
      // 尝试用订阅名前缀去裸名再校验，避免删除/导出落到错误的名字上。
      const profileNodeNames = new Map<string, Set<string>>()
      const getProfileNodeNames = async (
        uid: string,
        enhanceUid?: string,
      ): Promise<Set<string>> => {
        const cacheKey = `${uid}|${enhanceUid ?? ''}`
        let set = profileNodeNames.get(cacheKey)
        if (set) return set
        set = new Set<string>()
        try {
          const cfg = await readProfileConfigForNodeAction(uid)
          for (const proxy of Array.isArray(cfg.proxies) ? cfg.proxies : []) {
            const n = getProxyName(proxy)
            if (n) set.add(n)
          }
          if (enhanceUid) {
            const seq = await readProfileConfigForNodeAction(enhanceUid)
            for (const key of ['prepend', 'append'] as const) {
              for (const proxy of Array.isArray(seq?.[key]) ? seq[key] : []) {
                const n = getProxyName(proxy)
                if (n) set.add(n)
              }
            }
          }
        } catch {
          // 读取失败时保留空集合，交给后续兜底
        }
        profileNodeNames.set(cacheKey, set)
        return set
      }

      for (const name of runtimeNames) {
        // 每个名字先取 resolver 结果：源头 uid + 裸名 + 增强层 uid
        const source = resolveNodeSource?.(name)
        if (exactNamesInView?.has(name)) {
          // 完整名命中当前视图文件/增强层：名字本身就是原名，rawName 用完整名
          if (profileUid) {
            addTarget(
              profileUid,
              name,
              proxiesEnhanceOf(name),
              groupsEnhanceOf(name),
            )
          }
          continue
        }
        if (source?.uid && source.rawName) {
          let rawName = source.rawName
          const names = await getProfileNodeNames(
            source.uid,
            source.proxiesEnhanceUid,
          )
          if (names.size > 0 && !names.has(rawName)) {
            // 解析出的名字在订阅里不存在：用节点名集合反查，找形如
            // "xxx - {裸名}" / "xxx(p) - {裸名}" 的前缀名，取其中的裸名。
            const candidate = Array.from(names).find((n) =>
              rawName.endsWith(` - ${n}`),
            )
            if (candidate) rawName = candidate
          }
          addTarget(
            source.uid,
            rawName,
            source.proxiesEnhanceUid,
            source.groupsEnhanceUid,
          )
        } else if (profileUid) {
          addTarget(
            profileUid,
            name,
            proxiesEnhanceOf(name),
            groupsEnhanceOf(name),
          )
        }
      }
      return grouped
    },
    [
      profileUid,
      resolveNodeSource,
      readProfileConfigForNodeAction,
      groupBuilderProfile,
    ],
  )

  const writeClipboardText = useCallback(async (text: string) => {
    try {
      await writeText(text)
    } catch (error) {
      console.warn('[ProxyGroups] Tauri clipboard write failed:', error)
      await navigator.clipboard.writeText(text)
    }
  }, [])

  const handleExportNodes = useStableCallback(
    useLockFn(
      async (
        groupName: string,
        nodeName: string,
        useSelectedBatch: boolean,
      ) => {
        try {
          const targetNames = getNodeActionTargetNames(
            groupName,
            nodeName,
            useSelectedBatch,
          ).filter((name) => !PRESET_PROXY_NAME_SET.has(name))
          if (targetNames.length === 0) {
            showNotice.error('没有可导出的节点')
            return
          }

          const targetsByUid = await resolveActionTargets(targetNames)
          if (targetsByUid.size === 0) {
            showNotice.error('未找到节点所属的源头订阅，无法导出')
            return
          }

          const exportProxies: Record<string, any>[] = []
          for (const [uid, group] of targetsByUid) {
            const { rawNames, enhanceUid } = group
            const config = await readProfileConfigForNodeAction(uid)
            const proxyMap = new Map(
              (Array.isArray(config.proxies) ? config.proxies : [])
                .map((proxy) => [getProxyName(proxy), proxy] as const)
                .filter(
                  (entry): entry is readonly [string, Record<string, any>] =>
                    Boolean(entry[0]),
                ),
            )
            // 增强层节点定义也纳入导出查找
            if (enhanceUid) {
              try {
                const seq = await readProfileConfigForNodeAction(enhanceUid)
                for (const key of ['prepend', 'append'] as const) {
                  for (const proxy of Array.isArray(seq?.[key])
                    ? seq[key]
                    : []) {
                    const name = getProxyName(proxy)
                    if (name) proxyMap.set(name, proxy)
                  }
                }
              } catch {
                // 忽略增强层读取失败
              }
            }
            for (const rawName of rawNames) {
              const proxy = proxyMap.get(rawName)
              if (proxy) exportProxies.push(proxy)
            }
          }

          if (exportProxies.length === 0) {
            showNotice.error('未在源头订阅配置中找到可导出的节点')
            return
          }

          const { text, exported } = proxiesToShareText(exportProxies)
          if (exported === 0) {
            showNotice.error('所选节点没有可用的分享链接格式')
            return
          }

          await writeClipboardText(text)
          const skipped = targetNames.length - exported
          showNotice.success(
            `已导出 ${exported} 个节点链接到剪贴板${
              skipped > 0 ? `，${skipped} 个节点未导出` : ''
            }`,
          )
        } catch (error) {
          showNotice.error(error)
        }
      },
    ),
  )

  const handleDeleteNodes = useStableCallback(
    useLockFn(
      async (
        groupName: string,
        nodeName: string,
        useSelectedBatch: boolean,
      ) => {
        try {
          const targetNames = getNodeActionTargetNames(
            groupName,
            nodeName,
            useSelectedBatch,
          )
          if (targetNames.length === 0) {
            showNotice.error('没有可删除的节点')
            return
          }

          const targetsByUid = await resolveActionTargets(targetNames)
          if (targetsByUid.size === 0) {
            showNotice.error('未找到节点所属的源头订阅，无法删除')
            return
          }

          let deletedCount = 0
          const removedNames = new Set<string>()
          for (const [uid, group] of targetsByUid) {
            const { rawNames, enhanceUid } = group
            const config = await readProfileConfigForNodeAction(uid)
            const { deletedNames } = removeNodesFromProfileConfig(
              config,
              rawNames,
            )

            // 增强层里的导入节点（如 append 里的节点）不在主文件 proxies 中，
            // 需单独从增强层移除，否则永远删不掉。
            let enhanceRemoved = 0
            if (enhanceUid) {
              try {
                const seq = await readProfileConfigForNodeAction(enhanceUid)
                enhanceRemoved = removeNodesFromProxySeq(seq, new Set(rawNames))
                if (enhanceRemoved > 0) {
                  await saveProfileFile(
                    enhanceUid,
                    yaml.dump(seq, { lineWidth: -1, noRefs: true }),
                  )
                }
              } catch {
                // 增强层处理失败不影响主文件删除结果
              }
            }

            if (deletedNames.length === 0 && enhanceRemoved === 0) continue

            // 只有主文件确实删掉了节点才保存主文件；增强层节点只在增强层里，
            // 主文件未变化就跳过保存，避免多余的文件校验（多次串行校验会让 UI 卡顿）。
            if (deletedNames.length > 0) {
              const nextContent = yaml.dump(config, {
                lineWidth: -1,
                noRefs: true,
              })
              const success = await saveProfileFile(uid, nextContent)
              if (!success) {
                showNotice.error('节点删除失败，订阅配置校验未通过')
                return
              }
            }
            deletedCount += Math.max(deletedNames.length, enhanceRemoved)
            for (const name of rawNames) {
              if (
                deletedNames.includes(name) ||
                (enhanceRemoved > 0 && enhanceUid)
              ) {
                removedNames.add(name)
              }
            }
          }

          if (deletedCount === 0) {
            showNotice.error('未在源头订阅配置中找到可删除的节点')
            return
          }

          // 删除节点后同步清理当前视图组增强层里对这些节点的引用，避免悬空引用
          // 导致静态视图刷新时卡死 / 显示 Unknown。
          const groupsUid = groupBuilderProfile?.option?.groups
          if (groupsUid && removedNames.size > 0) {
            try {
              const gseq = await readProfileConfigForNodeAction(groupsUid)
              let changed = false
              for (const key of ['prepend', 'append'] as const) {
                const list = gseq?.[key]
                if (!Array.isArray(list)) continue
                gseq[key] = list.map((grp: unknown) => {
                  if (!grp || typeof grp !== 'object') return grp
                  const g = grp as Record<string, unknown>
                  if (!Array.isArray(g.proxies)) return grp
                  const next = g.proxies.filter(
                    (n) => !removedNames.has(getProxyName(n) ?? String(n)),
                  )
                  if (next.length !== g.proxies.length) {
                    changed = true
                    return { ...g, proxies: next }
                  }
                  return grp
                })
              }
              if (changed) {
                await saveProfileFile(
                  groupsUid,
                  yaml.dump(gseq, { lineWidth: -1, noRefs: true }),
                )
              }
            } catch {
              // 组引用清理失败不影响节点本身已删除的结果
            }
          }

          clearSelectedNodes(groupName)
          // 当前订阅静态视图只需刷新本订阅的组缓存；发送全局事件会让页面
          // 再次并发重载所有订阅组，重复做同一批文件读取，容易造成 UI 卡顿。
          await onProfileContentChanged?.()
          if (!presetMode) await onProxies()
          showNotice.success(`已删除 ${deletedCount} 个节点`)
        } catch (error) {
          showNotice.error(error)
        }
      },
    ),
  )

  // 仅从代理组移除节点：改「组所属订阅」的组增强层，不删除订阅里的节点定义。
  const handleRemoveFromGroup = useStableCallback(
    useLockFn(
      async (
        groupName: string,
        nodeName: string,
        useSelectedBatch: boolean,
      ) => {
        try {
          // 组增强层由「组所属订阅」决定（不是节点所属订阅），否则组里混入
          // 跨订阅节点时会改错订阅的组文件。
          const groupsUid = groupBuilderProfile?.option?.groups
          if (!groupsUid) {
            showNotice.error('当前订阅缺少代理组增强层，无法从组移除')
            return
          }
          const targetNames = getNodeActionTargetNames(
            groupName,
            nodeName,
            useSelectedBatch,
          ).filter((name) => !PRESET_PROXY_NAME_SET.has(name))
          if (targetNames.length === 0) {
            showNotice.error('没有可移除的节点')
            return
          }

          // 节点名转成订阅文件里的裸名（运行时名带订阅/端口前缀）。
          const removeSet = new Set(
            targetNames.map((n) => resolveNodeSource?.(n)?.rawName ?? n),
          )
          const bareGroupName = getGroupDisplayName?.(groupName) ?? groupName
          const seq = await readProfileConfigForNodeAction(groupsUid)
          const findAndRemove = (list: unknown) => {
            if (!Array.isArray(list))
              return { list: [], changed: false, removed: 0 }
            let changed = false
            let removed = 0
            const next = list.map((grp: unknown) => {
              if (getProxyName(grp) !== bareGroupName) return grp
              if (!grp || typeof grp !== 'object') return grp
              const groupObj = grp as Record<string, unknown>
              const before = groupObj.proxies
              if (!Array.isArray(before)) return grp
              const after = before.filter(
                (n) => !removeSet.has(getProxyName(n) ?? String(n)),
              )
              removed = before.length - after.length
              if (removed > 0) {
                changed = true
                return { ...groupObj, proxies: after }
              }
              return grp
            })
            return { list: next, changed, removed }
          }

          const prep = findAndRemove(seq.prepend)
          const app = findAndRemove(seq.append)
          const removedCount = prep.removed + app.removed
          if (removedCount === 0) {
            showNotice.error(
              '未能从代理组移除节点（该组可能不在可编辑的增强层中）',
            )
            return
          }

          const nextContent = yaml.dump(
            {
              prepend: prep.list,
              append: app.list,
              delete: Array.isArray(seq.delete) ? seq.delete : [],
            },
            { lineWidth: -1, noRefs: true },
          )
          const ok = await saveProfileFile(groupsUid, nextContent)
          if (!ok) {
            showNotice.error('从代理组移除失败，配置校验未通过')
            return
          }

          clearSelectedNodes(groupName)
          await onProfileContentChanged?.()
          if (!presetMode) await onProxies()
          showNotice.success(
            `已从代理组移除 ${removedCount} 个节点（订阅中的节点未删除）`,
          )
        } catch (error) {
          showNotice.error(error)
        }
      },
    ),
  )

  // 测全部延迟。注意：这里不能用 useLockFn 锁住，否则重复点击会被直接吞掉，
  // 表现为"点了一次之后再点没反应"。并发/取消由 delayManager 的批次机制负责。
  const handleCheckAll = useStableCallback(async (groupName: string) => {
    debugLog(`[ProxyGroups] 开始测试所有延迟，组: ${groupName}`)

    const proxies = renderList
      .filter(
        (e) => e.group?.name === groupName && (e.type === 2 || e.type === 4),
      )
      .flatMap((e) => e.proxyCol || e.proxy!)
      .filter(Boolean)

    debugLog(`[ProxyGroups] 找到代理数量: ${proxies.length}`)

    const selectedNames = getSelectedNodeNames(groupName)
    const selectedNameSet = new Set(selectedNames)
    const providerProxies =
      selectedNames.length > 0
        ? proxies.filter((p) => p?.provider && selectedNameSet.has(p.name))
        : proxies.filter((p) => p?.provider)
    const providers = new Set(
      providerProxies.map((p) => p!.provider!).filter(Boolean),
    )

    let providerCheck: Promise<unknown> | null = null
    if (providers.size) {
      debugLog(`[ProxyGroups] 发现提供者，数量: ${providers.size}`)
      providerCheck = Promise.allSettled(
        [...providers].map((p) => healthcheckProxyProvider(p)),
      ).then(() => {
        debugLog(`[ProxyGroups] 提供者健康检查完成`)
        onProxies()
      })
    }

    const names = proxies
      .filter((p) => !p!.provider)
      .map((p) => p!.name)
      .filter((name) => !PRESET_PROXY_NAME_SET.has(name))
    const nameSet = new Set(names)
    const validSelectedNames = selectedNames.filter((name) => nameSet.has(name))
    const targetNames = selectedNames.length > 0 ? validSelectedNames : names
    debugLog(`[ProxyGroups] 过滤后需要测试的代理数量: ${targetNames.length}`)

    const url = delayManager.getUrl(groupName)
    debugLog(`[ProxyGroups] 测试URL: ${url}, 超时: ${timeout}ms`)

    try {
      const delayChecks: Promise<unknown>[] = []
      if (targetNames.length > 0) {
        delayChecks.push(
          delayManager.checkListDelay(
            targetNames,
            groupName,
            timeout,
            36,
            profileUid,
          ),
        )
      }
      if (providerCheck) {
        delayChecks.push(providerCheck)
      }
      if (selectedNames.length === 0 && !profileUid) {
        // 保留既有行为：触发 mihomo 组延迟刷新，让内核同步更新 history。
        delayChecks.push(
          delayGroup(groupName, url, timeout).then((result) => {
            debugLog(
              `[ProxyGroups] delayGroup 返回结果数量:`,
              Object.keys(result || {}).length,
            )
          }),
        )
      }
      await Promise.allSettled(delayChecks)
      debugLog(`[ProxyGroups] 延迟测试完成，组: ${groupName}`)
    } catch (error) {
      console.error(`[ProxyGroups] 延迟测试出错，组: ${groupName}`, error)
    } finally {
      const headState = getGroupHeadState(groupName)
      if (headState?.sortType === 1) {
        onHeadState(groupName, { sortType: headState.sortType })
      }
      onProxies()
    }
  })

  // 测全部下载速度
  const handleCheckSpeed = useStableCallback(
    useLockFn(async (groupName: string) => {
      debugLog(`[ProxyGroups] 开始测试所有速度，组: ${groupName}`)

      const proxies = renderList
        .filter(
          (e) => e.group?.name === groupName && (e.type === 2 || e.type === 4),
        )
        .flatMap((e) => e.proxyCol || e.proxy!)
        .filter(Boolean)

      const allNames = proxies
        .filter((p) => !p!.provider)
        .map((p) => p!.name)
        .filter((name) => !PRESET_PROXY_NAMES.includes(name))
      const selectedNames = getSelectedNodeNames(groupName)
      const nameSet = new Set(allNames)
      const validSelectedNames = selectedNames.filter((name) =>
        nameSet.has(name),
      )
      const targetNames =
        selectedNames.length > 0 ? validSelectedNames : allNames

      if (targetNames.length === 0) {
        showNotice.error('没有可测速的当前运行节点')
        return
      }

      debugLog(`[ProxyGroups] 过滤后需要测速的代理数量: ${targetNames.length}`)
      await speedManager.checkListSpeed(
        targetNames,
        groupName,
        speedTestTimeout,
        speedTestConcurrency,
        profileUid,
      )

      // 按速度排序时，测速完成后重设 sortType 触发列表重新排序
      const headState = getGroupHeadState(groupName)
      if (headState?.sortType === 3) {
        onHeadState(groupName, { sortType: headState.sortType })
      }
    }),
  )

  // 滚到对应的节点
  const handleLocation = useStableCallback((group: IProxyGroupItem) => {
    if (!group) return
    const { name, now } = group

    const index = renderList.findIndex(
      (e) =>
        e.group?.name === name &&
        ((e.type === 2 && e.proxy?.name === now) ||
          (e.type === 4 && e.proxyCol?.some((p) => p.name === now))),
    )

    if (index >= 0) {
      virtualizer.scrollToIndex(index, { align: 'center', behavior: 'smooth' })
    }
  })

  // 定位到指定的代理组
  const handleGroupLocationByName = useCallback(
    (groupName: string) => {
      const index = renderList.findIndex(
        (item) => item.type === 0 && item.group?.name === groupName,
      )

      if (index >= 0) {
        virtualizer.scrollToIndex(index, { align: 'start', behavior: 'smooth' })
      }
    },
    [renderList, virtualizer],
  )

  const proxyGroupNames = useMemo(() => {
    const names = renderList
      .filter((item) => item.type === 0 && item.group?.name)
      .map((item) => item.group!.name)
    return Array.from(new Set(names))
  }, [renderList])

  const renderProxyList = (height: string) => (
    <ProxyVirtualList
      parentRef={parentRef}
      height={height}
      totalSize={virtualizer.getTotalSize()}
      virtualItems={virtualItems}
      renderList={renderList}
      activeStickyIndex={activeStickyIndex}
      indent={mode === 'rule' || mode === 'script'}
      isChainMode={isChainMode}
      measureElement={virtualizer.measureElement}
      onLocation={handleLocation}
      onCheckAll={handleCheckAll}
      onCheckSpeed={handleCheckSpeed}
      getSelectedNodeCount={getSelectedNodeCount}
      isNodeMultiSelected={isNodeMultiSelected}
      onClearSelectedNodes={clearSelectedNodes}
      onExportNodes={
        profileUid || resolveNodeSource ? handleExportNodes : undefined
      }
      onDeleteNodes={
        nodeDeleteDisabled || (!profileUid && !resolveNodeSource)
          ? undefined
          : handleDeleteNodes
      }
      onRemoveFromGroup={
        nodeDeleteDisabled || !groupBuilderProfile?.option?.groups
          ? undefined
          : handleRemoveFromGroup
      }
      onSelectSingleNode={selectSingleNode}
      onToggleNodeSelection={toggleNodeSelection}
      onHeadState={onUserHeadState}
      onChangeProxy={handleChangeProxy}
      testDisabled={false}
      profileUid={profileUid}
      getGroupDisplayName={getGroupDisplayName}
    />
  )

  const handleGroupBuilderSaved = useStableCallback(
    async (groupName: string) => {
      if (onGroupBuilderSaved) {
        await onGroupBuilderSaved(groupName)
      } else {
        await onProfileContentChanged?.()
      }
      await onProxies()
    },
  )

  const groupBuilderDrawer = (
    <ProxyGroupBuilderDrawer
      open={groupBuilderOpen}
      groupsUid={groupBuilderProfile?.option?.groups}
      proxiesUid={groupBuilderProfile?.option?.proxies}
      profileName={groupBuilderProfile?.name || groupBuilderProfile?.uid}
      availableGroups={groupBuilderAvailableGroups ?? availableGroups}
      nodeDelayMap={nodeDelayMap}
      editMode={groupBuilderEditMode}
      onClose={onGroupBuilderClose ?? (() => undefined)}
      onSaved={handleGroupBuilderSaved}
    />
  )

  if (mode === 'direct') {
    return (
      <>
        <BaseEmpty textKey="proxies.page.messages.directMode" />
        {groupBuilderDrawer}
      </>
    )
  }

  if (isChainMode) {
    // 获取所有代理组
    const proxyGroups = overrideGroups ?? proxiesData?.groups ?? []
    const showRuleHeader = mode === 'rule' && proxyGroups.length > 0

    return (
      <>
        {chainLayout === 'inline' ? (
          <Box sx={{ display: 'flex', height: '100%', gap: 2 }}>
            <Box sx={{ flex: 1, position: 'relative', minWidth: 0 }}>
              {showRuleHeader && (
                <ChainRuleHeader
                  title={t('proxies.page.rules.title')}
                  selectLabel={t('proxies.page.rules.select')}
                  currentGroup={currentGroup}
                  getGroupDisplayName={getGroupDisplayName}
                  canSelectGroup={availableGroups.length > 0}
                  onMenuOpen={handleGroupMenuOpen}
                />
              )}

              {renderProxyList(
                showRuleHeader ? 'calc(100% - 80px)' : 'calc(100% - 14px)',
              )}
              <ScrollTopButton show={showScrollTop} onClick={scrollToTop} />
            </Box>

            <Box sx={{ width: 420, minWidth: 360 }}>
              <ProxyChain
                proxyChain={proxyChain}
                onUpdateChain={setProxyChain}
                chainConfigData={chainConfigData}
                mode={mode}
                selectedGroup={activeSelectedGroup}
              />
            </Box>
          </Box>
        ) : (
          <>
            <Box
              sx={{
                height: '100%',
                position: 'relative',
                pr: { md: '420px' },
                transition: 'padding-right 0.2s ease-in-out',
              }}
            >
              {showRuleHeader && (
                <ChainRuleHeader
                  title={t('proxies.page.rules.title')}
                  selectLabel={t('proxies.page.rules.select')}
                  currentGroup={currentGroup}
                  getGroupDisplayName={getGroupDisplayName}
                  canSelectGroup={availableGroups.length > 0}
                  onMenuOpen={handleGroupMenuOpen}
                />
              )}

              {renderProxyList(
                showRuleHeader ? 'calc(100% - 80px)' : 'calc(100% - 14px)',
              )}
              <ScrollTopButton show={showScrollTop} onClick={scrollToTop} />
            </Box>

            <Drawer
              anchor="right"
              open={isChainMode}
              variant="persistent"
              slotProps={{
                paper: {
                  sx: {
                    width: 420,
                    maxWidth: 'calc(100vw - 72px)',
                    boxSizing: 'border-box',
                    p: 1.5,
                    bgcolor: 'background.default',
                  },
                },
              }}
            >
              <ProxyChain
                proxyChain={proxyChain}
                onUpdateChain={setProxyChain}
                chainConfigData={chainConfigData}
                mode={mode}
                selectedGroup={activeSelectedGroup}
              />
            </Drawer>
          </>
        )}

        <Snackbar
          open={duplicateWarning.open}
          autoHideDuration={3000}
          onClose={handleCloseDuplicateWarning}
          anchorOrigin={{ vertical: 'top', horizontal: 'center' }}
        >
          <Alert
            onClose={handleCloseDuplicateWarning}
            severity="warning"
            variant="filled"
          >
            {duplicateWarning.message}
          </Alert>
        </Snackbar>

        <GroupSelectMenu
          anchorEl={ruleMenuAnchor}
          groups={availableGroups}
          selectedGroup={activeSelectedGroup}
          getGroupDisplayName={getGroupDisplayName}
          emptyText="暂无可用代理组"
          onClose={handleGroupMenuClose}
          onSelect={handleGroupSelect}
        />
      </>
    )
  }

  return (
    <div
      style={{ position: 'relative', height: '100%', willChange: 'transform' }}
    >
      {/* 代理组导航栏 */}
      {mode === 'rule' && (
        <ProxyGroupNavigator
          proxyGroupNames={proxyGroupNames}
          getGroupDisplayName={getGroupDisplayName}
          onGroupLocation={handleGroupLocationByName}
          enableHoverJump={verge?.enable_hover_jump_navigator ?? true}
          hoverDelay={verge?.hover_jump_navigator_delay ?? DEFAULT_HOVER_DELAY}
        />
      )}

      {renderProxyList('calc(100% - 14px)')}
      <ScrollTopButton show={showScrollTop} onClick={scrollToTop} />
      {groupBuilderDrawer}
    </div>
  )
}

type VirtualListItem = {
  key: Key
  index: number
  start: number
  end: number
}

interface ProxyVirtualListProps {
  parentRef: RefObject<HTMLDivElement | null>
  height: string
  totalSize: number
  virtualItems: VirtualListItem[]
  renderList: IRenderItem[]
  activeStickyIndex: number | null
  indent: boolean
  isChainMode?: boolean
  measureElement: (node: Element | null) => void
  onLocation: (group: IRenderItem['group']) => void
  onCheckAll: (groupName: string) => void
  onCheckSpeed?: (groupName: string) => void
  getSelectedNodeCount?: (groupName: string) => number
  isNodeMultiSelected?: (groupName: string, nodeName: string) => boolean
  onClearSelectedNodes?: (groupName: string) => void
  onExportNodes?: (
    groupName: string,
    nodeName: string,
    useSelectedBatch: boolean,
  ) => void
  onDeleteNodes?: (
    groupName: string,
    nodeName: string,
    useSelectedBatch: boolean,
  ) => void
  onRemoveFromGroup?: (
    groupName: string,
    nodeName: string,
    useSelectedBatch: boolean,
  ) => void
  onSelectSingleNode?: (groupName: string, nodeName: string) => void
  onToggleNodeSelection?: (
    groupName: string,
    nodeName: string,
    event?: ReactMouseEvent<HTMLDivElement>,
  ) => void
  onHeadState: (groupName: string, patch: Partial<HeadState>) => void
  onChangeProxy: (
    group: IRenderItem['group'],
    proxy: IRenderItem['proxy'] & { name: string },
  ) => void
  testDisabled?: boolean
  profileUid?: string
  getGroupDisplayName?: (groupName: string) => string
}

interface ProxyGroupOption {
  name: string
  type: string
  all?: unknown[]
}

interface ChainRuleHeaderProps {
  title: string
  selectLabel: string
  currentGroup: ProxyGroupOption | null
  getGroupDisplayName?: (groupName: string) => string
  canSelectGroup: boolean
  onMenuOpen: (event: MouseEvent<HTMLElement>) => void
}

function ChainRuleHeader({
  title,
  selectLabel,
  currentGroup,
  getGroupDisplayName,
  canSelectGroup,
  onMenuOpen,
}: ChainRuleHeaderProps) {
  const currentGroupName = currentGroup?.name
    ? getGroupDisplayName?.(currentGroup.name) || currentGroup.name
    : ''

  return (
    <Box sx={{ borderBottom: '1px solid', borderColor: 'divider' }}>
      <Box
        sx={{
          px: 2,
          py: 1.5,
          borderBottom: '1px solid',
          borderColor: 'divider',
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'space-between',
        }}
      >
        <Box sx={{ display: 'flex', alignItems: 'center', gap: 2 }}>
          <Typography variant="h6" sx={{ fontWeight: 600, fontSize: '16px' }}>
            {title}
          </Typography>

          {currentGroup && (
            <Chip
              size="small"
              label={`${currentGroupName} (${currentGroup.type})`}
              variant="outlined"
              sx={{
                fontSize: '12px',
                maxWidth: '200px',
                '& .MuiChip-label': {
                  overflow: 'hidden',
                  textOverflow: 'ellipsis',
                  whiteSpace: 'nowrap',
                },
              }}
            />
          )}
        </Box>

        {canSelectGroup && (
          <IconButton
            size="small"
            onClick={onMenuOpen}
            sx={{
              border: '1px solid',
              borderColor: 'divider',
              borderRadius: '4px',
              padding: '4px 8px',
            }}
          >
            <Typography variant="body2" sx={{ mr: 0.5, fontSize: '12px' }}>
              {selectLabel}
            </Typography>
            <ExpandMoreRounded fontSize="small" />
          </IconButton>
        )}
      </Box>
    </Box>
  )
}

interface GroupSelectMenuProps {
  anchorEl: HTMLElement | null
  groups: ProxyGroupOption[]
  selectedGroup: string | null
  getGroupDisplayName?: (groupName: string) => string
  emptyText: string
  onClose: () => void
  onSelect: (groupName: string) => void
}

function GroupSelectMenu({
  anchorEl,
  groups,
  selectedGroup,
  getGroupDisplayName,
  emptyText,
  onClose,
  onSelect,
}: GroupSelectMenuProps) {
  return (
    <Menu
      anchorEl={anchorEl}
      open={Boolean(anchorEl)}
      onClose={onClose}
      slotProps={{
        paper: {
          sx: {
            maxHeight: 300,
            minWidth: 200,
          },
        },
      }}
    >
      {groups.map((group) => (
        <MenuItem
          key={group.name}
          onClick={() => onSelect(group.name)}
          selected={selectedGroup === group.name}
          sx={{ fontSize: '14px', py: 1 }}
        >
          <Box
            sx={{
              display: 'flex',
              flexDirection: 'column',
              alignItems: 'flex-start',
            }}
          >
            <Typography variant="body2" sx={{ fontWeight: 500 }}>
              {getGroupDisplayName?.(group.name) || group.name}
            </Typography>
            <Typography variant="caption" color="text.secondary">
              {group.type} · {group.all?.length ?? 0} 节点
            </Typography>
          </Box>
        </MenuItem>
      ))}

      {groups.length === 0 && (
        <MenuItem disabled>
          <Typography variant="body2" color="text.secondary">
            {emptyText}
          </Typography>
        </MenuItem>
      )}
    </Menu>
  )
}

function ProxyVirtualList({
  parentRef,
  height,
  totalSize,
  virtualItems,
  renderList,
  activeStickyIndex,
  indent,
  isChainMode,
  measureElement,
  onLocation,
  onCheckAll,
  onCheckSpeed,
  getSelectedNodeCount,
  isNodeMultiSelected,
  onClearSelectedNodes,
  onExportNodes,
  onDeleteNodes,
  onRemoveFromGroup,
  onSelectSingleNode,
  onToggleNodeSelection,
  onHeadState,
  onChangeProxy,
  testDisabled,
  profileUid,
  getGroupDisplayName,
}: ProxyVirtualListProps) {
  const theme = useTheme()
  const stickyBackground =
    theme.palette.mode === 'dark' ? '#1e1f27' : 'var(--background-color)'

  return (
    <div ref={parentRef} style={{ height, overflow: 'auto' }}>
      <div style={{ height: totalSize, position: 'relative' }}>
        {virtualItems.map((virtualItem) => (
          <div
            key={virtualItem.key}
            data-index={virtualItem.index}
            ref={measureElement}
            style={{
              position:
                virtualItem.index === activeStickyIndex ? 'sticky' : 'absolute',
              top: 0,
              left: 0,
              zIndex: virtualItem.index === activeStickyIndex ? 5 : undefined,
              display:
                virtualItem.index === activeStickyIndex
                  ? 'flow-root'
                  : undefined,
              backgroundColor:
                virtualItem.index === activeStickyIndex
                  ? stickyBackground
                  : undefined,
              width: '100%',
              transform:
                virtualItem.index === activeStickyIndex
                  ? undefined
                  : `translateY(${virtualItem.start}px)`,
            }}
          >
            <ProxyRender
              item={renderList[virtualItem.index]}
              indent={indent}
              onLocation={onLocation}
              onCheckAll={onCheckAll}
              onCheckSpeed={onCheckSpeed}
              getSelectedNodeCount={getSelectedNodeCount}
              isNodeMultiSelected={isNodeMultiSelected}
              onClearSelectedNodes={onClearSelectedNodes}
              onExportNodes={onExportNodes}
              onDeleteNodes={onDeleteNodes}
              onRemoveFromGroup={onRemoveFromGroup}
              onSelectSingleNode={onSelectSingleNode}
              onToggleNodeSelection={onToggleNodeSelection}
              onHeadState={onHeadState}
              onChangeProxy={onChangeProxy}
              isChainMode={isChainMode}
              testDisabled={testDisabled}
              profileUid={profileUid}
              getGroupDisplayName={getGroupDisplayName}
            />
          </div>
        ))}
        <div style={{ height: 8 }} />
      </div>
    </div>
  )
}

// 替换简单防抖函数为更优的节流函数
function throttle<T extends (...args: any[]) => any>(
  func: T,
  wait: number,
): (...args: Parameters<T>) => void {
  let timer: ReturnType<typeof setTimeout> | null = null
  let previous = 0
  let lastArgs: Parameters<T> | null = null

  const run = (args: Parameters<T>) => {
    previous = Date.now()
    timer = null
    lastArgs = null
    func(...args)
  }

  return function (...args: Parameters<T>) {
    const now = Date.now()
    const remaining = wait - (now - previous)
    lastArgs = args

    if (remaining <= 0 || remaining > wait) {
      if (timer) {
        clearTimeout(timer)
      }
      run(args)
    } else if (!timer) {
      timer = setTimeout(() => {
        if (lastArgs) {
          run(lastArgs)
        }
      }, remaining)
    }
  }
}
