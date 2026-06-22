import {
  DndContext,
  DragEndEvent,
  KeyboardSensor,
  PointerSensor,
  closestCenter,
  useSensor,
  useSensors,
} from '@dnd-kit/core'
import { SortableContext, sortableKeyboardCoordinates } from '@dnd-kit/sortable'
import {
  CloseRounded,
  SaveRounded,
  VerticalAlignBottomRounded,
  VerticalAlignTopRounded,
} from '@mui/icons-material'
import {
  Autocomplete,
  Box,
  Button,
  Dialog,
  DialogActions,
  DialogContent,
  DialogTitle,
  InputAdornment,
  List,
  ListItem,
  ListItemText,
  TextField,
  styled,
} from '@mui/material'
import { useLockFn } from 'ahooks'
import {
  cancelIdleCallback,
  requestIdleCallback,
} from 'foxact/request-idle-callback'
import yaml from 'js-yaml'
import {
  startTransition,
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
} from 'react'
import { Controller, useForm } from 'react-hook-form'
import { useTranslation } from 'react-i18next'

import {
  BaseSearchBox,
  MonacoEditor,
  Switch,
  VirtualList,
} from '@/components/base'
import { GroupItem } from '@/components/profile/group-item'
import { useVerge } from '@/hooks/use-app-config'
import {
  getNetworkInterfaces,
  readProfileFile,
  saveProfileFile,
} from '@/services/cmds'
import { showNotice } from '@/services/notice-service'
import { useThemeMode } from '@/services/states'
import type { TranslationKey } from '@/types/generated/i18n-keys'
import type { MonacoEditorInstance } from '@/types/monaco'
import { UNIVERSAL_RECOMMENDED_RULE_TEMPLATE } from '@/utils/default-rule-template'
import getSystem from '@/utils/get-system'

interface Props {
  proxiesUid: string
  mergeUid: string
  profileUid: string
  property: string
  open: boolean
  onClose: () => void
  onSave?: (prev?: string, curr?: string) => void
}

const builtinProxyPolicies = ['DIRECT', 'REJECT', 'REJECT-DROP', 'PASS']

type RawProxyItem = string | { name?: string; type?: string; history?: any[] }

type RawProfileForGroups = {
  proxies?: RawProxyItem[]
  'proxy-groups'?: IProxyGroupConfig[]
  'proxy-providers'?: Record<string, unknown>
  rules?: unknown[]
}

type SeqProfileConfig<T> = {
  prepend?: T[]
  append?: T[]
  delete?: unknown[]
}

const GROUP_FORM_DEFAULT_VALUES: Partial<IProxyGroupConfig> = {
  type: 'select',
  name: '',
  'interface-name': '',
  interval: 300,
  timeout: 5000,
  'max-failed-times': 5,
  lazy: true,
}

const PROXY_STRATEGY_LABEL_KEYS: Record<string, TranslationKey> = {
  select: 'proxies.components.enums.strategies.select',
  'url-test': 'proxies.components.enums.strategies.url-test',
  fallback: 'proxies.components.enums.strategies.fallback',
  'load-balance': 'proxies.components.enums.strategies.load-balance',
  relay: 'proxies.components.enums.strategies.relay',
}

const PROXY_POLICY_LABEL_KEYS: Record<string, TranslationKey> =
  builtinProxyPolicies.reduce(
    (acc, policy) => {
      acc[policy] =
        `proxies.components.enums.policies.${policy}` as TranslationKey
      return acc
    },
    {} as Record<string, TranslationKey>,
  )

const getNamedItemName = (item: unknown) => {
  if (typeof item === 'string') return item
  if (item && typeof item === 'object' && 'name' in item) {
    const name = (item as { name?: unknown }).name
    return typeof name === 'string' ? name : undefined
  }
  return undefined
}

const normalizeDeleteSeq = (input?: unknown): string[] => {
  if (!Array.isArray(input)) {
    return []
  }

  const names = input
    .map(getNamedItemName)
    .filter(
      (name): name is string => typeof name === 'string' && name.length > 0,
    )

  return Array.from(new Set(names))
}

const applySequenceLayer = <T,>(
  items: T[] | undefined,
  seq?: SeqProfileConfig<T> | null,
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

const expandTemplateStringList = (
  values: unknown,
  proxyNames: string[],
  providerNames: string[],
) => {
  if (!Array.isArray(values)) return undefined

  return values
    .flatMap((item) => {
      if (item === '__ALL_PROXIES__') return proxyNames
      if (item === '__ALL_PROXY_PROVIDERS__') return providerNames
      return typeof item === 'string' ? [item] : []
    })
    .filter(
      (item) =>
        item !== '__ALL_PROXIES__' && item !== '__ALL_PROXY_PROVIDERS__',
    )
}

const normalizeTemplateGroup = (
  group: unknown,
  proxyNames: string[],
  providerNames: string[],
): IProxyGroupConfig | null => {
  if (!group || typeof group !== 'object' || Array.isArray(group)) return null

  const record = group as Record<string, unknown>
  const name = typeof record.name === 'string' ? record.name : ''
  if (!name) return null

  const type = typeof record.type === 'string' ? record.type : 'select'

  return {
    ...(record as unknown as IProxyGroupConfig),
    name,
    type: type as IProxyGroupConfig['type'],
    proxies: expandTemplateStringList(
      record.proxies,
      proxyNames,
      providerNames,
    ),
    use: expandTemplateStringList(record.use, proxyNames, providerNames),
  }
}

const buildFallbackTemplateGroup = (
  proxyNames: string[],
  providerNames: string[],
): IProxyGroupConfig => ({
  name: '节点选择',
  type: 'select',
  'interface-name': '',
  ...(proxyNames.length ? { proxies: proxyNames } : {}),
  ...(providerNames.length ? { use: providerNames } : {}),
})

const expandDefaultTemplateGroups = (
  template: string | undefined,
  proxyNames: string[],
  providerNames: string[],
) => {
  try {
    const parsed = yaml.load(
      template?.trim() || UNIVERSAL_RECOMMENDED_RULE_TEMPLATE,
    ) as { 'proxy-groups'?: unknown } | null
    const groups = Array.isArray(parsed?.['proxy-groups'])
      ? parsed['proxy-groups']
      : []
    const normalized = groups
      .map((group) => normalizeTemplateGroup(group, proxyNames, providerNames))
      .filter((group): group is IProxyGroupConfig => Boolean(group))

    return normalized.length > 0
      ? normalized
      : [buildFallbackTemplateGroup(proxyNames, providerNames)]
  } catch {
    return [buildFallbackTemplateGroup(proxyNames, providerNames)]
  }
}

const buildBaseGroupList = (
  parsed: RawProfileForGroups,
  proxyNames: string[],
  providerNames: string[],
  template?: string,
) => {
  const baseGroups = Array.isArray(parsed['proxy-groups'])
    ? parsed['proxy-groups']
    : []
  const hasRules = Array.isArray(parsed.rules) && parsed.rules.length > 0

  if (
    hasRules ||
    (proxyNames.length === 0 &&
      providerNames.length === 0 &&
      baseGroups.length === 0)
  ) {
    return baseGroups
  }

  const existing = new Set(
    baseGroups
      .map((group) => group.name)
      .filter((name): name is string => Boolean(name)),
  )
  const mergedGroups = [...baseGroups]

  for (const group of expandDefaultTemplateGroups(
    template,
    proxyNames,
    providerNames,
  )) {
    if (group.name && existing.has(group.name)) continue
    if (group.name) existing.add(group.name)
    mergedGroups.push(group)
  }

  return mergedGroups
}

const readSeqConfig = async <T,>(uid?: string) => {
  if (!uid) return null

  const content = await readProfileFile(uid)
  return yaml.load(content) as SeqProfileConfig<T> | null
}

const buildGroupsYaml = (
  prepend: IProxyGroupConfig[],
  append: IProxyGroupConfig[],
  deleteList: string[],
) => {
  return yaml.dump(
    {
      prepend,
      append,
      delete: deleteList,
    },
    { forceQuotes: true },
  )
}

const parseOptionalNumber = (value: string) => {
  if (value.trim() === '') {
    return undefined
  }

  const parsed = Number.parseInt(value, 10)
  return Number.isNaN(parsed) ? undefined : parsed
}

export const GroupsEditorViewer = (props: Props) => {
  const { mergeUid, proxiesUid, profileUid, property, open, onClose, onSave } =
    props
  const { t } = useTranslation()
  const { verge } = useVerge()
  const translateStrategy = useCallback(
    (value: string) =>
      PROXY_STRATEGY_LABEL_KEYS[value]
        ? t(PROXY_STRATEGY_LABEL_KEYS[value])
        : value,
    [t],
  )
  const translatePolicy = useCallback(
    (value: string) =>
      PROXY_POLICY_LABEL_KEYS[value]
        ? t(PROXY_POLICY_LABEL_KEYS[value])
        : value,
    [t],
  )
  const themeMode = useThemeMode()
  const editorRef = useRef<MonacoEditorInstance | null>(null)
  const [prevData, setPrevData] = useState('')
  const [currData, setCurrData] = useState('')
  const [visualization, setVisualization] = useState(true)
  const [match, setMatch] = useState(() => (_: string) => true)
  const [interfaceNameList, setInterfaceNameList] = useState<string[]>([])
  const { control, ...formIns } = useForm<IProxyGroupConfig>({
    defaultValues: GROUP_FORM_DEFAULT_VALUES as IProxyGroupConfig,
  })
  const [groupList, setGroupList] = useState<IProxyGroupConfig[]>([])
  const [proxyPolicyList, setProxyPolicyList] = useState<string[]>([])
  const [proxyProviderList, setProxyProviderList] = useState<string[]>([])
  const [prependSeq, setPrependSeq] = useState<IProxyGroupConfig[]>([])
  const [appendSeq, setAppendSeq] = useState<IProxyGroupConfig[]>([])
  const [deleteSeq, setDeleteSeq] = useState<string[]>([])
  const [editingGroup, setEditingGroup] = useState<{
    section: 'prepend' | 'append'
    name: string
  } | null>(null)

  const filteredPrependSeq = useMemo(
    () => prependSeq.filter((group) => match(group.name)),
    [prependSeq, match],
  )
  const filteredGroupList = useMemo(
    () => groupList.filter((group) => match(group.name)),
    [groupList, match],
  )
  const filteredAppendSeq = useMemo(
    () => appendSeq.filter((group) => match(group.name)),
    [appendSeq, match],
  )

  const renderItem = (index: number): React.ReactNode => {
    const shift = filteredPrependSeq.length > 0 ? 1 : 0
    if (filteredPrependSeq.length > 0 && index === 0) {
      return (
        <DndContext
          sensors={sensors}
          collisionDetection={closestCenter}
          onDragEnd={onPrependDragEnd}
        >
          <SortableContext
            items={filteredPrependSeq.map((x) => {
              return x.name
            })}
          >
            {filteredPrependSeq.map((item) => {
              return (
                <GroupItem
                  key={item.name}
                  type="prepend"
                  group={item}
                  onEdit={() => startEditGroup('prepend', item)}
                  onDelete={() => {
                    setPrependSeq(
                      prependSeq.filter((v) => v.name !== item.name),
                    )
                    if (
                      editingGroup?.section === 'prepend' &&
                      editingGroup.name === item.name
                    ) {
                      cancelEditGroup()
                    }
                  }}
                />
              )
            })}
          </SortableContext>
        </DndContext>
      )
    } else if (index < filteredGroupList.length + shift) {
      const newIndex = index - shift
      return (
        <GroupItem
          key={filteredGroupList[newIndex].name}
          type={
            deleteSeq.includes(filteredGroupList[newIndex].name)
              ? 'delete'
              : 'original'
          }
          group={filteredGroupList[newIndex]}
          onDelete={() => {
            if (deleteSeq.includes(filteredGroupList[newIndex].name)) {
              setDeleteSeq(
                deleteSeq.filter((v) => v !== filteredGroupList[newIndex].name),
              )
            } else {
              setDeleteSeq((prev) => [
                ...prev,
                filteredGroupList[newIndex].name,
              ])
            }
          }}
        />
      )
    } else {
      return (
        <DndContext
          sensors={sensors}
          collisionDetection={closestCenter}
          onDragEnd={onAppendDragEnd}
        >
          <SortableContext
            items={filteredAppendSeq.map((x) => {
              return x.name
            })}
          >
            {filteredAppendSeq.map((item) => {
              return (
                <GroupItem
                  key={item.name}
                  type="append"
                  group={item}
                  onEdit={() => startEditGroup('append', item)}
                  onDelete={() => {
                    setAppendSeq(appendSeq.filter((v) => v.name !== item.name))
                    if (
                      editingGroup?.section === 'append' &&
                      editingGroup.name === item.name
                    ) {
                      cancelEditGroup()
                    }
                  }}
                />
              )
            })}
          </SortableContext>
        </DndContext>
      )
    }
  }

  const sensors = useSensors(
    useSensor(PointerSensor, {
      activationConstraint: { distance: 8 },
    }),
    useSensor(KeyboardSensor, {
      coordinateGetter: sortableKeyboardCoordinates,
    }),
  )
  const reorder = (
    list: IProxyGroupConfig[],
    startIndex: number,
    endIndex: number,
  ) => {
    const result = Array.from(list)
    const [removed] = result.splice(startIndex, 1)
    result.splice(endIndex, 0, removed)
    return result
  }
  const onPrependDragEnd = async (event: DragEndEvent) => {
    const { active, over } = event
    if (over) {
      if (active.id !== over.id) {
        let activeIndex = 0
        let overIndex = 0
        prependSeq.forEach((item, index) => {
          if (item.name === active.id) {
            activeIndex = index
          }
          if (item.name === over.id) {
            overIndex = index
          }
        })

        setPrependSeq(reorder(prependSeq, activeIndex, overIndex))
      }
    }
  }
  const onAppendDragEnd = async (event: DragEndEvent) => {
    const { active, over } = event
    if (over) {
      if (active.id !== over.id) {
        let activeIndex = 0
        let overIndex = 0
        appendSeq.forEach((item, index) => {
          if (item.name === active.id) {
            activeIndex = index
          }
          if (item.name === over.id) {
            overIndex = index
          }
        })
        setAppendSeq(reorder(appendSeq, activeIndex, overIndex))
      }
    }
  }
  const fetchContent = useCallback(async () => {
    const data = await readProfileFile(property)
    const obj = yaml.load(data) as ISeqProfileConfig | null

    setPrependSeq(obj?.prepend || [])
    setAppendSeq(obj?.append || [])
    setDeleteSeq((prev) => {
      const normalized = normalizeDeleteSeq(obj?.delete)
      if (
        normalized.length === prev.length &&
        normalized.every((item, index) => item === prev[index])
      ) {
        return prev
      }
      return normalized
    })

    setPrevData(data)
    setCurrData(data)
    setEditingGroup(null)
  }, [property])

  useEffect(() => {
    if (currData === '' || visualization !== true) {
      return
    }

    const obj = yaml.load(currData) as ISeqProfileConfig | null
    startTransition(() => {
      setPrependSeq(obj?.prepend ?? [])
      setAppendSeq(obj?.append ?? [])
      setDeleteSeq((prev) => {
        const normalized = normalizeDeleteSeq(obj?.delete)
        if (
          normalized.length === prev.length &&
          normalized.every((item, index) => item === prev[index])
        ) {
          return prev
        }
        return normalized
      })
    })
  }, [currData, visualization])

  // 优化：异步处理大数据yaml.dump，避免UI卡死
  useEffect(() => {
    if (prependSeq && appendSeq && deleteSeq) {
      const serialize = () => {
        try {
          setCurrData(buildGroupsYaml(prependSeq, appendSeq, deleteSeq))
        } catch (e) {
          console.warn('[GroupsEditorViewer] yaml.dump failed:', e)
          // 防止异常导致UI卡死
        }
      }

      const handle = requestIdleCallback(serialize)
      return () => {
        cancelIdleCallback(handle)
      }
    }
  }, [prependSeq, appendSeq, deleteSeq])

  const fetchProxyPolicy = useCallback(async () => {
    const [data, mergeData, globalMergeData] = await Promise.all([
      readProfileFile(profileUid),
      readProfileFile(mergeUid).catch(() => ''),
      readProfileFile('Merge').catch(() => ''),
    ])
    const parsed = (yaml.load(data) as RawProfileForGroups | null) ?? {}
    const proxiesSeq = await readSeqConfig<RawProxyItem>(proxiesUid).catch(
      () => null,
    )
    const mergeParsed =
      (mergeData
        ? (yaml.load(mergeData) as RawProfileForGroups | null)
        : null) ?? {}
    const globalMergeParsed =
      (globalMergeData
        ? (yaml.load(globalMergeData) as RawProfileForGroups | null)
        : null) ?? {}
    const proxies = applySequenceLayer(parsed.proxies, proxiesSeq)
    const proxyNames = proxies
      .map(getNamedItemName)
      .filter(
        (name): name is string => typeof name === 'string' && name.length > 0,
      )
    const providerNames = Object.keys(
      Object.assign(
        {},
        parsed['proxy-providers'] ?? {},
        mergeParsed['proxy-providers'] ?? {},
        globalMergeParsed['proxy-providers'] ?? {},
      ),
    )
    const baseGroups = buildBaseGroupList(
      parsed,
      proxyNames,
      providerNames,
      verge?.default_rule_template,
    )

    const computedPolicyList = builtinProxyPolicies.concat(
      prependSeq.map((group: IProxyGroupConfig) => group.name),
      baseGroups
        .map((group: IProxyGroupConfig) => group.name)
        .filter((name) => !deleteSeq.includes(name)),
      appendSeq.map((group: IProxyGroupConfig) => group.name),
      proxyNames,
    )

    setProxyPolicyList(Array.from(new Set(computedPolicyList)))
  }, [
    appendSeq,
    deleteSeq,
    mergeUid,
    prependSeq,
    profileUid,
    proxiesUid,
    verge?.default_rule_template,
  ])
  const fetchProfile = useCallback(async () => {
    const [data, mergeData, globalMergeData, proxiesSeq] = await Promise.all([
      readProfileFile(profileUid),
      readProfileFile(mergeUid),
      readProfileFile('Merge'),
      readSeqConfig<RawProxyItem>(proxiesUid).catch(() => null),
    ])
    const parsed = (yaml.load(data) as RawProfileForGroups | null) ?? {}

    const originProvider = parsed['proxy-providers'] || {}

    const moreProviderObj = yaml.load(mergeData) as {
      'proxy-providers': Record<string, unknown>
    } | null
    const moreProvider = moreProviderObj?.['proxy-providers'] || {}

    const globalProviderObj = yaml.load(globalMergeData) as {
      'proxy-providers': Record<string, unknown>
    } | null
    const globalProvider = globalProviderObj?.['proxy-providers'] || {}

    const provider = Object.assign(
      {},
      originProvider,
      moreProvider,
      globalProvider,
    )

    const proxies = applySequenceLayer(parsed.proxies, proxiesSeq)
    const proxyNames = proxies
      .map(getNamedItemName)
      .filter(
        (name): name is string => typeof name === 'string' && name.length > 0,
      )

    setProxyProviderList(Object.keys(provider))
    setGroupList(
      buildBaseGroupList(
        parsed,
        proxyNames,
        Object.keys(provider),
        verge?.default_rule_template,
      ),
    )
  }, [mergeUid, profileUid, proxiesUid, verge?.default_rule_template])
  const getInterfaceNameList = useCallback(async () => {
    const list = await getNetworkInterfaces()
    setInterfaceNameList(list)
  }, [])
  useEffect(() => {
    if (!open) return
    fetchProxyPolicy()
  }, [fetchProxyPolicy, open])

  useEffect(() => {
    if (!open) return
    fetchContent()
    fetchProfile()
    getInterfaceNameList()
  }, [fetchContent, fetchProfile, getInterfaceNameList, open])

  useEffect(() => {
    return () => {
      editorRef.current?.dispose()
      editorRef.current = null
    }
  }, [])

  const validateGroup = () => {
    const group = formIns.getValues()
    if (group.name === '') {
      throw new Error(t('profiles.modals.groupsEditor.errors.nameRequired'))
    }
  }

  const cloneGroup = (group: IProxyGroupConfig): IProxyGroupConfig => ({
    ...group,
    proxies: group.proxies ? [...group.proxies] : undefined,
    use: group.use ? [...group.use] : undefined,
  })

  const getFormGroup = () => cloneGroup(formIns.getValues())

  const resetGroupForm = (group?: IProxyGroupConfig) => {
    formIns.reset({
      ...GROUP_FORM_DEFAULT_VALUES,
      ...(group ? cloneGroup(group) : {}),
    } as IProxyGroupConfig)
  }

  const assertGroupNameUnique = (
    name: string,
    ignore?: { section: 'prepend' | 'append'; name: string } | null,
  ) => {
    const sources = [
      { section: 'prepend' as const, items: prependSeq },
      { section: 'original' as const, items: groupList },
      { section: 'append' as const, items: appendSeq },
    ]

    for (const source of sources) {
      for (const item of source.items) {
        if (
          ignore &&
          source.section === ignore.section &&
          item.name === ignore.name
        ) {
          continue
        }

        if (item.name === name) {
          throw new Error(t('profiles.modals.groupsEditor.errors.nameExists'))
        }
      }
    }
  }

  const startEditGroup = (
    section: 'prepend' | 'append',
    group: IProxyGroupConfig,
  ) => {
    setEditingGroup({ section, name: group.name })
    resetGroupForm(group)
  }

  const cancelEditGroup = () => {
    setEditingGroup(null)
    resetGroupForm()
  }

  const handleAddGroup = (section: 'prepend' | 'append') => {
    try {
      validateGroup()
      const group = getFormGroup()
      assertGroupNameUnique(group.name)
      if (section === 'prepend') {
        setPrependSeq([group, ...prependSeq])
      } else {
        setAppendSeq([...appendSeq, group])
      }
    } catch (err) {
      showNotice.error(err)
    }
  }

  const handleUpdateGroup = () => {
    if (!editingGroup) return

    try {
      validateGroup()
      const group = getFormGroup()
      assertGroupNameUnique(group.name, editingGroup)
      if (editingGroup.section === 'prepend') {
        setPrependSeq((prev) =>
          prev.map((item) => (item.name === editingGroup.name ? group : item)),
        )
      } else {
        setAppendSeq((prev) =>
          prev.map((item) => (item.name === editingGroup.name ? group : item)),
        )
      }
      setEditingGroup(null)
      resetGroupForm()
    } catch (err) {
      showNotice.error(err)
    }
  }

  const handleSave = useLockFn(async () => {
    try {
      const nextData = visualization
        ? buildGroupsYaml(prependSeq, appendSeq, deleteSeq)
        : currData

      if (visualization) {
        setCurrData(nextData)
      }

      if (!(await saveProfileFile(property, nextData))) {
        await fetchContent()
        onClose()
        return
      }
      showNotice.success('shared.feedback.notifications.saved')
      setPrevData(nextData)
      onSave?.(prevData, nextData)
      onClose()
    } catch (err) {
      showNotice.error(err)
    }
  })

  return (
    <Dialog
      open={open}
      onClose={onClose}
      maxWidth="xl"
      fullWidth
      disableEnforceFocus={!visualization}
    >
      <DialogTitle>
        {
          <Box sx={{ display: 'flex', justifyContent: 'space-between' }}>
            {t('profiles.modals.groupsEditor.title')}
            <Box>
              <Button
                variant="contained"
                size="small"
                onClick={() => {
                  setVisualization((prev) => !prev)
                }}
              >
                {visualization
                  ? t('shared.editorModes.advanced')
                  : t('shared.editorModes.visualization')}
              </Button>
            </Box>
          </Box>
        }
      </DialogTitle>

      <DialogContent
        sx={{ display: 'flex', width: 'auto', height: 'calc(100vh - 185px)' }}
      >
        {visualization ? (
          <>
            <List
              sx={{
                width: '50%',
                padding: '0 10px',
              }}
            >
              <Box
                sx={{
                  height: 'calc(100% - 80px)',
                  overflowY: 'auto',
                }}
              >
                <Controller
                  name="type"
                  control={control}
                  render={({ field }) => (
                    <Item>
                      <ListItemText
                        primary={t('profiles.modals.groupsEditor.fields.type')}
                      />
                      <Autocomplete
                        size="small"
                        sx={{ width: 'calc(100% - 150px)' }}
                        options={[
                          'select',
                          'url-test',
                          'fallback',
                          'load-balance',
                          'relay',
                        ]}
                        value={field.value ?? 'select'}
                        getOptionLabel={translateStrategy}
                        renderOption={(props, option) => {
                          const { key, ...optionProps } = props
                          return (
                            <li
                              key={key}
                              {...optionProps}
                              title={translateStrategy(option)}
                            >
                              {translateStrategy(option)}
                            </li>
                          )
                        }}
                        onChange={(_, value) => value && field.onChange(value)}
                        renderInput={(params) => <TextField {...params} />}
                      />
                    </Item>
                  )}
                />
                <Controller
                  name="name"
                  control={control}
                  render={({ field }) => (
                    <Item>
                      <ListItemText
                        primary={t('profiles.modals.groupsEditor.fields.name')}
                      />
                      <TextField
                        autoComplete="new-password"
                        size="small"
                        sx={{ width: 'calc(100% - 150px)' }}
                        {...field}
                        value={field.value ?? ''}
                        error={field.value === ''}
                        required={true}
                      />
                    </Item>
                  )}
                />
                <Controller
                  name="icon"
                  control={control}
                  render={({ field }) => (
                    <Item>
                      <ListItemText
                        primary={t('profiles.modals.groupsEditor.fields.icon')}
                      />
                      <TextField
                        autoComplete="new-password"
                        size="small"
                        sx={{ width: 'calc(100% - 150px)' }}
                        {...field}
                        value={field.value ?? ''}
                      />
                    </Item>
                  )}
                />
                <Controller
                  name="proxies"
                  control={control}
                  render={({ field }) => (
                    <Item>
                      <ListItemText
                        primary={t(
                          'profiles.modals.groupsEditor.fields.proxies',
                        )}
                      />
                      <Autocomplete
                        size="small"
                        sx={{
                          width: 'calc(100% - 150px)',
                        }}
                        multiple
                        options={proxyPolicyList}
                        disableCloseOnSelect
                        value={field.value ?? []}
                        onChange={(_, value) => field.onChange(value)}
                        renderInput={(params) => <TextField {...params} />}
                        renderOption={(props, option) => {
                          const { key, ...optionProps } = props
                          return (
                            <li
                              key={key}
                              {...optionProps}
                              title={translatePolicy(option)}
                            >
                              {translatePolicy(option)}
                            </li>
                          )
                        }}
                        getOptionLabel={translatePolicy}
                      />
                    </Item>
                  )}
                />
                <Controller
                  name="use"
                  control={control}
                  render={({ field }) => (
                    <Item>
                      <ListItemText
                        primary={t(
                          'profiles.modals.groupsEditor.fields.provider',
                        )}
                      />
                      <Autocomplete
                        size="small"
                        sx={{ width: 'calc(100% - 150px)' }}
                        multiple
                        options={proxyProviderList}
                        disableCloseOnSelect
                        value={field.value ?? []}
                        onChange={(_, value) => field.onChange(value)}
                        renderInput={(params) => <TextField {...params} />}
                      />
                    </Item>
                  )}
                />
                <Controller
                  name="url"
                  control={control}
                  render={({ field }) => (
                    <Item>
                      <ListItemText
                        primary={t(
                          'profiles.modals.groupsEditor.fields.healthCheckUrl',
                        )}
                      />
                      <TextField
                        autoComplete="new-password"
                        placeholder="http://cp.cloudflare.com/generate_204"
                        size="small"
                        sx={{ width: 'calc(100% - 150px)' }}
                        {...field}
                        value={field.value ?? ''}
                      />
                    </Item>
                  )}
                />
                <Controller
                  name="expected-status"
                  control={control}
                  render={({ field }) => (
                    <Item>
                      <ListItemText
                        primary={t(
                          'profiles.modals.groupsEditor.fields.expectedStatus',
                        )}
                      />
                      <TextField
                        autoComplete="new-password"
                        placeholder="*"
                        size="small"
                        sx={{ width: 'calc(100% - 150px)' }}
                        value={field.value ?? ''}
                        onChange={(e) => {
                          field.onChange(e.target.value)
                        }}
                      />
                    </Item>
                  )}
                />
                <Controller
                  name="interval"
                  control={control}
                  render={({ field }) => (
                    <Item>
                      <ListItemText
                        primary={t(
                          'profiles.modals.groupsEditor.fields.interval',
                        )}
                      />
                      <TextField
                        autoComplete="new-password"
                        placeholder="300"
                        type="number"
                        size="small"
                        sx={{ width: 'calc(100% - 150px)' }}
                        value={field.value ?? ''}
                        onChange={(e) => {
                          field.onChange(parseOptionalNumber(e.target.value))
                        }}
                        slotProps={{
                          input: {
                            endAdornment: (
                              <InputAdornment position="end">
                                {t('shared.units.seconds')}
                              </InputAdornment>
                            ),
                          },
                        }}
                      />
                    </Item>
                  )}
                />
                <Controller
                  name="timeout"
                  control={control}
                  render={({ field }) => (
                    <Item>
                      <ListItemText primary={t('shared.labels.timeout')} />
                      <TextField
                        autoComplete="new-password"
                        placeholder="5000"
                        type="number"
                        size="small"
                        sx={{ width: 'calc(100% - 150px)' }}
                        value={field.value ?? ''}
                        onChange={(e) => {
                          field.onChange(parseOptionalNumber(e.target.value))
                        }}
                        slotProps={{
                          input: {
                            endAdornment: (
                              <InputAdornment position="end">
                                {t('shared.units.milliseconds')}
                              </InputAdornment>
                            ),
                          },
                        }}
                      />
                    </Item>
                  )}
                />
                <Controller
                  name="max-failed-times"
                  control={control}
                  render={({ field }) => (
                    <Item>
                      <ListItemText
                        primary={t(
                          'profiles.modals.groupsEditor.fields.maxFailedTimes',
                        )}
                      />
                      <TextField
                        autoComplete="new-password"
                        placeholder="5"
                        type="number"
                        size="small"
                        sx={{ width: 'calc(100% - 150px)' }}
                        value={field.value ?? ''}
                        onChange={(e) => {
                          field.onChange(parseOptionalNumber(e.target.value))
                        }}
                      />
                    </Item>
                  )}
                />
                <Controller
                  name="interface-name"
                  control={control}
                  render={({ field }) => (
                    <Item>
                      <ListItemText
                        primary={t(
                          'profiles.modals.groupsEditor.fields.interfaceName',
                        )}
                      />
                      <Autocomplete
                        size="small"
                        sx={{ width: 'calc(100% - 150px)' }}
                        options={interfaceNameList}
                        value={field.value ?? null}
                        onChange={(_, value) => field.onChange(value ?? '')}
                        renderInput={(params) => <TextField {...params} />}
                      />
                    </Item>
                  )}
                />
                <Controller
                  name="routing-mark"
                  control={control}
                  render={({ field }) => (
                    <Item>
                      <ListItemText
                        primary={t(
                          'profiles.modals.groupsEditor.fields.routingMark',
                        )}
                      />
                      <TextField
                        autoComplete="new-password"
                        type="number"
                        size="small"
                        sx={{ width: 'calc(100% - 150px)' }}
                        value={field.value ?? ''}
                        onChange={(e) => {
                          field.onChange(parseOptionalNumber(e.target.value))
                        }}
                      />
                    </Item>
                  )}
                />
                <Controller
                  name="filter"
                  control={control}
                  render={({ field }) => (
                    <Item>
                      <ListItemText
                        primary={t(
                          'profiles.modals.groupsEditor.fields.filter',
                        )}
                      />
                      <TextField
                        autoComplete="new-password"
                        size="small"
                        sx={{ width: 'calc(100% - 150px)' }}
                        {...field}
                        value={field.value ?? ''}
                      />
                    </Item>
                  )}
                />
                <Controller
                  name="exclude-filter"
                  control={control}
                  render={({ field }) => (
                    <Item>
                      <ListItemText
                        primary={t(
                          'profiles.modals.groupsEditor.fields.excludeFilter',
                        )}
                      />
                      <TextField
                        autoComplete="new-password"
                        size="small"
                        sx={{ width: 'calc(100% - 150px)' }}
                        {...field}
                        value={field.value ?? ''}
                      />
                    </Item>
                  )}
                />
                <Controller
                  name="exclude-type"
                  control={control}
                  render={({ field }) => (
                    <Item>
                      <ListItemText
                        primary={t(
                          'profiles.modals.groupsEditor.fields.excludeType',
                        )}
                      />
                      <Autocomplete
                        multiple
                        options={[
                          'Direct',
                          'Reject',
                          'RejectDrop',
                          'Compatible',
                          'Pass',
                          'Dns',
                          'Shadowsocks',
                          'ShadowsocksR',
                          'Snell',
                          'Socks5',
                          'Http',
                          'Vmess',
                          'Vless',
                          'Trojan',
                          'Hysteria',
                          'Hysteria2',
                          'WireGuard',
                          'Tuic',
                          'Mieru',
                          'Masque',
                          'AnyTLS',
                          'Sudoku',
                          'Relay',
                          'Selector',
                          'Fallback',
                          'URLTest',
                          'LoadBalance',
                          'Ssh',
                        ]}
                        size="small"
                        disableCloseOnSelect
                        sx={{ width: 'calc(100% - 150px)' }}
                        value={field.value ? field.value.split('|') : []}
                        onChange={(_, value) => {
                          field.onChange(value.join('|'))
                        }}
                        renderInput={(params) => <TextField {...params} />}
                      />
                    </Item>
                  )}
                />
                <Controller
                  name="include-all"
                  control={control}
                  render={({ field }) => (
                    <Item>
                      <ListItemText
                        primary={t(
                          'profiles.modals.groupsEditor.fields.includeAll',
                        )}
                      />
                      <Switch checked={Boolean(field.value)} {...field} />
                    </Item>
                  )}
                />
                <Controller
                  name="include-all-proxies"
                  control={control}
                  render={({ field }) => (
                    <Item>
                      <ListItemText
                        primary={t(
                          'profiles.modals.groupsEditor.fields.includeAllProxies',
                        )}
                      />
                      <Switch checked={Boolean(field.value)} {...field} />
                    </Item>
                  )}
                />
                <Controller
                  name="include-all-providers"
                  control={control}
                  render={({ field }) => (
                    <Item>
                      <ListItemText
                        primary={t(
                          'profiles.modals.groupsEditor.fields.includeAllProviders',
                        )}
                      />
                      <Switch checked={Boolean(field.value)} {...field} />
                    </Item>
                  )}
                />
                <Controller
                  name="lazy"
                  control={control}
                  render={({ field }) => (
                    <Item>
                      <ListItemText
                        primary={t('profiles.modals.groupsEditor.toggles.lazy')}
                      />
                      <Switch checked={Boolean(field.value)} {...field} />
                    </Item>
                  )}
                />
                <Controller
                  name="disable-udp"
                  control={control}
                  render={({ field }) => (
                    <Item>
                      <ListItemText
                        primary={t(
                          'profiles.modals.groupsEditor.toggles.disableUdp',
                        )}
                      />
                      <Switch checked={Boolean(field.value)} {...field} />
                    </Item>
                  )}
                />
                <Controller
                  name="hidden"
                  control={control}
                  render={({ field }) => (
                    <Item>
                      <ListItemText
                        primary={t(
                          'profiles.modals.groupsEditor.toggles.hidden',
                        )}
                      />
                      <Switch checked={Boolean(field.value)} {...field} />
                    </Item>
                  )}
                />
              </Box>
              {editingGroup ? (
                <Item>
                  <Box sx={{ display: 'flex', width: '100%', gap: 1 }}>
                    <Button
                      fullWidth
                      variant="contained"
                      startIcon={<SaveRounded />}
                      onClick={handleUpdateGroup}
                    >
                      {t('shared.actions.save')}
                    </Button>
                    <Button
                      fullWidth
                      variant="outlined"
                      startIcon={<CloseRounded />}
                      onClick={cancelEditGroup}
                    >
                      {t('shared.actions.cancel')}
                    </Button>
                  </Box>
                </Item>
              ) : (
                <>
                  <Item>
                    <Button
                      fullWidth
                      variant="contained"
                      startIcon={<VerticalAlignTopRounded />}
                      onClick={() => handleAddGroup('prepend')}
                    >
                      {t('profiles.modals.groupsEditor.actions.prepend')}
                    </Button>
                  </Item>
                  <Item>
                    <Button
                      fullWidth
                      variant="contained"
                      startIcon={<VerticalAlignBottomRounded />}
                      onClick={() => handleAddGroup('append')}
                    >
                      {t('profiles.modals.groupsEditor.actions.append')}
                    </Button>
                  </Item>
                </>
              )}
            </List>

            <List
              sx={{
                width: '50%',
                padding: '0 10px',
              }}
            >
              <BaseSearchBox onSearch={(match) => setMatch(() => match)} />
              <VirtualList
                count={
                  filteredGroupList.length +
                  (filteredPrependSeq.length > 0 ? 1 : 0) +
                  (filteredAppendSeq.length > 0 ? 1 : 0)
                }
                estimateSize={56}
                renderItem={renderItem}
                style={{ height: 'calc(100% - 24px)', marginTop: '8px' }}
              />
            </List>
          </>
        ) : (
          <MonacoEditor
            height="100%"
            language="yaml"
            value={currData}
            theme={themeMode === 'light' ? 'light' : 'vs-dark'}
            onMount={(editorInstance) => {
              editorRef.current = editorInstance
            }}
            options={{
              tabSize: 2, // 根据语言类型设置缩进大小
              minimap: {
                enabled: document.documentElement.clientWidth >= 1500, // 超过一定宽度显示minimap滚动条
              },
              mouseWheelZoom: true, // 按住Ctrl滚轮调节缩放比例
              quickSuggestions: {
                strings: true, // 字符串类型的建议
                comments: true, // 注释类型的建议
                other: true, // 其他类型的建议
              },
              padding: {
                top: 33, // 顶部padding防止遮挡snippets
              },
              fontFamily: `Fira Code, JetBrains Mono, Roboto Mono, "Source Code Pro", Consolas, Menlo, Monaco, monospace, "Courier New", "Apple Color Emoji"${
                getSystem() === 'windows' ? ', twemoji mozilla' : ''
              }`,
              fontLigatures: false, // 连字符
              smoothScrolling: true, // 平滑滚动
            }}
            onChange={(value) => setCurrData(value ?? '')}
          />
        )}
      </DialogContent>

      <DialogActions>
        <Button onClick={onClose} variant="outlined">
          {t('shared.actions.cancel')}
        </Button>

        <Button onClick={handleSave} variant="contained">
          {t('shared.actions.save')}
        </Button>
      </DialogActions>
    </Dialog>
  )
}

const Item = styled(ListItem)(() => ({
  padding: '5px 2px',
}))
