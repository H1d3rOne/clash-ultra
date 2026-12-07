import {
  ArrowDownwardRounded,
  ArrowUpwardRounded,
  CloudDownloadRounded,
  CloudUploadRounded,
  LinkRounded,
  MemoryRounded,
} from '@mui/icons-material'
import {
  Box,
  ButtonBase,
  Grid,
  type PaletteColor,
  Paper,
  Typography,
  alpha,
  useTheme,
} from '@mui/material'
import { type ReactNode, memo, useMemo, useRef } from 'react'
import { useTranslation } from 'react-i18next'

import { TrafficErrorBoundary } from '@/components/shared/traffic-error-boundary'
import { useVerge } from '@/hooks/use-app-config'
import { useConnectionSummaryData } from '@/hooks/use-connection-data'
import { useMemoryData } from '@/hooks/use-memory-data'
import { useTrafficData } from '@/hooks/use-traffic-data'
import { useVisibility } from '@/hooks/use-visibility'
import parseTraffic from '@/utils/parse-traffic'

import {
  EnhancedCanvasTrafficGraph,
  type EnhancedCanvasTrafficGraphRef,
} from './enhanced-canvas-traffic-graph'

interface StatCardProps {
  icon: ReactNode
  title: string
  value: string | number
  unit: string
  color: 'primary' | 'secondary' | 'error' | 'warning' | 'info' | 'success'
  onClick?: () => void
}

declare global {
  interface Window {
    animationFrameId?: number
    lastTrafficData?: {
      up: number
      down: number
    }
  }
}

const CompactStatCard = memo(
  ({ icon, title, value, unit, color, onClick }: StatCardProps) => {
    const theme = useTheme()
    const palette = theme.palette
    const colorValue = useMemo(() => {
      const candidate = palette[color as keyof typeof palette]
      return candidate && typeof candidate === 'object' && 'main' in candidate
        ? (candidate as PaletteColor).main
        : palette.primary.main
    }, [palette, color])

    return (
      <ButtonBase
        onClick={onClick}
        disabled={!onClick}
        aria-label={onClick ? `${title}: ${value} ${unit}` : undefined}
        sx={{
          width: '100%',
          minWidth: 0,
          minHeight: 62,
          p: 1.25,
          display: 'flex',
          alignItems: 'center',
          gap: 1.25,
          textAlign: 'left',
          borderRadius: 2,
          border: '1px solid',
          borderColor: alpha(palette.text.primary, 0.07),
          bgcolor: palette.background.paper,
          transition: 'border-color 160ms ease, background-color 160ms ease',
          '&:hover': onClick
            ? {
                borderColor: alpha(colorValue, 0.28),
                bgcolor: alpha(colorValue, 0.035),
              }
            : {},
        }}
      >
        <Box
          aria-hidden="true"
          sx={{
            width: 34,
            height: 34,
            borderRadius: 1.5,
            display: 'grid',
            placeItems: 'center',
            flexShrink: 0,
            color: colorValue,
            bgcolor: alpha(colorValue, 0.1),
            '& .MuiSvgIcon-root': { fontSize: 18 },
          }}
        >
          {icon}
        </Box>
        <Box sx={{ minWidth: 0 }}>
          <Typography
            variant="caption"
            color="text.secondary"
            noWrap
            sx={{ display: 'block', mb: 0.125 }}
          >
            {title}
          </Typography>
          <Box sx={{ display: 'flex', alignItems: 'baseline', gap: 0.5 }}>
            <Typography
              variant="body1"
              noWrap
              sx={{ fontWeight: 680, fontVariantNumeric: 'tabular-nums' }}
            >
              {value}
            </Typography>
            <Typography variant="caption" color="text.secondary" noWrap>
              {unit}
            </Typography>
          </Box>
        </Box>
      </ButtonBase>
    )
  },
)

CompactStatCard.displayName = 'CompactStatCard'

export const EnhancedTrafficStats = () => {
  const { t } = useTranslation()
  const theme = useTheme()
  const { verge } = useVerge()
  const trafficRef = useRef<EnhancedCanvasTrafficGraphRef>(null)
  const pageVisible = useVisibility()
  const trafficGraph = verge?.traffic_graph ?? true

  const {
    response: { data: traffic },
  } = useTrafficData({ enabled: trafficGraph && pageVisible })
  const {
    response: { data: memory },
  } = useMemoryData({ enabled: pageVisible })
  const {
    response: { data: connectionSummary },
  } = useConnectionSummaryData({ enabled: pageVisible })

  const parsedData = useMemo(() => {
    const [up, upUnit] = parseTraffic(traffic?.up || 0)
    const [down, downUnit] = parseTraffic(traffic?.down || 0)
    const [inuse, inuseUnit] = parseTraffic(memory?.inuse || 0)
    const [uploadTotal, uploadTotalUnit] = parseTraffic(traffic?.upTotal || 0)
    const [downloadTotal, downloadTotalUnit] = parseTraffic(
      traffic?.downTotal || 0,
    )

    return {
      up,
      upUnit,
      down,
      downUnit,
      inuse,
      inuseUnit,
      uploadTotal,
      uploadTotalUnit,
      downloadTotal,
      downloadTotalUnit,
      connectionsCount: connectionSummary?.activeConnectionCount,
    }
  }, [traffic, memory, connectionSummary])

  const trafficGraphComponent = useMemo(() => {
    if (!trafficGraph || !pageVisible) return null

    return (
      <ButtonBase
        onClick={() => trafficRef.current?.toggleStyle()}
        aria-label="切换流量图样式"
        sx={{
          display: 'block',
          width: '100%',
          height: 132,
          p: 0,
          overflow: 'hidden',
          textAlign: 'left',
          borderRadius: 2,
          border: '1px solid',
          borderColor: alpha(theme.palette.text.primary, 0.07),
          bgcolor: theme.palette.background.paper,
          transition: 'border-color 160ms ease',
          '&:hover': { borderColor: alpha(theme.palette.primary.main, 0.22) },
        }}
      >
        <EnhancedCanvasTrafficGraph ref={trafficRef} />
      </ButtonBase>
    )
  }, [trafficGraph, pageVisible, theme.palette])

  const statCards = useMemo(
    () => [
      {
        icon: <ArrowUpwardRounded fontSize="small" />,
        title: t('home.components.traffic.metrics.uploadSpeed'),
        value: parsedData.up,
        unit: `${parsedData.upUnit}/s`,
        color: 'secondary' as const,
      },
      {
        icon: <ArrowDownwardRounded fontSize="small" />,
        title: t('home.components.traffic.metrics.downloadSpeed'),
        value: parsedData.down,
        unit: `${parsedData.downUnit}/s`,
        color: 'primary' as const,
      },
      {
        icon: <LinkRounded fontSize="small" />,
        title: t('home.components.traffic.metrics.activeConnections'),
        value: parsedData.connectionsCount,
        unit: '',
        color: 'success' as const,
      },
      {
        icon: <CloudUploadRounded fontSize="small" />,
        title: t('shared.labels.uploaded'),
        value: parsedData.uploadTotal,
        unit: parsedData.uploadTotalUnit,
        color: 'secondary' as const,
      },
      {
        icon: <CloudDownloadRounded fontSize="small" />,
        title: t('shared.labels.downloaded'),
        value: parsedData.downloadTotal,
        unit: parsedData.downloadTotalUnit,
        color: 'primary' as const,
      },
      {
        icon: <MemoryRounded fontSize="small" />,
        title: t('home.components.traffic.metrics.memoryUsage'),
        value: parsedData.inuse,
        unit: parsedData.inuseUnit,
        color: 'error' as const,
      },
    ],
    [t, parsedData],
  )

  return (
    <TrafficErrorBoundary
      onError={(error, errorInfo) => {
        console.error('[EnhancedTrafficStats] 组件错误:', error, errorInfo)
      }}
    >
      <Grid container spacing={1} columns={{ xs: 8, sm: 8, md: 12 }}>
        {trafficGraph && (
          <Grid size={12}>
            <Paper elevation={0} sx={{ p: 0, bgcolor: 'transparent' }}>
              {trafficGraphComponent}
            </Paper>
          </Grid>
        )}
        {statCards.map((card) => (
          <Grid key={card.title} size={4}>
            <CompactStatCard {...card} />
          </Grid>
        ))}
      </Grid>
    </TrafficErrorBoundary>
  )
}
