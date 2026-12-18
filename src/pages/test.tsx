import {
  closestCenter,
  DndContext,
  DragEndEvent,
  KeyboardSensor,
  PointerSensor,
  useSensor,
  useSensors,
} from '@dnd-kit/core'
import { SortableContext, sortableKeyboardCoordinates } from '@dnd-kit/sortable'
import { Box, Button, Grid } from '@mui/material'
import { emit } from '@tauri-apps/api/event'
import { nanoid } from 'nanoid'
import { useEffect, useMemo, useRef, useState } from 'react'
import { useTranslation } from 'react-i18next'

// test icons
import apple from '@/assets/image/test/apple.svg?raw'
import github from '@/assets/image/test/github.svg?raw'
import google from '@/assets/image/test/google.svg?raw'
import youtube from '@/assets/image/test/youtube.svg?raw'
import { BasePage } from '@/components/base'
import { ScrollTopButton } from '@/components/layout/scroll-top-button'
import { TestItem } from '@/components/test/test-item'
import { TestViewer, TestViewerRef } from '@/components/test/test-viewer'
import { useVerge } from '@/hooks/use-app-config'

const TestPage = () => {
  const { t } = useTranslation()
  const sensors = useSensors(
    useSensor(PointerSensor, {
      activationConstraint: { distance: 8 },
    }),
    useSensor(KeyboardSensor, {
      coordinateGetter: sortableKeyboardCoordinates,
    }),
  )
  const { verge, mutateVerge, patchVerge } = useVerge()

  // 端口代理模式下，测试入口跟随节点页当前选中的端口代理出口，
  // 让测试流量与该端口的正常使用完全一致（由绑定订阅的规则/节点处理）。
  const activePortProxy = useMemo(() => {
    if (verge?.enable_system_proxy || verge?.enable_tun_mode) return undefined
    const activeKey = (() => {
      try {
        return localStorage.getItem('proxy-active-view-key')
      } catch {
        return null
      }
    })()
    const portProxies = verge?.port_proxies ?? []
    const enabled = portProxies.filter(
      (item) => item.enabled !== false && Boolean(item.port),
    )
    if (enabled.length === 0) return undefined

    if (activeKey?.startsWith('port:')) {
      const id = activeKey.slice('port:'.length)
      const matched = enabled.find(
        (item) => (item.id || String(item.port)) === id,
      )
      if (matched) return matched
    }
    // 没有匹配的当前视图时回退到第一个启用的端口代理，保证有出口可用
    return enabled[0]
  }, [verge?.enable_system_proxy, verge?.enable_tun_mode, verge?.port_proxies])

  // test list
  const testList = useMemo(
    () =>
      verge?.test_list ?? [
        {
          uid: nanoid(),
          name: 'Apple',
          url: 'https://www.apple.com',
          icon: apple,
        },
        {
          uid: nanoid(),
          name: 'GitHub',
          url: 'https://www.github.com',
          icon: github,
        },
        {
          uid: nanoid(),
          name: 'Google',
          url: 'https://www.google.com',
          icon: google,
        },
        {
          uid: nanoid(),
          name: 'YouTube',
          url: 'https://www.youtube.com',
          icon: youtube,
        },
      ],
    [verge],
  )

  const onTestListItemChange = (
    uid: string,
    patch?: Partial<IVergeTestItem>,
  ) => {
    if (patch) {
      const newList = testList.map((x) => {
        if (x.uid === uid) {
          return { ...x, ...patch }
        }
        return x
      })
      mutateVerge(
        (prev) => (prev ? { ...prev, test_list: newList } : prev),
        false,
      )
    } else {
      mutateVerge()
    }
  }

  const onDeleteTestListItem = (uid: string) => {
    const newList = testList.filter((x) => x.uid !== uid)
    patchVerge({ test_list: newList })
    mutateVerge(
      (prev) => (prev ? { ...prev, test_list: newList } : prev),
      false,
    )
  }

  const reorder = (list: any[], startIndex: number, endIndex: number) => {
    const result = Array.from(list)
    const [removed] = result.splice(startIndex, 1)
    result.splice(endIndex, 0, removed)
    return result
  }

  const onDragEnd = async (event: DragEndEvent) => {
    const { active, over } = event
    if (over) {
      if (active.id !== over.id) {
        const old_index = testList.findIndex((x) => x.uid === active.id)
        const new_index = testList.findIndex((x) => x.uid === over.id)
        if (old_index < 0 || new_index < 0) {
          return
        }
        const newList = reorder(testList, old_index, new_index)
        await mutateVerge(
          (prev) => (prev ? { ...prev, test_list: newList } : prev),
          false,
        )
        await patchVerge({ test_list: newList })
      }
    }
  }

  useEffect(() => {
    if (!verge) return
    if (!verge?.test_list) {
      patchVerge({ test_list: testList })
    }
  }, [verge, patchVerge, testList])

  useEffect(() => {
    const root = document.documentElement
    root.setAttribute('data-ultra-active-page', 'test')

    return () => {
      if (root.getAttribute('data-ultra-active-page') === 'test') {
        root.removeAttribute('data-ultra-active-page')
      }
    }
  }, [])

  const viewerRef = useRef<TestViewerRef>(null)
  const [showScrollTop, setShowScrollTop] = useState(false)
  const containerRef = useRef<HTMLDivElement>(null)

  const scrollToTop = () => {
    containerRef.current?.scrollTo({
      top: 0,
      behavior: 'smooth',
    })
  }

  const handleScroll = (e: any) => {
    setShowScrollTop(e.target.scrollTop > 100)
  }

  return (
    <BasePage
      full
      className="test-page-shell"
      title={t('tests.page.title')}
      header={
        <Box sx={{ display: 'flex', alignItems: 'center', gap: 1 }}>
          {activePortProxy && (
            <Box
              component="span"
              sx={{ fontSize: 12, color: 'text.secondary' }}
            >
              {`测试出口：${activePortProxy.name || activePortProxy.subscriptionName || '端口代理'} : ${activePortProxy.port}`}
            </Box>
          )}
          <Button
            variant="contained"
            size="small"
            onClick={() => emit('ultra://test-all')}
          >
            {t('tests.page.actions.testAll')}
          </Button>
          <Button
            variant="contained"
            size="small"
            onClick={() => viewerRef.current?.create()}
          >
            {t('shared.actions.new')}
          </Button>
        </Box>
      }
    >
      <Box
        className="test-page__list"
        ref={containerRef}
        onScroll={handleScroll}
        sx={({ palette }) => ({
          pt: 1.25,
          mb: 0.5,
          px: '10px',
          height: 'calc(100vh - 100px)',
          overflow: 'auto',
          position: 'relative',
          ...(palette.mode === 'dark'
            ? {
                background: 'transparent !important',
                boxShadow: 'none !important',
                backdropFilter: 'none !important',
                WebkitBackdropFilter: 'none !important',
                '&::before, &::after': {
                  content: '""',
                  display: 'none !important',
                  background: 'none !important',
                  opacity: '0 !important',
                },
              }
            : {}),
        })}
      >
        <DndContext
          sensors={sensors}
          collisionDetection={closestCenter}
          onDragEnd={onDragEnd}
        >
          <Box sx={{ mb: 4.5 }}>
            <Grid container spacing={{ xs: 1, lg: 1 }}>
              <SortableContext
                items={testList.map((x) => {
                  return x.uid
                })}
              >
                {testList.map((item) => (
                  <Grid
                    component={'div'}
                    size={{ xs: 6, lg: 2, sm: 4, md: 3 }}
                    key={item.uid}
                  >
                    <TestItem
                      id={item.uid}
                      itemData={item}
                      onEdit={() => viewerRef.current?.edit(item)}
                      onDelete={onDeleteTestListItem}
                      proxyPort={activePortProxy?.port}
                      proxyType={activePortProxy?.type}
                    />
                  </Grid>
                ))}
              </SortableContext>
            </Grid>
          </Box>
        </DndContext>

        <ScrollTopButton
          onClick={scrollToTop}
          show={showScrollTop}
          sx={{
            position: 'absolute',
            bottom: '20px',
            left: '20px',
            zIndex: 1000,
          }}
        />
      </Box>
      <TestViewer ref={viewerRef} onChange={onTestListItemChange} />
    </BasePage>
  )
}

export default TestPage
