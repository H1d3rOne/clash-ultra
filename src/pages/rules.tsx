import { PlaylistAddRounded } from '@mui/icons-material'
import { Box, Button, useTheme } from '@mui/material'
import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { useTranslation } from 'react-i18next'

import {
  BaseEmpty,
  BasePage,
  BaseSearchBox,
  TooltipIcon,
  VirtualList,
  type DialogRef,
  type VirtualListHandle,
} from '@/components/base'
import { ScrollTopButton } from '@/components/layout/scroll-top-button'
import { ProviderButton } from '@/components/rule/provider-button'
import RuleTableRow, {
  RULE_TABLE_ROW_HEIGHT,
} from '@/components/rule/rule-table-row'
import { DefaultRuleTemplateViewer } from '@/components/setting/mods/default-rule-template-viewer'
import { useAllRules } from '@/hooks/use-all-rules'
import { useVisibility } from '@/hooks/use-visibility'
import { useAppRefreshers } from '@/providers/app-data-context'

const RulesPage = () => {
  const { t } = useTranslation()
  const theme = useTheme()
  const allRules = useAllRules()
  const { refreshRules, refreshRuleProviders } = useAppRefreshers()
  const [match, setMatch] = useState(() => (_: string) => true)
  const virtuosoRef = useRef<VirtualListHandle>(null)
  const defaultRuleTemplateRef = useRef<DialogRef>(null)
  const [showScrollTop, setShowScrollTop] = useState(false)
  const pageVisible = useVisibility()

  // 在组件挂载时和页面获得焦点时刷新规则数据
  useEffect(() => {
    refreshRules()
    refreshRuleProviders()

    if (pageVisible) {
      refreshRules()
      refreshRuleProviders()
    }
  }, [refreshRules, refreshRuleProviders, pageVisible])

  const filteredRules = useMemo(() => {
    return allRules.filter((item) => match(item.payload ?? ''))
  }, [allRules, match])

  const handleScroll = useCallback((e: Event) => {
    setShowScrollTop((e.target as HTMLElement).scrollTop > 100)
  }, [])

  const scrollToTop = () => {
    virtuosoRef.current?.scrollTo({ top: 0, behavior: 'smooth' })
  }

  const borderColor = theme.palette.divider
  const headerBackground = theme.palette.background.paper
  const mainSourceLabel = t('rules.page.mainSource')

  return (
    <BasePage
      full
      title={t('rules.page.title')}
      contentStyle={{
        height: '100%',
        display: 'flex',
        flexDirection: 'column',
        overflow: 'auto',
      }}
      header={
        <Box sx={{ display: 'flex', alignItems: 'center', gap: 1 }}>
          <Button
            variant="outlined"
            size="small"
            startIcon={<PlaylistAddRounded />}
            onClick={() => defaultRuleTemplateRef.current?.open()}
          >
            {t('rules.page.defaultRuleTemplate.trigger')}
          </Button>
          <ProviderButton />
          <TooltipIcon
            title="显示所有正在使用订阅的规则，按订阅去重：同一订阅只显示一份。列依次为订阅、规则内容、代理策略。"
            aria-label="规则来源说明"
            sx={{ opacity: 0.7, ml: -0.5, flexShrink: 0 }}
          />
        </Box>
      }
    >
      <DefaultRuleTemplateViewer ref={defaultRuleTemplateRef} />

      <Box
        sx={{
          pt: 1,
          mb: 0.5,
          mx: '10px',
          height: '36px',
          display: 'flex',
          alignItems: 'center',
        }}
      >
        <BaseSearchBox onSearch={(match) => setMatch(() => match)} />
      </Box>

      {/* 表头：订阅 / 规则内容 / 代理策略 */}
      <Box
        sx={{
          position: 'sticky',
          top: 0,
          zIndex: 2,
          display: 'flex',
          borderBottom: `1px solid ${borderColor}`,
          backgroundColor: headerBackground,
        }}
      >
        <Box
          sx={{
            flex: '0 0 200px',
            px: 1.5,
            py: 1,
            fontSize: 13,
            fontWeight: 600,
            color: 'text.secondary',
            borderRight: `1px solid ${borderColor}`,
          }}
        >
          {t('rules.page.columns.source')}
        </Box>
        <Box
          sx={{
            flex: 1,
            px: 1.5,
            py: 1,
            fontSize: 13,
            fontWeight: 600,
            color: 'text.secondary',
          }}
        >
          {t('rules.page.columns.content')}
        </Box>
        <Box
          sx={{
            flex: '0 0 200px',
            px: 1.5,
            py: 1,
            fontSize: 13,
            fontWeight: 600,
            color: 'text.secondary',
            borderLeft: `1px solid ${borderColor}`,
          }}
        >
          {t('rules.page.columns.proxyPolicy')}
        </Box>
      </Box>

      {filteredRules.length > 0 ? (
        <>
          <VirtualList
            ref={virtuosoRef}
            count={filteredRules.length}
            estimateSize={RULE_TABLE_ROW_HEIGHT}
            renderItem={(i) => (
              <RuleTableRow
                value={filteredRules[i]}
                mainSourceLabel={mainSourceLabel}
                borderColor={borderColor}
              />
            )}
            style={{ flex: 1 }}
            onScroll={handleScroll}
          />
          <ScrollTopButton onClick={scrollToTop} show={showScrollTop} />
        </>
      ) : (
        <BaseEmpty />
      )}
    </BasePage>
  )
}

export default RulesPage
