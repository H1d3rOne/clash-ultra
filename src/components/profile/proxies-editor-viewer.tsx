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
  VerticalAlignBottomRounded,
  VerticalAlignTopRounded,
} from '@mui/icons-material'
import {
  Box,
  Button,
  Dialog,
  DialogActions,
  DialogContent,
  DialogTitle,
  List,
  ListItem,
  TextField,
  styled,
} from '@mui/material'
import { useLockFn } from 'ahooks'
import yaml from 'js-yaml'
import {
  startTransition,
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
} from 'react'
import { useTranslation } from 'react-i18next'

import { BaseSearchBox, MonacoEditor, VirtualList } from '@/components/base'
import { ProxyItem } from '@/components/profile/proxy-item'
import { ProxyYamlEditor } from '@/components/profile/proxy-yaml-editor'
import { readProfileFile, saveProfileFile } from '@/services/cmds'
import { showNotice } from '@/services/notice-service'
import { useThemeMode } from '@/services/states'
import type { MonacoEditorInstance } from '@/types/monaco'
import { createUniqueProxyName } from '@/utils/clipboard-bare-nodes'
import getSystem from '@/utils/get-system'
import parseUri from '@/utils/uri-parser'

interface Props {
  profileUid: string
  property: string
  open: boolean
  onClose: () => void
  onSave?: (prev?: string, curr?: string) => void
}

type EditSource = 'prepend' | 'original' | 'append'
interface EditingProxy {
  source: EditSource
  oldName: string
  proxy: IProxyConfig
}

export const ProxiesEditorViewer = (props: Props) => {
  const { profileUid, property, open, onClose, onSave } = props
  const { t } = useTranslation()
  const themeMode = useThemeMode()
  const editorRef = useRef<MonacoEditorInstance | null>(null)
  const [prevData, setPrevData] = useState('')
  const [currData, setCurrData] = useState('')
  const [visualization, setVisualization] = useState(true)
  const [match, setMatch] = useState(() => (_: string) => true)
  const [proxyUri, setProxyUri] = useState<string>('')
  const [editing, setEditing] = useState<EditingProxy | null>(null)

  const [proxyList, setProxyList] = useState<IProxyConfig[]>([])
  const [prependSeq, setPrependSeq] = useState<IProxyConfig[]>([])
  const [appendSeq, setAppendSeq] = useState<IProxyConfig[]>([])
  const [deleteSeq, setDeleteSeq] = useState<string[]>([])

  const filteredPrependSeq = useMemo(
    () => prependSeq.filter((proxy) => match(proxy.name)),
    [prependSeq, match],
  )
  const filteredProxyList = useMemo(
    () => proxyList.filter((proxy) => match(proxy.name)),
    [proxyList, match],
  )
  const filteredAppendSeq = useMemo(
    () => appendSeq.filter((proxy) => match(proxy.name)),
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
                <ProxyItem
                  key={item.name}
                  type="prepend"
                  proxy={item}
                  onEdit={() =>
                    setEditing({
                      source: 'prepend',
                      oldName: item.name,
                      proxy: item,
                    })
                  }
                  onDelete={() => {
                    setPrependSeq(
                      prependSeq.filter((v) => v.name !== item.name),
                    )
                  }}
                />
              )
            })}
          </SortableContext>
        </DndContext>
      )
    } else if (index < filteredProxyList.length + shift) {
      const newIndex = index - shift
      return (
        <ProxyItem
          key={filteredProxyList[newIndex].name}
          type={
            deleteSeq.includes(filteredProxyList[newIndex].name)
              ? 'delete'
              : 'original'
          }
          proxy={filteredProxyList[newIndex]}
          onEdit={() =>
            setEditing({
              source: 'original',
              oldName: filteredProxyList[newIndex].name,
              proxy: filteredProxyList[newIndex],
            })
          }
          onDelete={() => {
            if (deleteSeq.includes(filteredProxyList[newIndex].name)) {
              setDeleteSeq(
                deleteSeq.filter((v) => v !== filteredProxyList[newIndex].name),
              )
            } else {
              setDeleteSeq((prev) => [
                ...prev,
                filteredProxyList[newIndex].name,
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
                <ProxyItem
                  key={item.name}
                  type="append"
                  proxy={item}
                  onEdit={() =>
                    setEditing({
                      source: 'append',
                      oldName: item.name,
                      proxy: item,
                    })
                  }
                  onDelete={() => {
                    setAppendSeq(appendSeq.filter((v) => v.name !== item.name))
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
    list: IProxyConfig[],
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
  // 优化：异步分片解析，避免主线程阻塞，解析完成后批量setState
  // 节点名在 Clash 配置里是唯一标识，导入时必须避开订阅已有节点以及本批次
  // 先前的节点名；同名一律加 " 2"、" 3" 后缀，而不是直接丢弃节点。
  const handleParseAsync = (
    cb: (proxies: IProxyConfig[]) => void,
    targetLabel: string,
  ) => {
    const proxies: IProxyConfig[] = []
    const usedNames = new Set<string>([
      ...proxyList.map((proxy) => proxy.name),
      ...prependSeq.map((proxy) => proxy.name),
      ...appendSeq.map((proxy) => proxy.name),
    ])
    let uris: string
    try {
      uris = atob(proxyUri)
    } catch {
      uris = proxyUri
    }
    // 过滤空行，避免 "\n" 或空输入被算成一条解析失败
    const lines = uris
      .split('\n')
      .map((line) => line.trim())
      .filter((line) => line.length > 0)
    if (lines.length === 0) {
      showNotice.error('没有可导入的节点，请先粘贴节点分享链接')
      return
    }
    let idx = 0
    let failed = 0
    const batchSize = 50
    let parseTimer: number | undefined

    const parseBatch = () => {
      const end = Math.min(idx + batchSize, lines.length)
      for (; idx < end; idx++) {
        const uri = lines[idx]
        try {
          const proxy = parseUri(uri)
          const name = createUniqueProxyName(proxy.name, usedNames)
          proxies.push({ ...proxy, name })
        } catch (err) {
          failed += 1
          console.warn(
            '[ProxiesEditorViewer] parseUri failed for line:',
            uri,
            err,
          )
          // 不阻塞主流程
        }
      }
      if (idx < lines.length) {
        parseTimer = window.setTimeout(parseBatch, 0)
      } else {
        if (parseTimer !== undefined) {
          clearTimeout(parseTimer)
          parseTimer = undefined
        }
        cb(proxies)
        if (proxies.length === 0) {
          showNotice.error(`导入失败：${failed} 行都不是有效的节点分享链接`)
        } else if (failed > 0) {
          showNotice.info(
            `已添加 ${proxies.length} 个节点到${targetLabel}，${failed} 行无效；点击保存后生效`,
          )
        } else {
          showNotice.success(
            `已添加 ${proxies.length} 个节点到${targetLabel}，点击保存后生效`,
          )
        }
      }
    }
    parseBatch()
  }
  // 保存单节点编辑：按编辑前的 name 定位，替换为编辑后的节点
  const handleEditSave = (updated: IProxyConfig) => {
    if (!editing) return
    const { source, oldName } = editing
    const replaceByName = (list: IProxyConfig[]) =>
      list.map((item) => (item.name === oldName ? updated : item))

    if (source === 'prepend') {
      setPrependSeq(replaceByName)
    } else if (source === 'append') {
      setAppendSeq(replaceByName)
    } else {
      setProxyList(replaceByName)
      // 原节点若已标记删除且改名，同步 delete 列表里的名字
      if (updated.name !== oldName) {
        setDeleteSeq((prev) =>
          prev.map((name) => (name === oldName ? updated.name : name)),
        )
      }
    }
  }

  const fetchProfile = useCallback(async () => {
    const data = await readProfileFile(profileUid)

    const originProxiesObj = yaml.load(data) as {
      proxies: IProxyConfig[]
    } | null

    setProxyList(originProxiesObj?.proxies || [])
  }, [profileUid])

  const fetchContent = useCallback(async () => {
    const data = await readProfileFile(property)
    const obj = yaml.load(data) as ISeqProfileConfig | null

    setPrependSeq(obj?.prepend || [])
    setAppendSeq(obj?.append || [])
    setDeleteSeq(obj?.delete || [])

    setPrevData(data)
    setCurrData(data)
  }, [property])

  useEffect(() => {
    if (currData === '' || visualization !== true) {
      return
    }

    const obj = yaml.load(currData) as ISeqProfileConfig | null
    startTransition(() => {
      setPrependSeq(obj?.prepend ?? [])
      setAppendSeq(obj?.append ?? [])
      setDeleteSeq(obj?.delete ?? [])
    })
  }, [currData, visualization])

  useEffect(() => {
    if (!(prependSeq && appendSeq && deleteSeq)) {
      return
    }

    const serialize = () => {
      try {
        setCurrData(
          yaml.dump(
            { prepend: prependSeq, append: appendSeq, delete: deleteSeq },
            { forceQuotes: true },
          ),
        )
      } catch (e) {
        console.warn('[ProxiesEditorViewer] yaml.dump failed:', e)
        // 防止异常导致UI卡死
      }
    }
    let idleId: number | undefined
    let timeoutId: number | undefined
    if (window.requestIdleCallback) {
      idleId = window.requestIdleCallback(serialize)
    } else {
      timeoutId = window.setTimeout(serialize, 0)
    }
    return () => {
      if (idleId !== undefined && window.cancelIdleCallback) {
        window.cancelIdleCallback(idleId)
      }
      if (timeoutId !== undefined) {
        clearTimeout(timeoutId)
      }
    }
  }, [prependSeq, appendSeq, deleteSeq])

  useEffect(() => {
    if (!open) return
    fetchContent()
    fetchProfile()
  }, [fetchContent, fetchProfile, open])

  useEffect(() => {
    return () => {
      editorRef.current?.dispose()
      editorRef.current = null
    }
  }, [])

  const handleSave = useLockFn(async () => {
    try {
      if (!(await saveProfileFile(property, currData))) {
        await fetchContent()
        onClose()
        return
      }
      showNotice.success('shared.feedback.notifications.saved')
      onSave?.(prevData, currData)
      onClose()
    } catch (err) {
      showNotice.error(err)
    }
  })

  return (
    <>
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
              {t('profiles.modals.proxiesEditor.title')}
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
                  <Item>
                    <TextField
                      autoComplete="new-password"
                      placeholder={t(
                        'profiles.modals.proxiesEditor.placeholders.multiUri',
                      )}
                      fullWidth
                      rows={9}
                      multiline
                      size="small"
                      onChange={(e) => setProxyUri(e.target.value)}
                    />
                  </Item>
                </Box>
                <Item>
                  <Button
                    fullWidth
                    variant="contained"
                    startIcon={<VerticalAlignTopRounded />}
                    onClick={() => {
                      handleParseAsync((proxies) => {
                        setPrependSeq((prev) => [...proxies, ...prev])
                      }, '顶部')
                    }}
                  >
                    {t('profiles.modals.proxiesEditor.actions.prepend')}
                  </Button>
                </Item>
                <Item>
                  <Button
                    fullWidth
                    variant="contained"
                    startIcon={<VerticalAlignBottomRounded />}
                    onClick={() => {
                      handleParseAsync((proxies) => {
                        setAppendSeq((prev) => [...prev, ...proxies])
                      }, '底部')
                    }}
                  >
                    {t('profiles.modals.proxiesEditor.actions.append')}
                  </Button>
                </Item>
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
                    filteredProxyList.length +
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

      <ProxyYamlEditor
        open={!!editing}
        proxy={editing?.proxy ?? null}
        onClose={() => setEditing(null)}
        onSave={handleEditSave}
      />
    </>
  )
}

const Item = styled(ListItem)(() => ({
  padding: '5px 2px',
}))
