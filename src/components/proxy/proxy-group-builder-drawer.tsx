import {
  DndContext,
  DragEndEvent,
  KeyboardSensor,
  PointerSensor,
  useDraggable,
  useDroppable,
  useSensor,
  useSensors,
} from '@dnd-kit/core'
import {
  arrayMove,
  SortableContext,
  sortableKeyboardCoordinates,
  useSortable,
  verticalListSortingStrategy,
} from '@dnd-kit/sortable'
import { CSS } from '@dnd-kit/utilities'
import {
  AddRounded,
  CloseRounded,
  ContentPasteRounded,
  DeleteRounded,
  DragIndicatorRounded,
  PlaylistAddRounded,
  SaveRounded,
  SearchRounded,
} from '@mui/icons-material'
import {
  Alert,
  alpha,
  Box,
  Button,
  Chip,
  Divider,
  Drawer,
  FormControl,
  IconButton,
  InputAdornment,
  InputLabel,
  MenuItem,
  Paper,
  Select,
  Stack,
  TextField,
  Tooltip,
  Typography,
  useTheme,
} from '@mui/material'
import { readText } from '@tauri-apps/plugin-clipboard-manager'
import { useLockFn } from 'ahooks'
import yaml from 'js-yaml'
import { useCallback, useEffect, useMemo, useState } from 'react'

import { readProfileFile, saveProfileFile } from '@/services/cmds'
import delayManager from '@/services/delay'
import { showNotice } from '@/services/notice-service'
import { parseClipboardBareNodes } from '@/utils/clipboard-bare-nodes'

interface ProxyGroupBuilderDrawerProps {
  open: boolean
  groupsUid?: string
  proxiesUid?: string
  profileName?: string
  availableGroups: IProxyGroupItem[]
  /** 节点名 -> 上一次测速延迟，用于展示（不写入配置） */
  nodeDelayMap?: Map<string, number>
  /** 编辑模式：在抽屉内下拉选择当前订阅的代理组，编辑其节点（增删改排序） */
  editMode?: boolean
  onClose: () => void
  onSaved?: (groupName: string) => void | Promise<void>
}

type ProxyGroupType = IProxyGroupConfig['type']
type InsertPosition = 'prepend' | 'append'

type SeqProfileConfig<T> = {
  prepend?: T[]
  append?: T[]
  delete?: unknown[]
}

interface ProxyNodeOption {
  name: string
  type?: string
  provider?: string
  delay?: number
}

const DROP_ZONE_ID = 'proxy-group-builder-drop-zone'
const AVAILABLE_PREFIX = 'available:'
const SELECTED_PREFIX = 'selected:'

const BUILTIN_POLICY_SET = new Set([
  'DIRECT',
  'REJECT',
  'REJECT-DROP',
  'PASS',
  'COMPATIBLE',
])

const GROUP_PROXY_TYPES = new Set([
  'Selector',
  'URLTest',
  'Fallback',
  'LoadBalance',
  'Relay',
])

const GROUP_TYPE_OPTIONS: Array<{ value: ProxyGroupType; label: string }> = [
  { value: 'select', label: '手动选择 select' },
  { value: 'url-test', label: '自动测速 url-test' },
  { value: 'fallback', label: '故障转移 fallback' },
  { value: 'load-balance', label: '负载均衡 load-balance' },
  { value: 'relay', label: '链式 relay' },
]

/// 编辑已有代理组时，只保留合法的 Mihomo 代理组配置字段。
/// 运行时展示字段（now/all/history/fixed/xudp 等）写回增强层会导致配置校验失败。
const GROUP_CONFIG_KEYS: Array<keyof IProxyGroupConfig> = [
  'name',
  'type',
  'proxies',
  'use',
  'url',
  'interval',
  'lazy',
  'timeout',
  'max-failed-times',
  'disable-udp',
  'interface-name',
  'routing-mark',
  'include-all',
  'include-all-proxies',
  'include-all-providers',
  'filter',
  'exclude-filter',
  'exclude-type',
  'expected-status',
  'hidden',
  'icon',
]

/// 内核运行时组类型是首字母大写（Selector/URLTest/...），写入配置需转回小写配置类型。
const normalizeGroupType = (type?: string): ProxyGroupType => {
  const lower = (type ?? '')
    .trim()
    .toLowerCase()
    .replace(/[\s_-]/g, '')
  switch (lower) {
    case 'urltest':
      return 'url-test'
    case 'loadbalance':
      return 'load-balance'
    case 'fallback':
      return 'fallback'
    case 'relay':
      return 'relay'
    case 'select':
    default:
      return 'select'
  }
}

const normalizeDeleteSeq = (input?: unknown): string[] => {
  if (!Array.isArray(input)) return []

  return Array.from(
    new Set(
      input
        .map((item) => {
          if (typeof item === 'string') return item
          if (item && typeof item === 'object' && 'name' in item) {
            const name = (item as { name?: unknown }).name
            return typeof name === 'string' ? name : undefined
          }
          return undefined
        })
        .filter((name): name is string => Boolean(name)),
    ),
  )
}

const readSeqConfig = async <T,>(uid: string) => {
  const content = await readProfileFile(uid)
  const parsed = yaml.load(content) as SeqProfileConfig<T> | null

  return {
    prepend: Array.isArray(parsed?.prepend) ? parsed.prepend : [],
    append: Array.isArray(parsed?.append) ? parsed.append : [],
    delete: normalizeDeleteSeq(parsed?.delete),
  }
}

const readGroupsSeqConfig = (groupsUid: string) =>
  readSeqConfig<IProxyGroupConfig>(groupsUid)

const readProxiesSeqConfig = (proxiesUid: string) =>
  readSeqConfig<IProxyConfig>(proxiesUid)

const buildSeqYaml = <T,>(prepend: T[], append: T[], deleteList: string[]) =>
  yaml.dump(
    {
      prepend,
      append,
      delete: deleteList,
    },
    {
      forceQuotes: true,
      lineWidth: -1,
      noRefs: true,
    },
  )

const createDefaultGroupName = (existingNames: Set<string>) => {
  const baseName = '自定义代理组'
  if (!existingNames.has(baseName)) return baseName

  for (let index = 2; index < 1000; index += 1) {
    const nextName = `${baseName} ${index}`
    if (!existingNames.has(nextName)) return nextName
  }

  return `${baseName} ${Date.now()}`
}

/// 取节点延迟：优先用节点自带 history，否则从全局延迟表按名字查（静态视图节点没有 history）。
const resolveNodeDelay = (
  name: string,
  own: number | undefined,
  delayMap?: Map<string, number>,
): number | undefined => {
  if (typeof own === 'number' && own > 0) return own
  const fromMap = delayMap?.get(name.trim())
  if (typeof fromMap === 'number' && fromMap > 0) return fromMap
  // 打开抽屉时实时读一次测速缓存，拿到"上一波测试"的最新延迟
  return delayManager.getLatestDelayByName(name)
}

const extractAvailableNodes = (
  groups: IProxyGroupItem[],
  delayMap?: Map<string, number>,
) => {
  const groupNameSet = new Set(
    groups.map((group) => group.name).filter(Boolean),
  )
  const nodeMap = new Map<string, ProxyNodeOption>()

  groups.forEach((group) => {
    ;(group.all ?? []).forEach((proxy) => {
      const name = proxy?.name?.trim()
      if (!name) return
      if (BUILTIN_POLICY_SET.has(name)) return
      if (groupNameSet.has(name)) return
      if (proxy.type && GROUP_PROXY_TYPES.has(proxy.type)) return
      if (nodeMap.has(name)) return

      const lastDelay = proxy.history?.length
        ? proxy.history[proxy.history.length - 1]?.delay
        : undefined

      nodeMap.set(name, {
        name,
        type: proxy.type,
        provider: proxy.provider,
        delay: resolveNodeDelay(
          name,
          typeof lastDelay === 'number' ? lastDelay : undefined,
          delayMap,
        ),
      })
    })
  })

  return Array.from(nodeMap.values())
}

/// 从已有代理组中提取可编辑的节点列表（保持原有顺序，过滤代理组内嵌的组/内建策略）。
const extractGroupNodes = (
  group: IProxyGroupItem,
  delayMap?: Map<string, number>,
): ProxyNodeOption[] => {
  const result: ProxyNodeOption[] = []
  const seen = new Set<string>()
  ;(group.all ?? []).forEach((proxy) => {
    const name = proxy?.name?.trim()
    if (!name || seen.has(name)) return
    if (BUILTIN_POLICY_SET.has(name)) return
    if (proxy.type && GROUP_PROXY_TYPES.has(proxy.type)) return
    seen.add(name)
    const lastDelay = proxy.history?.length
      ? proxy.history[proxy.history.length - 1]?.delay
      : undefined
    result.push({
      name,
      type: proxy.type,
      provider: proxy.provider,
      delay: resolveNodeDelay(
        name,
        typeof lastDelay === 'number' ? lastDelay : undefined,
        delayMap,
      ),
    })
  })
  return result
}

const toSelectedId = (name: string) => `${SELECTED_PREFIX}${name}`
const toAvailableId = (name: string) => `${AVAILABLE_PREFIX}${name}`

const proxyToNodeOption = (
  proxy: IProxyConfig,
  delayMap?: Map<string, number>,
): ProxyNodeOption => {
  const name = String(proxy.name ?? '').trim() || '剪贴板节点'
  return {
    name,
    type: typeof proxy.type === 'string' ? proxy.type : undefined,
    delay: resolveNodeDelay(name, undefined, delayMap),
  }
}

/// 去掉运行时视图给节点名加的订阅前缀，保证写入组增强层的一定是订阅文件里的裸名。
/// 运行时前缀形如 "{订阅名} - xxx" 或 "{订阅名}({端口名}) - xxx"。
const stripRuntimePrefix = (name: string, profileName?: string): string => {
  const trimmed = name.trim()
  if (!profileName) return trimmed
  // 精确前缀 "{订阅名} - "
  const plainPrefix = `${profileName} - `
  if (trimmed.startsWith(plainPrefix) && trimmed.length > plainPrefix.length) {
    return trimmed.slice(plainPrefix.length)
  }
  // 端口代理前缀 "{订阅名}(任意) - "
  const parenPrefix = `${profileName}(`
  if (trimmed.startsWith(parenPrefix)) {
    const sepIndex = trimmed.indexOf(') - ')
    if (sepIndex > parenPrefix.length && trimmed.length > sepIndex + 4) {
      return trimmed.slice(sepIndex + 4)
    }
  }
  return trimmed
}

const readClipboardText = async () => {
  try {
    return await readText()
  } catch (error) {
    try {
      return await navigator.clipboard.readText()
    } catch {
      throw error
    }
  }
}

const getDragData = (event: DragEndEvent) => {
  const activeData = event.active.data.current as
    | { kind?: string; name?: string }
    | undefined
  const overData = event.over?.data.current as
    | { kind?: string; name?: string }
    | undefined

  return { activeData, overData }
}

const buildNewGroup = (
  name: string,
  type: ProxyGroupType,
  nodes: ProxyNodeOption[],
): IProxyGroupConfig => {
  const group: IProxyGroupConfig = {
    name,
    type,
    'interface-name': '',
    proxies: nodes.map((node) => node.name),
  }

  if (type === 'url-test' || type === 'fallback' || type === 'load-balance') {
    group.url = 'http://www.gstatic.com/generate_204'
    group.interval = 300
    group.timeout = 5000
    group.lazy = true
  }

  return group
}

const AvailableNodeItem = ({
  node,
  disabled,
  onAdd,
}: {
  node: ProxyNodeOption
  disabled: boolean
  onAdd: (node: ProxyNodeOption) => void
}) => {
  const theme = useTheme()
  const { attributes, listeners, setNodeRef, transform, isDragging } =
    useDraggable({
      id: toAvailableId(node.name),
      data: { kind: 'available', name: node.name },
      disabled,
    })

  return (
    <Paper
      ref={setNodeRef}
      variant="outlined"
      sx={{
        p: 1,
        display: 'flex',
        alignItems: 'center',
        gap: 1,
        borderRadius: 1.5,
        bgcolor: disabled
          ? alpha(theme.palette.action.selected, 0.5)
          : 'background.paper',
        opacity: isDragging ? 0.55 : disabled ? 0.6 : 1,
        transform: CSS.Translate.toString(transform),
        transition: isDragging ? undefined : 'background-color 0.18s ease',
      }}
    >
      <Box
        {...attributes}
        {...listeners}
        aria-label={`拖拽节点 ${node.name}`}
        sx={{
          display: 'flex',
          color: 'text.secondary',
          cursor: disabled ? 'not-allowed' : 'grab',
          '&:active': { cursor: disabled ? 'not-allowed' : 'grabbing' },
        }}
      >
        <DragIndicatorRounded fontSize="small" />
      </Box>

      <Box sx={{ minWidth: 0, flex: 1 }}>
        <Typography
          variant="body2"
          title={node.name}
          sx={{
            fontWeight: 700,
            overflow: 'hidden',
            textOverflow: 'ellipsis',
            whiteSpace: 'nowrap',
          }}
        >
          {node.name}
        </Typography>
        <Stack direction="row" spacing={0.5} sx={{ mt: 0.5, minWidth: 0 }}>
          {node.type && (
            <Chip size="small" label={node.type} variant="outlined" />
          )}
          {node.provider && (
            <Chip
              size="small"
              label={node.provider}
              variant="outlined"
              color="primary"
            />
          )}
          {typeof node.delay === 'number' && node.delay >= 0 && (
            <Chip size="small" label={`${node.delay}ms`} variant="outlined" />
          )}
        </Stack>
      </Box>

      <Tooltip title={disabled ? '已加入代理组' : '点击加入代理组'}>
        <span>
          <IconButton
            size="small"
            disabled={disabled}
            onClick={() => onAdd(node)}
            aria-label={`加入节点 ${node.name}`}
          >
            <AddRounded fontSize="small" />
          </IconButton>
        </span>
      </Tooltip>
    </Paper>
  )
}

const SelectedNodeItem = ({
  node,
  index,
  onRemove,
}: {
  node: ProxyNodeOption
  index: number
  onRemove: (name: string) => void
}) => {
  const theme = useTheme()
  const {
    attributes,
    listeners,
    setNodeRef,
    transform,
    transition,
    isDragging,
  } = useSortable({
    id: toSelectedId(node.name),
    data: { kind: 'selected', name: node.name },
  })

  return (
    <Paper
      ref={setNodeRef}
      variant="outlined"
      style={{ transform: CSS.Transform.toString(transform), transition }}
      sx={{
        p: 1,
        display: 'flex',
        alignItems: 'center',
        gap: 1,
        borderRadius: 1.5,
        bgcolor: isDragging
          ? alpha(theme.palette.primary.main, 0.12)
          : 'background.paper',
        boxShadow: isDragging ? theme.shadows[4] : undefined,
      }}
    >
      <Box
        {...attributes}
        {...listeners}
        aria-label={`排序节点 ${node.name}`}
        sx={{
          display: 'flex',
          color: 'text.secondary',
          cursor: 'grab',
          '&:active': { cursor: 'grabbing' },
        }}
      >
        <DragIndicatorRounded fontSize="small" />
      </Box>

      <Chip
        size="small"
        color="primary"
        label={index + 1}
        sx={{ minWidth: 34 }}
      />

      <Box sx={{ minWidth: 0, flex: 1 }}>
        <Typography
          variant="body2"
          title={node.name}
          sx={{
            fontWeight: 700,
            overflow: 'hidden',
            textOverflow: 'ellipsis',
            whiteSpace: 'nowrap',
          }}
        >
          {node.name}
        </Typography>
        <Stack direction="row" spacing={0.5} sx={{ alignItems: 'center' }}>
          {node.type && (
            <Typography variant="caption" color="text.secondary">
              {node.type}
            </Typography>
          )}
          {typeof node.delay === 'number' && node.delay >= 0 && (
            <Chip size="small" label={`${node.delay}ms`} variant="outlined" />
          )}
        </Stack>
      </Box>

      <IconButton
        size="small"
        color="error"
        onClick={() => onRemove(node.name)}
        aria-label={`移除节点 ${node.name}`}
      >
        <DeleteRounded fontSize="small" />
      </IconButton>
    </Paper>
  )
}

const DropZone = ({
  selectedNodes,
  onRemove,
}: {
  selectedNodes: ProxyNodeOption[]
  onRemove: (name: string) => void
}) => {
  const theme = useTheme()
  const { setNodeRef, isOver } = useDroppable({ id: DROP_ZONE_ID })

  return (
    <Box
      ref={setNodeRef}
      sx={{
        minHeight: 220,
        maxHeight: '100%',
        overflowY: 'auto',
        p: 1,
        borderRadius: 2,
        border: '1px dashed',
        borderColor: isOver ? 'primary.main' : 'divider',
        bgcolor: isOver
          ? alpha(theme.palette.primary.main, 0.1)
          : alpha(theme.palette.action.hover, 0.3),
        transition: 'background-color 0.18s ease, border-color 0.18s ease',
      }}
    >
      {selectedNodes.length === 0 ? (
        <Box
          sx={{
            minHeight: 180,
            display: 'flex',
            flexDirection: 'column',
            alignItems: 'center',
            justifyContent: 'center',
            gap: 1,
            color: 'text.secondary',
            textAlign: 'center',
          }}
        >
          <PlaylistAddRounded />
          <Typography variant="body2" sx={{ fontWeight: 700 }}>
            将左侧节点拖到这里
          </Typography>
          <Typography variant="caption">
            也可以点击节点右侧的 “+” 快速加入
          </Typography>
        </Box>
      ) : (
        <SortableContext
          items={selectedNodes.map((node) => toSelectedId(node.name))}
          strategy={verticalListSortingStrategy}
        >
          <Stack spacing={1}>
            {selectedNodes.map((node, index) => (
              <SelectedNodeItem
                key={node.name}
                node={node}
                index={index}
                onRemove={onRemove}
              />
            ))}
          </Stack>
        </SortableContext>
      )}
    </Box>
  )
}

export const ProxyGroupBuilderDrawer = ({
  open,
  groupsUid,
  proxiesUid,
  profileName,
  availableGroups,
  nodeDelayMap,
  editMode = false,
  onClose,
  onSaved,
}: ProxyGroupBuilderDrawerProps) => {
  const theme = useTheme()
  const isEditMode = editMode
  const availableNodes = useMemo(
    () => extractAvailableNodes(availableGroups, nodeDelayMap),
    [availableGroups, nodeDelayMap],
  )
  const existingGroupNames = useMemo(
    () =>
      new Set(
        availableGroups
          .map((group) => group.name?.trim())
          .filter((name): name is string => Boolean(name)),
      ),
    [availableGroups],
  )

  const [groupName, setGroupName] = useState('')
  const [groupType, setGroupType] = useState<ProxyGroupType>('select')
  const [position, setPosition] = useState<InsertPosition>('append')
  const [keyword, setKeyword] = useState('')
  const [selectedNodes, setSelectedNodes] = useState<ProxyNodeOption[]>([])
  const [clipboardImporting, setClipboardImporting] = useState(false)
  const [importedProxies, setImportedProxies] = useState<IProxyConfig[]>([])
  const [saving, setSaving] = useState(false)

  // 编辑模式：下拉框当前选中的组（按名字从 availableGroups 派生）
  const editingGroup = useMemo(
    () => availableGroups.find((group) => group.name === groupName),
    [availableGroups, groupName],
  )

  const selectedNameSet = useMemo(
    () => new Set(selectedNodes.map((node) => node.name)),
    [selectedNodes],
  )

  const filteredNodes = useMemo(() => {
    const text = keyword.trim().toLowerCase()
    if (!text) return availableNodes

    return availableNodes.filter((node) => {
      return [node.name, node.type, node.provider]
        .filter(Boolean)
        .some((value) => value!.toLowerCase().includes(text))
    })
  }, [availableNodes, keyword])

  const sensors = useSensors(
    useSensor(PointerSensor, { activationConstraint: { distance: 8 } }),
    useSensor(KeyboardSensor, {
      coordinateGetter: sortableKeyboardCoordinates,
    }),
  )

  useEffect(() => {
    if (!open) return

    if (isEditMode) {
      // 编辑模式：默认选中第一个代理组并载入其节点
      const first = availableGroups.find((group) => Boolean(group.name))
      // eslint-disable-next-line @eslint-react/set-state-in-effect
      setGroupName(first?.name || '')
      // eslint-disable-next-line @eslint-react/set-state-in-effect
      setGroupType(normalizeGroupType(first?.type))
      // eslint-disable-next-line @eslint-react/set-state-in-effect
      setPosition('append')
      // eslint-disable-next-line @eslint-react/set-state-in-effect
      setKeyword('')
      // eslint-disable-next-line @eslint-react/set-state-in-effect
      setSelectedNodes(first ? extractGroupNodes(first, nodeDelayMap) : [])
      // eslint-disable-next-line @eslint-react/set-state-in-effect
      setImportedProxies([])
      return
    }

    // eslint-disable-next-line @eslint-react/set-state-in-effect
    setGroupName(createDefaultGroupName(existingGroupNames))
    // eslint-disable-next-line @eslint-react/set-state-in-effect
    setGroupType('select')
    // eslint-disable-next-line @eslint-react/set-state-in-effect
    setPosition('append')
    // eslint-disable-next-line @eslint-react/set-state-in-effect
    setKeyword('')
    // eslint-disable-next-line @eslint-react/set-state-in-effect
    setSelectedNodes([])
    // eslint-disable-next-line @eslint-react/set-state-in-effect
    setImportedProxies([])
  }, [availableGroups, existingGroupNames, isEditMode, nodeDelayMap, open])

  // 编辑模式切换下拉框选中的代理组：载入该组类型与节点
  const handleSelectEditingGroup = useCallback(
    (name: string) => {
      const group = availableGroups.find((item) => item.name === name)
      setGroupName(name)
      setGroupType(normalizeGroupType(group?.type))
      setSelectedNodes(group ? extractGroupNodes(group, nodeDelayMap) : [])
      setKeyword('')
      setImportedProxies([])
    },
    [availableGroups, nodeDelayMap],
  )

  const addNode = useCallback((node: ProxyNodeOption, beforeName?: string) => {
    setSelectedNodes((prev) => {
      if (prev.some((item) => item.name === node.name)) {
        showNotice.error('该节点已在代理组中')
        return prev
      }

      if (!beforeName) return [...prev, node]

      const targetIndex = prev.findIndex((item) => item.name === beforeName)
      if (targetIndex < 0) return [...prev, node]

      const next = [...prev]
      next.splice(targetIndex, 0, node)
      return next
    })
  }, [])

  const removeNode = useCallback((name: string) => {
    setSelectedNodes((prev) => prev.filter((node) => node.name !== name))
  }, [])

  const addAllFilteredNodes = useCallback(() => {
    setSelectedNodes((prev) => {
      const exists = new Set(prev.map((node) => node.name))
      const additions = filteredNodes.filter((node) => !exists.has(node.name))
      return additions.length ? [...prev, ...additions] : prev
    })
  }, [filteredNodes])

  const handleImportFromClipboard = useLockFn(async () => {
    setClipboardImporting(true)
    try {
      if (!proxiesUid)
        throw new Error('当前订阅缺少节点增强层，无法写入剪贴板节点')

      const text = await readClipboardText()
      if (!text?.trim()) {
        showNotice.error('剪贴板为空，没有可导入的裸节点')
        return
      }

      const usedNames = new Set([
        ...availableNodes.map((node) => node.name),
        ...selectedNodes.map((node) => node.name),
      ])
      const proxies = parseClipboardBareNodes(text, usedNames)
      if (proxies.length === 0) {
        showNotice.error('剪贴板中没有可导入的裸节点，订阅链接不支持在此导入')
        return
      }

      const options = proxies.map((proxy) =>
        proxyToNodeOption(proxy, nodeDelayMap),
      )
      setSelectedNodes((prev) => [...prev, ...options])
      setImportedProxies((prev) => [
        ...prev,
        ...proxies.filter(
          (proxy) =>
            !prev.some(
              (item) =>
                item.name === proxyToNodeOption(proxy, nodeDelayMap).name,
            ),
        ),
      ])
      showNotice.success(
        `已从剪贴板导入 ${proxies.length} 个裸节点，保存后同时写入当前订阅`,
      )
    } catch (error) {
      showNotice.error(error)
    } finally {
      setClipboardImporting(false)
    }
  })

  const handleDragEnd = useCallback(
    (event: DragEndEvent) => {
      const { active, over } = event
      if (!over) return

      const { activeData, overData } = getDragData(event)
      const activeName = activeData?.name
      if (!activeName) return

      if (activeData?.kind === 'available') {
        const node = availableNodes.find((item) => item.name === activeName)
        if (!node) return

        const beforeName =
          overData?.kind === 'selected' ? overData.name : undefined
        addNode(node, beforeName)
        return
      }

      if (activeData?.kind !== 'selected') return
      if (active.id === over.id) return
      if (over.id === DROP_ZONE_ID) return

      const overName = overData?.name
      if (!overName) return

      setSelectedNodes((prev) => {
        const oldIndex = prev.findIndex((item) => item.name === activeName)
        const newIndex = prev.findIndex((item) => item.name === overName)
        if (oldIndex < 0 || newIndex < 0) return prev
        return arrayMove(prev, oldIndex, newIndex)
      })
    },
    [addNode, availableNodes],
  )

  const handleSave = useLockFn(async () => {
    try {
      const normalizedName = groupName.trim()
      if (!groupsUid)
        throw new Error('当前订阅缺少代理组增强层，无法新增代理组')
      if (!normalizedName) throw new Error('请输入代理组名称')
      if (selectedNodes.length === 0) throw new Error('请至少加入一个节点')

      setSaving(true)

      // 写入增强层的节点名必须是订阅文件里的裸名。从运行时视图选择的节点名
      // 带 "{订阅名} - " / "{订阅名}({端口名}) - " 前缀，这里统一去掉，避免
      // 组里存下带前缀的坏引用（会导致节点显示 Unknown、测速报 error）。
      const normalizedNodes = selectedNodes.map((node) => ({
        ...node,
        name: stripRuntimePrefix(node.name, profileName),
      }))
      const selectedNameSet = new Set(normalizedNodes.map((node) => node.name))
      const proxiesToWrite = importedProxies.filter((proxy) =>
        selectedNameSet.has(
          stripRuntimePrefix(
            proxyToNodeOption(proxy, nodeDelayMap).name,
            profileName,
          ),
        ),
      )

      if (proxiesToWrite.length > 0) {
        if (!proxiesUid)
          throw new Error('当前订阅缺少节点增强层，无法写入剪贴板节点')

        const proxiesSeq = await readProxiesSeqConfig(proxiesUid)
        const existingProxyNames = new Set([
          ...proxiesSeq.prepend.map((proxy) => proxy.name).filter(Boolean),
          ...proxiesSeq.append.map((proxy) => proxy.name).filter(Boolean),
        ])
        const proxiesToAppend = proxiesToWrite
          .map((proxy) => ({
            ...proxy,
            name: stripRuntimePrefix(String(proxy.name ?? ''), profileName),
          }))
          .filter((proxy) => !existingProxyNames.has(proxy.name))
        const nextProxiesContent = buildSeqYaml(
          proxiesSeq.prepend,
          [...proxiesSeq.append, ...proxiesToAppend],
          proxiesSeq.delete,
        )
        const proxiesSaved = await saveProfileFile(
          proxiesUid,
          nextProxiesContent,
        )
        if (!proxiesSaved) throw new Error('剪贴板节点写入失败，配置校验未通过')
      }

      const seq = await readGroupsSeqConfig(groupsUid)

      let nextPrepend: IProxyGroupConfig[]
      let nextAppend: IProxyGroupConfig[]
      let nextDelete: string[]
      let actionLabel: string

      if (isEditMode) {
        // 编辑模式：用同名新定义覆盖旧组。
        // 1) 清理增强层 prepend/append 中同名的旧定义，避免重复；
        // 2) 把原名加入 delete，删除基础订阅里的旧定义；
        // 3) 保留原组的高级参数（url/interval/timeout 等），只替换节点列表与类型。
        const originalName = normalizedName
        nextPrepend = seq.prepend.filter(
          (group) => group.name?.trim() !== originalName,
        )
        nextAppend = seq.append.filter(
          (group) => group.name?.trim() !== originalName,
        )
        nextDelete = Array.from(new Set([...seq.delete, originalName]))

        const source = editingGroup as unknown as
          | Record<string, unknown>
          | undefined
        const nextGroup: Record<string, unknown> = {}
        for (const key of GROUP_CONFIG_KEYS) {
          if (source?.[key] !== undefined) nextGroup[key] = source[key]
        }
        nextGroup.name = originalName
        nextGroup.type = groupType
        nextGroup.proxies = normalizedNodes.map((node) => node.name)
        nextAppend = [...nextAppend, nextGroup as unknown as IProxyGroupConfig]
        actionLabel = `已更新代理组「${originalName}」`
      } else {
        const allExistingNames = new Set([
          ...Array.from(existingGroupNames),
          ...seq.prepend.map((group) => group.name).filter(Boolean),
          ...seq.append.map((group) => group.name).filter(Boolean),
        ])
        if (allExistingNames.has(normalizedName)) {
          throw new Error('代理组名称已存在')
        }
        const nextGroup = buildNewGroup(
          normalizedName,
          groupType,
          normalizedNodes,
        )
        nextPrepend =
          position === 'prepend' ? [nextGroup, ...seq.prepend] : seq.prepend
        nextAppend =
          position === 'append' ? [...seq.append, nextGroup] : seq.append
        nextDelete = seq.delete
        actionLabel = `已新增代理组「${normalizedName}」`
      }

      const nextContent = buildSeqYaml(nextPrepend, nextAppend, nextDelete)
      const success = await saveProfileFile(groupsUid, nextContent)
      if (!success) throw new Error('代理组保存失败，配置校验未通过')

      const savedName = normalizedName
      await onSaved?.(savedName)
      const importedCount = proxiesToWrite.length
      showNotice.success(
        importedCount > 0
          ? `${actionLabel}，并写入 ${importedCount} 个剪贴板裸节点`
          : actionLabel,
      )
      onClose()
    } catch (error) {
      showNotice.error(error)
    } finally {
      setSaving(false)
    }
  })

  const disabledWhileBusy = saving || clipboardImporting

  const canAddAll = filteredNodes.some(
    (node) => !selectedNameSet.has(node.name),
  )

  return (
    <Drawer
      anchor="right"
      open={open}
      onClose={saving ? undefined : onClose}
      variant="temporary"
      slotProps={{
        paper: {
          sx: {
            width: { xs: '100vw', sm: 640, md: 720 },
            maxWidth: '100vw',
            boxSizing: 'border-box',
            bgcolor: 'background.default',
          },
        },
      }}
    >
      <Box sx={{ height: '100%', display: 'flex', flexDirection: 'column' }}>
        <Box
          sx={{
            px: 2,
            py: 1.5,
            display: 'flex',
            alignItems: 'center',
            gap: 1.5,
            borderBottom: '1px solid',
            borderColor: 'divider',
          }}
        >
          <Box sx={{ minWidth: 0, flex: 1 }}>
            <Typography variant="h6" sx={{ fontSize: 17, fontWeight: 800 }}>
              {isEditMode ? '编辑代理组' : '新增代理组'}
            </Typography>
            <Typography
              variant="caption"
              color="text.secondary"
              title={profileName}
              sx={{
                display: 'block',
                overflow: 'hidden',
                textOverflow: 'ellipsis',
                whiteSpace: 'nowrap',
              }}
            >
              当前订阅：{profileName || '未命名订阅'}
            </Typography>
          </Box>

          <IconButton
            disabled={saving}
            onClick={onClose}
            aria-label={isEditMode ? '关闭编辑代理组' : '关闭新增代理组'}
          >
            <CloseRounded />
          </IconButton>
        </Box>

        <Box sx={{ p: 2, pb: 1.5 }}>
          <Stack spacing={1.5}>
            <Stack direction={{ xs: 'column', sm: 'row' }} spacing={1.5}>
              {isEditMode ? (
                <FormControl size="small" fullWidth required>
                  <InputLabel id="proxy-group-builder-edit-group-label">
                    选择代理组
                  </InputLabel>
                  <Select
                    labelId="proxy-group-builder-edit-group-label"
                    label="选择代理组"
                    value={groupName}
                    disabled={saving || availableGroups.length === 0}
                    onChange={(event) =>
                      handleSelectEditingGroup(event.target.value)
                    }
                  >
                    {availableGroups
                      .filter((group) => Boolean(group.name))
                      .map((group) => (
                        <MenuItem key={group.name} value={group.name}>
                          {group.name}
                        </MenuItem>
                      ))}
                  </Select>
                </FormControl>
              ) : (
                <TextField
                  label="代理组名称"
                  value={groupName}
                  onChange={(event) => setGroupName(event.target.value)}
                  size="small"
                  required
                  fullWidth
                  disabled={saving}
                />
              )}
              <FormControl
                size="small"
                sx={{ minWidth: { xs: '100%', sm: 180 } }}
              >
                <InputLabel id="proxy-group-builder-type-label">
                  类型
                </InputLabel>
                <Select
                  labelId="proxy-group-builder-type-label"
                  label="类型"
                  value={groupType}
                  disabled={saving}
                  onChange={(event) =>
                    setGroupType(event.target.value as ProxyGroupType)
                  }
                >
                  {GROUP_TYPE_OPTIONS.map((option) => (
                    <MenuItem key={option.value} value={option.value}>
                      {option.label}
                    </MenuItem>
                  ))}
                </Select>
              </FormControl>
              {!isEditMode && (
                <FormControl
                  size="small"
                  sx={{ minWidth: { xs: '100%', sm: 130 } }}
                >
                  <InputLabel id="proxy-group-builder-position-label">
                    位置
                  </InputLabel>
                  <Select
                    labelId="proxy-group-builder-position-label"
                    label="位置"
                    value={position}
                    disabled={saving}
                    onChange={(event) =>
                      setPosition(event.target.value as InsertPosition)
                    }
                  >
                    <MenuItem value="append">追加到底部</MenuItem>
                    <MenuItem value="prepend">插入到顶部</MenuItem>
                  </Select>
                </FormControl>
              )}
            </Stack>

            {(groupType === 'url-test' ||
              groupType === 'fallback' ||
              groupType === 'load-balance') && (
              <Alert severity="info" variant="outlined">
                该类型会自动写入默认测速地址、间隔和超时；需要高级参数时，可保存后到规则页的代理组增强层继续编辑。
              </Alert>
            )}
          </Stack>
        </Box>

        <DndContext sensors={sensors} onDragEnd={handleDragEnd}>
          <Box
            sx={{
              flex: 1,
              minHeight: 0,
              display: 'grid',
              gridTemplateColumns: { xs: '1fr', md: '1fr 1fr' },
              gap: 1.5,
              px: 2,
              pb: 2,
            }}
          >
            <Paper
              variant="outlined"
              sx={{
                minHeight: 0,
                display: 'flex',
                flexDirection: 'column',
                overflow: 'hidden',
                borderRadius: 2,
              }}
            >
              <Box sx={{ p: 1.5, pb: 1 }}>
                <Stack
                  direction="row"
                  spacing={1}
                  sx={{
                    mb: 1,
                    alignItems: 'center',
                    justifyContent: 'space-between',
                  }}
                >
                  <Box>
                    <Typography variant="subtitle2" sx={{ fontWeight: 800 }}>
                      当前订阅节点
                    </Typography>
                    <Typography variant="caption" color="text.secondary">
                      {availableNodes.length} 个可用节点
                    </Typography>
                  </Box>
                  <Stack direction="row" spacing={1}>
                    <Button
                      size="small"
                      variant="outlined"
                      startIcon={<ContentPasteRounded />}
                      disabled={disabledWhileBusy || !proxiesUid}
                      onClick={handleImportFromClipboard}
                    >
                      {clipboardImporting ? '导入中…' : '从剪贴板导入'}
                    </Button>
                    <Button
                      size="small"
                      variant="outlined"
                      disabled={!canAddAll || disabledWhileBusy}
                      onClick={addAllFilteredNodes}
                    >
                      全部加入
                    </Button>
                  </Stack>
                </Stack>

                <TextField
                  size="small"
                  fullWidth
                  placeholder="搜索节点、类型或 Provider"
                  value={keyword}
                  disabled={saving}
                  onChange={(event) => setKeyword(event.target.value)}
                  slotProps={{
                    input: {
                      startAdornment: (
                        <InputAdornment position="start">
                          <SearchRounded fontSize="small" />
                        </InputAdornment>
                      ),
                    },
                  }}
                />
              </Box>

              <Divider />

              <Box sx={{ flex: 1, minHeight: 0, overflowY: 'auto', p: 1 }}>
                {filteredNodes.length === 0 ? (
                  <Alert severity="info" variant="outlined">
                    {availableNodes.length === 0
                      ? '当前订阅 Tab 没有可加入的节点。'
                      : '没有匹配搜索条件的节点。'}
                  </Alert>
                ) : (
                  <Stack spacing={1}>
                    {filteredNodes.map((node) => (
                      <AvailableNodeItem
                        key={node.name}
                        node={node}
                        disabled={selectedNameSet.has(node.name) || saving}
                        onAdd={addNode}
                      />
                    ))}
                  </Stack>
                )}
              </Box>
            </Paper>

            <Paper
              variant="outlined"
              sx={{
                minHeight: 0,
                display: 'flex',
                flexDirection: 'column',
                overflow: 'hidden',
                borderRadius: 2,
              }}
            >
              <Box sx={{ p: 1.5, pb: 1 }}>
                <Stack
                  direction="row"
                  spacing={1}
                  sx={{
                    alignItems: 'center',
                    justifyContent: 'space-between',
                  }}
                >
                  <Box>
                    <Typography variant="subtitle2" sx={{ fontWeight: 800 }}>
                      代理组节点
                    </Typography>
                    <Typography variant="caption" color="text.secondary">
                      {selectedNodes.length} 个节点，拖拽可排序
                    </Typography>
                  </Box>
                  <Button
                    size="small"
                    color="inherit"
                    disabled={selectedNodes.length === 0 || saving}
                    onClick={() => setSelectedNodes([])}
                  >
                    清空
                  </Button>
                </Stack>
              </Box>

              <Divider />

              <Box sx={{ flex: 1, minHeight: 0, p: 1 }}>
                <DropZone selectedNodes={selectedNodes} onRemove={removeNode} />
              </Box>
            </Paper>
          </Box>
        </DndContext>

        <Box
          sx={{
            p: 2,
            pt: 1.5,
            display: 'flex',
            alignItems: 'center',
            justifyContent: 'space-between',
            gap: 1,
            borderTop: '1px solid',
            borderColor: 'divider',
            bgcolor: alpha(theme.palette.background.paper, 0.72),
          }}
        >
          <Typography variant="caption" color="text.secondary">
            保存后会写入当前订阅的代理组增强层，不会修改原订阅文件。
          </Typography>
          <Stack direction="row" spacing={1}>
            <Button disabled={saving} onClick={onClose}>
              取消
            </Button>
            <Button
              variant="contained"
              startIcon={<SaveRounded />}
              disabled={saving}
              onClick={handleSave}
            >
              {saving ? '保存中…' : '保存代理组'}
            </Button>
          </Stack>
        </Box>
      </Box>
    </Drawer>
  )
}
