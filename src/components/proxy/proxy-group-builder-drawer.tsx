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
import { showNotice } from '@/services/notice-service'
import { parseClipboardBareNodes } from '@/utils/clipboard-bare-nodes'

interface ProxyGroupBuilderDrawerProps {
  open: boolean
  groupsUid?: string
  proxiesUid?: string
  profileName?: string
  availableGroups: IProxyGroupItem[]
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

const extractAvailableNodes = (groups: IProxyGroupItem[]) => {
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
        delay: typeof lastDelay === 'number' ? lastDelay : undefined,
      })
    })
  })

  return Array.from(nodeMap.values())
}

const toSelectedId = (name: string) => `${SELECTED_PREFIX}${name}`
const toAvailableId = (name: string) => `${AVAILABLE_PREFIX}${name}`

const proxyToNodeOption = (proxy: IProxyConfig): ProxyNodeOption => ({
  name: String(proxy.name ?? '').trim() || '剪贴板节点',
  type: typeof proxy.type === 'string' ? proxy.type : undefined,
})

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
        {node.type && (
          <Typography variant="caption" color="text.secondary">
            {node.type}
          </Typography>
        )}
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
  onClose,
  onSaved,
}: ProxyGroupBuilderDrawerProps) => {
  const theme = useTheme()
  const availableNodes = useMemo(
    () => extractAvailableNodes(availableGroups),
    [availableGroups],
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
  }, [existingGroupNames, open])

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

      const options = proxies.map(proxyToNodeOption)
      setSelectedNodes((prev) => [...prev, ...options])
      setImportedProxies((prev) => [
        ...prev,
        ...proxies.filter(
          (proxy) =>
            !prev.some((item) => item.name === proxyToNodeOption(proxy).name),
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

      const selectedNameSet = new Set(selectedNodes.map((node) => node.name))
      const proxiesToWrite = importedProxies.filter((proxy) =>
        selectedNameSet.has(proxyToNodeOption(proxy).name),
      )

      if (proxiesToWrite.length > 0) {
        if (!proxiesUid)
          throw new Error('当前订阅缺少节点增强层，无法写入剪贴板节点')

        const proxiesSeq = await readProxiesSeqConfig(proxiesUid)
        const existingProxyNames = new Set([
          ...proxiesSeq.prepend.map((proxy) => proxy.name).filter(Boolean),
          ...proxiesSeq.append.map((proxy) => proxy.name).filter(Boolean),
        ])
        const proxiesToAppend = proxiesToWrite.filter(
          (proxy) => !existingProxyNames.has(proxy.name),
        )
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
      const allExistingNames = new Set([
        ...Array.from(existingGroupNames),
        ...seq.prepend.map((group) => group.name).filter(Boolean),
        ...seq.append.map((group) => group.name).filter(Boolean),
      ])

      if (allExistingNames.has(normalizedName)) {
        throw new Error('代理组名称已存在')
      }

      const nextGroup = buildNewGroup(normalizedName, groupType, selectedNodes)
      const nextPrepend =
        position === 'prepend' ? [nextGroup, ...seq.prepend] : seq.prepend
      const nextAppend =
        position === 'append' ? [...seq.append, nextGroup] : seq.append
      const nextContent = buildSeqYaml(nextPrepend, nextAppend, seq.delete)
      const success = await saveProfileFile(groupsUid, nextContent)
      if (!success) throw new Error('代理组保存失败，配置校验未通过')

      await onSaved?.(normalizedName)
      const importedCount = proxiesToWrite.length
      showNotice.success(
        importedCount > 0
          ? `已新增代理组「${normalizedName}」，并写入 ${importedCount} 个剪贴板裸节点`
          : `已新增代理组「${normalizedName}」`,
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
              新增代理组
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
            aria-label="关闭新增代理组"
          >
            <CloseRounded />
          </IconButton>
        </Box>

        <Box sx={{ p: 2, pb: 1.5 }}>
          <Stack spacing={1.5}>
            <Stack direction={{ xs: 'column', sm: 'row' }} spacing={1.5}>
              <TextField
                label="代理组名称"
                value={groupName}
                onChange={(event) => setGroupName(event.target.value)}
                size="small"
                required
                fullWidth
                disabled={saving}
              />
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
