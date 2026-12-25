import {
  Box,
  Tooltip,
  Typography,
  alpha,
  keyframes,
  useTheme,
} from '@mui/material'
import { useLockFn } from 'ahooks'
import { ReactNode, useCallback, useMemo } from 'react'
import { useTranslation } from 'react-i18next'
import { useNavigate } from 'react-router'

import { useVerge } from '@/hooks/use-app-config'
import { useClash } from '@/hooks/use-clash'
import {
  useConnectionActiveData,
  useConnectionData,
} from '@/hooks/use-connection-data'
import { useMemoryData } from '@/hooks/use-memory-data'
import { useProfiles } from '@/hooks/use-profiles'
import { useVisibility } from '@/hooks/use-visibility'
import {
  useAppRefreshers,
  useClashConfigData,
  useProxiesData,
  useSystemData,
} from '@/providers/app-data-context'
import delayManager from '@/services/delay'
import parseTraffic from '@/utils/parse-traffic'
import {
  formatRuntimeConnectionRouteLabel,
  findLatestPortProxyRuntimeConnectionRoute,
  findLatestRuntimeConnectionRoute,
  stripRuntimeProfilePrefix,
} from '@/utils/proxy-runtime-connection'

const travel = keyframes`
  from { offset-distance: 0%; }
  to { offset-distance: 100%; }
`

// 海岸线节点色：入口中性、内核品牌、代理暖色、互联网冷色。
// 默认主题按浅/深模式取色；漫画、赛博朋克、玻璃等预设仍沿用主题令牌。
const COASTLINE_NODE_PALETTE = {
  light: {
    host: '#5F7583',
    core: '#167C69',
    proxy: '#B05C3D',
    internet: '#4A64A8',
  },
  dark: {
    host: '#A6C0CB',
    core: '#57CDB0',
    proxy: '#F2A17E',
    internet: '#9AB4FF',
  },
} as const

// viewBox 坐标：宽 1200、竖直中线 160（高 320，preserveAspectRatio none 拉伸填充）
const VB_W = 1200
const VB_H = 320
const VB_MID_Y = 160
const FLUX_STAGE_HEIGHT = 272
// 轨道百分比分布范围
const TRACK_START = 10
const TRACK_END = 90
const FLUX_DOT_DURATION = 3.2
const PARALLEL_HOST_LEFT = 8
const PARALLEL_CORE_LEFT = 32
const PARALLEL_PROXY_CENTER_LEFT = 62
const PARALLEL_INTERNET_LEFT = 90

const orbLeftPercent = (index: number, count: number) =>
  count <= 1
    ? 50
    : TRACK_START + (TRACK_END - TRACK_START) * (index / (count - 1))

// 在两点之间绘制带轻微起伏的链路光束
const buildBeam = (x0: number, x1: number) => {
  const dx = x1 - x0
  return `M${x0},${VB_MID_Y} C${x0 + dx * 0.35},${VB_MID_Y - 12} ${
    x1 - dx * 0.35
  },${VB_MID_Y + 12} ${x1},${VB_MID_Y}`
}

type ProxyBeamKind = 'toProxy' | 'fromProxy'

const resolveBeamSign = (
  y0: number,
  y1: number,
  kind: ProxyBeamKind,
  branchSign = 0,
) => {
  if (branchSign !== 0) return branchSign
  const midOffset = (y0 + y1) / 2 - VB_MID_Y
  if (Math.abs(midOffset) > 1) return Math.sign(midOffset)
  return kind === 'toProxy' ? -1 : 1
}

const getProxyBeamControls = (
  x0: number,
  y0: number,
  x1: number,
  y1: number,
  kind: ProxyBeamKind,
  branchSign = 0,
) => {
  const dx = x1 - x0
  const sign = resolveBeamSign(y0, y1, kind, branchSign)
  const bow = Math.min(24, Math.max(10, Math.abs(dx) * 0.018))

  if (kind === 'toProxy') {
    return {
      c1x: x0 + dx * 0.42,
      c1y: y0 + sign * bow,
      c2x: x1 - dx * 0.32,
      c2y: y1,
    }
  }

  return {
    c1x: x0 + dx * 0.32,
    c1y: y0,
    c2x: x1 - dx * 0.42,
    c2y: y1 + sign * bow,
  }
}

// 代理节点前后使用三次贝塞尔，保证在代理节点处近似水平衔接，避免生硬折线感
const buildProxyBeam = (
  x0: number,
  y0: number,
  x1: number,
  y1: number,
  kind: ProxyBeamKind,
  branchSign = 0,
) => {
  const { c1x, c1y, c2x, c2y } = getProxyBeamControls(
    x0,
    y0,
    x1,
    y1,
    kind,
    branchSign,
  )
  return `M${x0},${y0} C${c1x},${c1y} ${c2x},${c2y} ${x1},${y1}`
}

const percentToViewBoxX = (percent: number) => (VB_W / 100) * percent
const percentToViewBoxY = (percent: number) => (VB_H / 100) * percent
const getProxyBeamLength = (
  x0: number,
  y0: number,
  x1: number,
  y1: number,
  kind: ProxyBeamKind,
  branchSign = 0,
) => {
  const { c1x, c1y, c2x, c2y } = getProxyBeamControls(
    x0,
    y0,
    x1,
    y1,
    kind,
    branchSign,
  )
  let length = 0
  let prevX = x0
  let prevY = y0

  for (let i = 1; i <= 18; i++) {
    const t = i / 18
    const mt = 1 - t
    const x =
      mt * mt * mt * x0 +
      3 * mt * mt * t * c1x +
      3 * mt * t * t * c2x +
      t * t * t * x1
    const y =
      mt * mt * mt * y0 +
      3 * mt * mt * t * c1y +
      3 * mt * t * t * c2y +
      t * t * t * y1
    length += Math.hypot(x - prevX, y - prevY)
    prevX = x
    prevY = y
  }

  return length
}

const getFluxDotDuration = (
  x0: number,
  y0: number,
  x1: number,
  y1: number,
  baseLength: number,
  kind: ProxyBeamKind,
  branchSign = 0,
) =>
  Number(
    (
      (FLUX_DOT_DURATION *
        getProxyBeamLength(x0, y0, x1, y1, kind, branchSign)) /
      baseLength
    ).toFixed(2),
  )

// 端口代理节点固定大小与垂直间距（不随数量缩小，超出可视区时容器内滚动）
// 间距 76px = 原来 3 个端口代理时的节点间距（top 22%/50%/78%），保持视觉一致
const PORT_PROXY_NODE_SIZE = 52
const PORT_PROXY_ITEM_STEP = 76

const getParallelProxyMetrics = (count: number) => {
  const safeCount = Math.max(1, count)
  // 所有端口代理在内核右侧排成一竖列，节点大小/样式固定；
  // 每条支路都是「内核 → 代理 → 互联网」的独立并联光束，不画代理之间的连线。
  const columns = 1
  const rows = safeCount
  const nodeSize = PORT_PROXY_NODE_SIZE

  // 内容高度按节点数线性增长；可视区高度固定，超出时由容器内部滚动。
  // 不设下限为 FLUX_STAGE_HEIGHT——容器实际可视区还要扣标题栏/padding，
  // 否则 3 个节点时也会因内容虚高出现滚动条。
  const contentHeight = rows * PORT_PROXY_ITEM_STEP
  // 可视内容高度：内容不足时撑满可视区（节点组居中），超出时用内容高度
  const visibleHeight = Math.max(contentHeight, FLUX_STAGE_HEIGHT)
  const groupHeight = (rows - 1) * PORT_PROXY_ITEM_STEP + nodeSize
  const startOffset = (visibleHeight - groupHeight) / 2 + nodeSize / 2
  // 节点用百分比 top 定位（相对内容层），SVG viewBox 同步拉伸；
  // 3 个节点时 startOffset≈60px、间距 76px，对应原来的 22%/50%/78%
  const topRange = Array.from(
    { length: rows },
    (_, index) =>
      ((startOffset + index * PORT_PROXY_ITEM_STEP) / visibleHeight) * 100,
  )

  return { columns, rows, nodeSize, gapX: 0, topRange, contentHeight }
}

const getParallelProxyPosition = (index: number, count: number) => {
  const { columns, rows, gapX, topRange } = getParallelProxyMetrics(count)
  const row = Math.floor(index / columns)
  const column = index % columns
  const usedColumnsInRow = Math.min(columns, count - row * columns)
  const centeredColumn =
    usedColumnsInRow <= 1 ? 0 : column - (usedColumnsInRow - 1) / 2
  const top =
    topRange[row] ?? (rows <= 1 ? 50 : 18 + (66 * row) / Math.max(rows - 1, 1))

  return {
    left: PARALLEL_PROXY_CENTER_LEFT + centeredColumn * gapX,
    top,
  }
}

interface OrbProps {
  left: string
  top?: string
  size: number
  badge?: string
  compact?: boolean
  accent: string
  active?: boolean
  onClick?: () => void
  icon: ReactNode
  title: string
  caption: string
  tooltip?: string
}

const Orb = ({
  left,
  top = '50%',
  size,
  badge,
  compact,
  accent,
  active,
  onClick,
  icon,
  title,
  caption,
  tooltip,
}: OrbProps) => {
  const theme = useTheme()
  const isDark = theme.palette.mode === 'dark'
  const dense = Boolean(compact && size <= 56)
  const ultraDense = Boolean(compact && size <= 32)
  const showTitle = !ultraDense
  const showCaption = !dense
  const hasText = Boolean(title || caption)
  const statusColor = active
    ? theme.palette.success.main
    : theme.palette.text.disabled

  const orb = (
    <Box
      sx={{
        position: 'absolute',
        left,
        top,
        transform: `translate(-50%, -${size / 2}px)`,
        display: 'flex',
        flexDirection: 'column',
        alignItems: 'center',
        gap: dense ? 0.6 : 0.8,
        zIndex: 1,
        maxWidth: ultraDense ? 72 : dense ? 100 : compact ? 132 : 180,
      }}
    >
      <Box
        role={onClick ? 'button' : undefined}
        tabIndex={onClick ? 0 : undefined}
        onClick={onClick}
        onKeyDown={
          onClick
            ? (event) => {
                if (event.key === 'Enter' || event.key === ' ') {
                  event.preventDefault()
                  onClick()
                }
              }
            : undefined
        }
        sx={{
          width: size,
          height: size,
          flex: '0 0 auto',
          boxSizing: 'border-box',
          borderRadius: '50%',
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'center',
          position: 'relative',
          cursor: onClick ? 'pointer' : 'default',
          color: accent,
          backgroundColor: active
            ? alpha(accent, isDark ? 0.12 : 0.07)
            : alpha(theme.palette.text.primary, isDark ? 0.04 : 0.025),
          border: '1px solid',
          borderColor: active
            ? alpha(accent, isDark ? 0.34 : 0.28)
            : alpha(theme.palette.text.primary, isDark ? 0.1 : 0.08),
          boxShadow: active
            ? `0 0 0 4px ${alpha(accent, isDark ? 0.05 : 0.04)}, 0 6px 16px ${alpha('#000000', isDark ? 0.16 : 0.05)}`
            : `0 4px 12px ${alpha('#000000', isDark ? 0.1 : 0.03)}`,
          transition:
            'transform .2s ease, border-color .2s ease, box-shadow .2s ease, background-color .2s ease',
          '&:hover': onClick
            ? {
                transform: 'translateY(-2px)',
                borderColor: alpha(accent, isDark ? 0.55 : 0.45),
                boxShadow: `0 0 0 5px ${alpha(accent, isDark ? 0.07 : 0.05)}, 0 8px 20px ${alpha('#000000', isDark ? 0.2 : 0.07)}`,
              }
            : {},
          '&:focus-visible': {
            outline: `2px solid ${alpha(accent, 0.6)}`,
            outlineOffset: '4px',
          },
        }}
      >
        <Box
          className="flux-stage-orb__icon"
          sx={{
            display: 'flex',
            alignItems: 'center',
            justifyContent: 'center',
          }}
        >
          {icon}
        </Box>
        {active && (
          <Box
            aria-hidden
            sx={{
              position: 'absolute',
              top: Math.max(3, size * 0.07),
              right: Math.max(3, size * 0.07),
              width: dense ? 5 : 7,
              height: dense ? 5 : 7,
              borderRadius: '50%',
              backgroundColor: statusColor,
              border: `2px solid ${theme.palette.background.paper}`,
              boxSizing: 'content-box',
            }}
          />
        )}
        {badge && (
          <Box
            className="flux-stage-orb__badge"
            sx={{
              position: 'absolute',
              left: '50%',
              bottom: dense ? -6 : -8,
              transform: 'translateX(-50%)',
              px: dense ? 0.6 : 0.8,
              py: 0.2,
              minWidth: dense ? 26 : 32,
              borderRadius: 999,
              fontSize: dense ? 8.5 : 10,
              fontWeight: 600,
              lineHeight: 1.3,
              textAlign: 'center',
              color: isDark ? accent : theme.palette.text.primary,
              backgroundColor: theme.palette.background.paper,
              border: '1px solid',
              borderColor: alpha(accent, isDark ? 0.3 : 0.22),
              boxShadow: `0 2px 8px ${alpha('#000000', isDark ? 0.16 : 0.06)}`,
              fontVariantNumeric: 'tabular-nums',
              whiteSpace: 'nowrap',
            }}
          >
            {badge}
          </Box>
        )}
      </Box>
      {hasText && (
        <Box sx={{ textAlign: 'center', minWidth: 0 }}>
          {showTitle && title && (
            <Typography
              noWrap
              title={title}
              sx={{
                fontSize: dense ? 9.5 : compact ? 11 : 12.5,
                fontWeight: 600,
                lineHeight: 1.35,
                maxWidth: dense
                  ? { xs: 56, sm: 92 }
                  : compact
                    ? { xs: 72, sm: 128 }
                    : { xs: 88, sm: 176 },
                color: 'text.primary',
              }}
            >
              {title}
            </Typography>
          )}
          {showCaption && caption && (
            <Typography
              noWrap
              title={caption}
              sx={{
                mt: 0.25,
                fontSize: compact ? 9.5 : 10.5,
                fontWeight: 400,
                lineHeight: 1.35,
                color: 'text.secondary',
                maxWidth: compact ? { xs: 72, sm: 128 } : { xs: 88, sm: 176 },
              }}
            >
              {caption}
            </Typography>
          )}
        </Box>
      )}
    </Box>
  )

  return tooltip ? (
    <Tooltip title={<Box sx={{ whiteSpace: 'pre-line' }}>{tooltip}</Box>} arrow>
      {orb}
    </Tooltip>
  ) : (
    orb
  )
}

const iconSx = (color: string, size: number) => ({
  width: size,
  height: size,
  color,
})

const HostIcon = (
  <Box
    component="svg"
    viewBox="0 0 24 24"
    fill="none"
    sx={iconSx('currentColor', 26)}
  >
    <rect
      x="3"
      y="4"
      width="18"
      height="13"
      rx="2.5"
      stroke="currentColor"
      strokeWidth="1.5"
    />
    <path
      d="M8 21h8M12 17v4"
      stroke="currentColor"
      strokeWidth="1.5"
      strokeLinecap="round"
    />
  </Box>
)

const NetIcon = (
  <Box
    component="svg"
    viewBox="0 0 24 24"
    fill="none"
    sx={iconSx('currentColor', 26)}
  >
    <circle cx="12" cy="12" r="9" stroke="currentColor" strokeWidth="1.5" />
    <path
      d="M3 12h18M12 3c3 3.5 3 14 0 18-3-4-3-14.5 0-18z"
      stroke="currentColor"
      strokeWidth="1.5"
      strokeLinecap="round"
    />
  </Box>
)

const coreIcon = (color: string) => (
  <Box component="svg" viewBox="0 0 24 24" fill="none" sx={iconSx(color, 42)}>
    <rect
      x="6"
      y="6"
      width="12"
      height="12"
      rx="3"
      stroke="currentColor"
      strokeWidth="1.5"
    />
    <rect
      x="9.5"
      y="9.5"
      width="5"
      height="5"
      rx="1.5"
      stroke="currentColor"
      strokeWidth="1.5"
    />
    <path
      d="M9 3v3M15 3v3M9 18v3M15 18v3M3 9h3M3 15h3M18 9h3M18 15h3"
      stroke="currentColor"
      strokeWidth="1.5"
      strokeLinecap="round"
    />
  </Box>
)

const nodeIcon = (color: string, size: number) => (
  <Box component="svg" viewBox="0 0 24 24" fill="none" sx={iconSx(color, size)}>
    <rect
      x="4"
      y="4.5"
      width="16"
      height="6"
      rx="2"
      stroke="currentColor"
      strokeWidth="1.5"
    />
    <rect
      x="4"
      y="13.5"
      width="16"
      height="6"
      rx="2"
      stroke="currentColor"
      strokeWidth="1.5"
    />
    <path
      d="M7.5 7.5h.01M7.5 16.5h.01M11 7.5h6M11 16.5h6"
      stroke="currentColor"
      strokeWidth="1.8"
      strokeLinecap="round"
    />
  </Box>
)

const PacketIcon = ({
  id,
  d,
  delay,
  duration,
  accent,
}: {
  id: string
  d: string
  delay: number
  duration: number
  accent: string
  glow?: string
}) => (
  <g
    key={`packet-${id}`}
    className="flux-packet"
    style={{
      offsetPath: `path('${d}')`,
      animationDelay: `${delay}s`,
      animationDuration: `${duration}s`,
    }}
  >
    <circle r="13" fill={accent} fillOpacity="0.12" />
    {/* 信封：淡填充信体 + 加粗描边 + V 形翻盖线，线框对比在小尺寸下清晰可辨 */}
    <g
      stroke={accent}
      strokeWidth="1.7"
      strokeLinejoin="round"
      strokeLinecap="round"
      fill="none"
    >
      <rect
        x="-10.5"
        y="-7"
        width="21"
        height="14"
        rx="2.2"
        fill={accent}
        fillOpacity="0.2"
      />
      <path d="M-10.5,-6.2 L0,2.2 L10.5,-6.2" />
    </g>
  </g>
)

interface FlowOrb {
  key: string
  left?: string
  top?: string
  size: number
  badge?: string
  compact?: boolean
  accent: string
  active: boolean
  onClick?: () => void
  icon: ReactNode
  title: string
  caption: string
  tooltip?: string
}

interface NodeDescriptor {
  title: string
  caption: string
  active: boolean
  badge?: string
  tooltip?: string
}

interface FlowSegment {
  id: string
  d: string
  c0: string
  c1: string
  delay?: number
  duration?: number
}

interface ChainNode {
  groupName: string
  name: string
  record: IProxyItem | null
  delay: number
}

export const FluxStage = () => {
  const { t } = useTranslation()
  const theme = useTheme()
  const navigate = useNavigate()
  const isDark = theme.palette.mode === 'dark'
  const pageVisible = useVisibility()

  const { verge } = useVerge()
  const lightweightOptimizations =
    verge?.enable_ui_lightweight_optimizations ?? true
  const lightweightPageActive = lightweightOptimizations ? pageVisible : true
  const fluxMotionEnabled = lightweightPageActive
  const { version: coreVersion } = useClash()
  const { proxies } = useProxiesData()
  const { clashConfig } = useClashConfigData()
  const { refreshProxy } = useAppRefreshers()
  const { systemProxyAddress } = useSystemData()
  const { profiles } = useProfiles()
  const {
    response: { data: memory },
  } = useMemoryData({ enabled: lightweightPageActive })
  const {
    response: { data: fullConnections },
  } = useConnectionData({ enabled: !lightweightOptimizations })
  const {
    response: { data: activeConnections },
  } = useConnectionActiveData({
    enabled: lightweightOptimizations ? lightweightPageActive : false,
  })
  const connections = lightweightOptimizations
    ? activeConnections
    : fullConnections
  const currentProfileUid = profiles?.current ?? ''

  const mint = theme.palette.success.main
  const accent = theme.palette.primary.main
  const secondary = theme.palette.secondary.main
  const hasPresetTheme = Boolean(
    typeof document !== 'undefined' &&
      document.documentElement.getAttribute('data-ultra-theme-preset'),
  )
  const fluxPalette = hasPresetTheme
    ? { host: mint, core: mint, proxy: accent, internet: secondary }
    : COASTLINE_NODE_PALETTE[isDark ? 'dark' : 'light']

  const mode = clashConfig?.mode?.toLowerCase() || 'rule'
  const isGlobalMode = mode === 'global'
  const isDirectMode = mode === 'direct'
  const systemMixedPort =
    verge?.verge_mixed_port ?? clashConfig?.mixedPort ?? 7897

  // 与 CurrentProxyCard 相同的端口代理视图判定
  const enabledPortProxies = useMemo(
    () =>
      (verge?.port_proxies ?? []).filter(
        (item) =>
          item?.enabled &&
          typeof item.port === 'number' &&
          Number.isFinite(item.port),
      ),
    [verge?.port_proxies],
  )
  const isPortProxyView =
    enabledPortProxies.length > 0 &&
    !verge?.enable_system_proxy &&
    !verge?.enable_tun_mode
  const isAnyProxyEntryActive = Boolean(
    verge?.enable_system_proxy ||
      verge?.enable_tun_mode ||
      enabledPortProxies.length > 0,
  )

  const runtimeProfileNames = useMemo(
    () =>
      (profiles?.items ?? [])
        .map((item) => item?.name?.trim())
        .filter((name): name is string => Boolean(name)),
    [profiles?.items],
  )
  const profileNameByUid = useMemo(
    () =>
      new Map(
        (profiles?.items ?? [])
          .filter((item): item is IProfileItem => Boolean(item?.uid))
          .map((item) => [item.uid, item.name?.trim() || item.uid]),
      ),
    [profiles?.items],
  )
  const activeEntryProfileName = useMemo(() => {
    const configuredUid = verge?.enable_tun_mode
      ? verge?.tun_proxy_profile_uid
      : verge?.enable_system_proxy
        ? verge?.system_proxy_profile_uid
        : ''
    const fallbackUid = currentProfileUid
    return (
      (configuredUid ? profileNameByUid.get(configuredUid) : '') ||
      (fallbackUid ? profileNameByUid.get(fallbackUid) : '') ||
      ''
    )
  }, [
    profileNameByUid,
    currentProfileUid,
    verge?.enable_system_proxy,
    verge?.enable_tun_mode,
    verge?.system_proxy_profile_uid,
    verge?.tun_proxy_profile_uid,
  ])
  const activeEntryRuntimeRoute = useMemo(() => {
    if (isPortProxyView || !isAnyProxyEntryActive) return null
    if (!verge?.enable_system_proxy && !verge?.enable_tun_mode) return null

    return findLatestRuntimeConnectionRoute(connections?.activeConnections, {
      mode: verge?.enable_tun_mode ? 'tun' : 'system',
      mixedPort: systemMixedPort,
      profileNames: runtimeProfileNames,
    })
  }, [
    connections?.activeConnections,
    isAnyProxyEntryActive,
    isPortProxyView,
    runtimeProfileNames,
    systemMixedPort,
    verge?.enable_system_proxy,
    verge?.enable_tun_mode,
  ])

  // 系统代理 / TUN 只展示活跃连接实际命中的链路，避免把配置选择误当成真实出口。
  const chainNodes = useMemo<ChainNode[]>(() => {
    if (!activeEntryRuntimeRoute) return []

    const records = proxies?.records || {}
    const toNode = (name: string, groupName: string): ChainNode => {
      const record = (records[name] as IProxyItem | undefined) ?? null
      const delay = record ? delayManager.getDelayFix(record, groupName) : -1
      return { groupName, name, record, delay }
    }

    return activeEntryRuntimeRoute.route.map((name, index, route) =>
      toNode(
        name,
        index === route.length - 1
          ? activeEntryRuntimeRoute.groupName
          : route[index - 1] || name,
      ),
    )
  }, [activeEntryRuntimeRoute, proxies])

  const exitNode =
    !isPortProxyView && chainNodes.length
      ? chainNodes[chainNodes.length - 1]
      : null
  const exitDelay = exitNode?.delay ?? -1

  const delayColorKey = (
    delayManager.formatDelayColor(exitDelay) || 'primary.main'
  ).split('.')[0] as 'success' | 'warning' | 'error' | 'primary'
  const delayColor =
    theme.palette[delayColorKey]?.main ?? theme.palette.primary.main

  const handleRetestDelay = useLockFn(async () => {
    if (!exitNode?.name || !exitNode.groupName || isDirectMode) return
    const timeout = verge?.default_latency_timeout || 10000
    try {
      await delayManager.checkDelay(exitNode.name, exitNode.groupName, timeout)
    } finally {
      refreshProxy()
    }
  })

  const goToNode = useCallback(() => {
    navigate(isPortProxyView ? '/ports' : '/proxies')
  }, [navigate, isPortProxyView])

  // 入口（本机）说明
  const entryCaption = useMemo(() => {
    if (verge?.enable_tun_mode) return 'TUN 虚拟网卡'
    if (verge?.enable_system_proxy) return systemProxyAddress || '系统代理'
    if (enabledPortProxies.length > 0)
      return `端口代理 ×${enabledPortProxies.length}`
    return '未启用代理入口'
  }, [
    verge?.enable_tun_mode,
    verge?.enable_system_proxy,
    systemProxyAddress,
    enabledPortProxies.length,
  ])

  const [memUsed, memUnit] = parseTraffic(memory?.inuse || 0)
  const connCount = connections?.activeConnections?.length ?? 0

  const modeLabel = isDirectMode
    ? t('home.components.clashMode.labels.direct')
    : isGlobalMode
      ? t('home.components.clashMode.labels.global')
      : t('home.components.clashMode.labels.rule')

  const portProxyRuntimeRouteMap = useMemo(() => {
    const routeMap = new Map<
      string,
      ReturnType<typeof findLatestPortProxyRuntimeConnectionRoute>
    >()
    const activeConnections = connections?.activeConnections ?? []

    for (const portProxy of enabledPortProxies) {
      const key = portProxy.id || `${portProxy.port ?? ''}`
      if (!key) continue

      const route = findLatestPortProxyRuntimeConnectionRoute(
        activeConnections,
        portProxy,
        runtimeProfileNames,
      )
      if (route) routeMap.set(key, route)
    }

    return routeMap
  }, [connections?.activeConnections, enabledPortProxies, runtimeProfileNames])

  const activeEntryNodeOrbInfo = useMemo(() => {
    if (verge?.enable_tun_mode) {
      const inboundName = activeEntryRuntimeRoute?.inboundName?.trim()
      const inboundPort = activeEntryRuntimeRoute?.inboundPort?.trim()
      return {
        title: inboundName || '虚拟网卡代理',
        badge: inboundPort || 'TUN',
        profileName: activeEntryProfileName,
      }
    }

    if (verge?.enable_system_proxy) {
      const inboundPort = activeEntryRuntimeRoute?.inboundPort?.trim()
      return {
        title: '系统代理',
        badge: inboundPort || String(systemMixedPort),
        profileName: activeEntryProfileName,
      }
    }

    return {
      title: '',
      badge: undefined,
      profileName: '',
    }
  }, [
    activeEntryProfileName,
    activeEntryRuntimeRoute?.inboundName,
    activeEntryRuntimeRoute?.inboundPort,
    systemMixedPort,
    verge?.enable_system_proxy,
    verge?.enable_tun_mode,
  ])

  // 节点轨道描述（端口代理视图 / 链路节点 / 占位）
  const nodeDescriptors = useMemo<NodeDescriptor[]>(() => {
    if (!isAnyProxyEntryActive) {
      return [{ title: '', caption: '', active: false }]
    }

    if (isPortProxyView) {
      return enabledPortProxies.map((item) => {
        const port = String(item.port)
        const title = item.name?.trim() || `端口代理 ${port}`
        const route = portProxyRuntimeRouteMap.get(
          item.id || `${item.port ?? ''}`,
        )
        const subscriptionName =
          item.subscriptionName?.trim() || item.subscriptionUid?.trim() || ''
        const caption =
          formatRuntimeConnectionRouteLabel(route) || '等待真实流量匹配'
        const nodeName = route?.displayNodeName || route?.nodeName || ''
        const groupName = route?.displayGroupName || route?.groupName || ''
        return {
          title,
          caption,
          badge: port,
          active: true,
          tooltip: [
            `代理：${title}`,
            `端口：${port}`,
            subscriptionName ? `订阅：${subscriptionName}` : '',
            nodeName ? `节点：${nodeName}` : '节点：等待真实流量匹配',
            groupName ? `节点组：${groupName}` : '',
            route?.rule ? `规则：${route.rule}` : '',
          ]
            .filter(Boolean)
            .join('\n'),
        }
      })
    }

    if (verge?.enable_system_proxy || verge?.enable_tun_mode) {
      const exit = chainNodes[chainNodes.length - 1]
      const displayNodeName =
        activeEntryRuntimeRoute?.displayNodeName ||
        activeEntryRuntimeRoute?.nodeName ||
        ''
      const displayGroupName = activeEntryRuntimeRoute?.groupName
        ? stripRuntimeProfilePrefix(
            activeEntryRuntimeRoute.groupName,
            runtimeProfileNames,
          )
        : ''
      const nodeInfo = displayNodeName
        ? `${displayNodeName}${displayGroupName ? ` · ${displayGroupName}` : ''}`
        : '等待真实流量匹配'
      const profilePrefix = activeEntryNodeOrbInfo.profileName
        ? `${activeEntryNodeOrbInfo.profileName} · `
        : ''
      const caption =
        exit?.name === 'DIRECT' || isDirectMode
          ? `${profilePrefix}DIRECT · 直连模式`
          : `${profilePrefix}${nodeInfo}`
      const proxyTypeName = verge?.enable_tun_mode ? '虚拟网卡代理' : '系统代理'

      return [
        {
          title: activeEntryNodeOrbInfo.title,
          caption,
          badge: activeEntryNodeOrbInfo.badge,
          active: isAnyProxyEntryActive,
          tooltip: [
            `代理：${proxyTypeName}`,
            activeEntryNodeOrbInfo.profileName
              ? `订阅：${activeEntryNodeOrbInfo.profileName}`
              : '',
            activeEntryNodeOrbInfo.badge
              ? `端口：${activeEntryNodeOrbInfo.badge}`
              : '',
            `节点：${nodeInfo}`,
          ]
            .filter(Boolean)
            .join('\n'),
        },
      ]
    }

    const exit = chainNodes[chainNodes.length - 1]
    const type = exit.record?.type ? String(exit.record.type) : ''
    const role =
      activeEntryRuntimeRoute?.displayGroupName ||
      activeEntryRuntimeRoute?.groupName ||
      (chainNodes.length > 1 ? '链式代理出口' : exit.groupName)
    const caption = isDirectMode
      ? '直连模式'
      : `${role}${type ? ` · ${type}` : ''}`
    return [
      {
        title:
          activeEntryRuntimeRoute?.displayNodeName ||
          activeEntryRuntimeRoute?.nodeName ||
          '',
        caption,
        active: Boolean(exit.name),
      },
    ]
  }, [
    activeEntryNodeOrbInfo.badge,
    activeEntryNodeOrbInfo.profileName,
    activeEntryNodeOrbInfo.title,
    activeEntryRuntimeRoute,
    chainNodes,
    enabledPortProxies,
    isDirectMode,
    isAnyProxyEntryActive,
    isPortProxyView,
    portProxyRuntimeRouteMap,
    runtimeProfileNames,
    verge?.enable_system_proxy,
    verge?.enable_tun_mode,
  ])

  const isParallelPortView = isPortProxyView && nodeDescriptors.length > 1
  const parallelProxyMetrics = useMemo(
    () => getParallelProxyMetrics(nodeDescriptors.length),
    [nodeDescriptors.length],
  )
  const parallelProxyPositions = useMemo(
    () =>
      nodeDescriptors.map((_, index) =>
        getParallelProxyPosition(index, nodeDescriptors.length),
      ),
    [nodeDescriptors],
  )
  const nodeSize = isParallelPortView
    ? parallelProxyMetrics.nodeSize
    : nodeDescriptors.length > 1
      ? 72
      : 80
  // 端口代理竖列内容高度；超出可视区时容器内部滚动
  const fluxContentHeight = isParallelPortView
    ? parallelProxyMetrics.contentHeight
    : FLUX_STAGE_HEIGHT

  // 组装流向轨道：本机 → Mihomo 内核 → [节点…] → 互联网
  const hostOrb: FlowOrb = {
    key: 'host',
    size: 64,
    accent: fluxPalette.host,
    active: isAnyProxyEntryActive,
    icon: HostIcon,
    title: '本机',
    caption: entryCaption,
  }
  const coreOrb: FlowOrb = {
    key: 'core',
    size: 88,
    accent: fluxPalette.core,
    active: true,
    icon: coreIcon(fluxPalette.core),
    title: 'Mihomo 内核',
    caption: `${coreVersion || '-'} · ${memUsed}${memUnit} · ${connCount} 连接`,
  }
  const internetOrb: FlowOrb = {
    key: 'internet',
    size: 64,
    accent: fluxPalette.internet,
    active: false,
    icon: NetIcon,
    title: '互联网',
    caption: modeLabel,
  }
  const proxyOrbs: FlowOrb[] = nodeDescriptors.map((n, i) => {
    const position = parallelProxyPositions[i]
    return {
      key: `node-${i}`,
      left: isParallelPortView && position ? `${position.left}%` : undefined,
      top: isParallelPortView && position ? `${position.top}%` : undefined,
      size: nodeSize,
      badge: n.badge,
      compact: isParallelPortView,
      accent: fluxPalette.proxy,
      active: n.active,
      onClick: goToNode,
      icon: nodeIcon(
        fluxPalette.proxy,
        isParallelPortView
          ? Math.max(14, Math.min(30, nodeSize * 0.52))
          : nodeSize > 80
            ? 36
            : Math.max(22, nodeSize * 0.5),
      ),
      title: n.title,
      caption: n.caption,
      tooltip: n.tooltip,
    }
  })
  const flowOrbs: FlowOrb[] = isParallelPortView
    ? [
        {
          ...hostOrb,
          left: `${PARALLEL_HOST_LEFT}%`,
          top: '50%',
        },
        {
          ...coreOrb,
          left: `${PARALLEL_CORE_LEFT}%`,
          top: '50%',
        },
        ...proxyOrbs,
        {
          ...internetOrb,
          left: `${PARALLEL_INTERNET_LEFT}%`,
          top: '50%',
        },
      ]
    : [hostOrb, coreOrb, ...proxyOrbs, internetOrb]

  const orbCount = flowOrbs.length
  const orbColors = flowOrbs.map((o) => o.accent)

  // 相邻节点之间的光束保持原来的光束样式。
  // 多端口代理时是并联：本机 → 内核，然后内核分别连到每个代理节点，
  // 每个代理节点再分别连到互联网；不画代理节点之间的连接线。
  const segments: FlowSegment[] = []
  if (isParallelPortView) {
    const coreX = percentToViewBoxX(PARALLEL_CORE_LEFT)
    const hostX = percentToViewBoxX(PARALLEL_HOST_LEFT)
    const internetX = percentToViewBoxX(PARALLEL_INTERNET_LEFT)
    const midY = percentToViewBoxY(50)
    const baseLength = Math.abs(coreX - hostX)

    segments.push({
      id: 'flux-seg-host-core',
      d: buildBeam(hostX, coreX),
      c0: fluxPalette.host,
      c1: fluxPalette.core,
      delay: 0,
      duration: FLUX_DOT_DURATION,
    })

    parallelProxyPositions.forEach((position, index) => {
      const proxyX = percentToViewBoxX(position.left)
      const proxyY = percentToViewBoxY(position.top)
      const branchSign =
        Math.abs(proxyY - midY) < 1 ? 0 : Math.sign(proxyY - midY)

      segments.push(
        {
          id: `flux-seg-core-proxy-${index}`,
          d: buildProxyBeam(coreX, midY, proxyX, proxyY, 'toProxy', branchSign),
          c0: fluxPalette.core,
          c1: fluxPalette.proxy,
          // 内核 → 各代理节点的小球统一从内核球同时发出，
          // 动画时长按路径长度换算，保证速度与「本机 → 内核」一致。
          delay: 0,
          duration: getFluxDotDuration(
            coreX,
            midY,
            proxyX,
            proxyY,
            baseLength,
            'toProxy',
            branchSign,
          ),
        },
        {
          id: `flux-seg-proxy-internet-${index}`,
          d: buildProxyBeam(
            proxyX,
            proxyY,
            internetX,
            midY,
            'fromProxy',
            branchSign,
          ),
          c0: fluxPalette.proxy,
          c1: fluxPalette.internet,
          // 代理节点 → 互联网的小球也统一同时发出，速度同样保持一致。
          delay: 0,
          duration: getFluxDotDuration(
            proxyX,
            proxyY,
            internetX,
            midY,
            baseLength,
            'fromProxy',
            branchSign,
          ),
        },
      )
    })
  } else {
    const hostCoreLength = Math.abs(
      percentToViewBoxX(orbLeftPercent(1, orbCount)) -
        percentToViewBoxX(orbLeftPercent(0, orbCount)),
    )
    for (let i = 0; i < orbCount - 1; i++) {
      const x0 = percentToViewBoxX(orbLeftPercent(i, orbCount))
      const x1 = percentToViewBoxX(orbLeftPercent(i + 1, orbCount))
      const isProxySideBeam = i >= 1
      const proxyBeamKind: ProxyBeamKind = i === 1 ? 'toProxy' : 'fromProxy'
      const d = isProxySideBeam
        ? buildProxyBeam(x0, VB_MID_Y, x1, VB_MID_Y, proxyBeamKind)
        : buildBeam(x0, x1)
      segments.push({
        id: `flux-seg-${i}`,
        d,
        c0: orbColors[i],
        c1: orbColors[i + 1],
        duration: isProxySideBeam
          ? getFluxDotDuration(
              x0,
              VB_MID_Y,
              x1,
              VB_MID_Y,
              hostCoreLength,
              proxyBeamKind,
            )
          : undefined,
      })
    }
  }

  // 出口节点轨道下标（互联网前一个）
  const exitOrbIndex = orbCount - 2
  const exitLeftPercent = orbLeftPercent(exitOrbIndex, orbCount)
  const showDelayBadge =
    !isPortProxyView &&
    !isDirectMode &&
    Boolean(exitNode?.name) &&
    exitNode?.name !== 'DIRECT'

  return (
    <Box
      sx={{
        position: 'relative',
        height: FLUX_STAGE_HEIGHT + 28,
        mb: 0.25,
        px: { xs: 1.5, sm: 2.5 },
        py: 1,
        boxSizing: 'border-box',
        borderRadius: 3,
        border: '1px solid',
        borderColor: alpha(theme.palette.text.primary, isDark ? 0.08 : 0.07),
        backgroundColor: alpha(
          theme.palette.background.paper,
          isDark ? 0.76 : 0.92,
        ),
        boxShadow: isDark
          ? '0 12px 32px rgba(0, 0, 0, 0.16)'
          : '0 8px 24px rgba(15, 23, 42, 0.04)',
        userSelect: 'none',
        overflow: 'hidden',
        display: 'flex',
        flexDirection: 'column',
      }}
    >
      <Box
        sx={{
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'space-between',
          gap: 2,
          px: 0.5,
          mb: 1,
        }}
      >
        <Box sx={{ display: 'flex', alignItems: 'center', gap: 1 }}>
          <Box
            aria-hidden
            sx={{
              width: 6,
              height: 6,
              borderRadius: '50%',
              backgroundColor: isAnyProxyEntryActive
                ? theme.palette.success.main
                : theme.palette.text.disabled,
              boxShadow: isAnyProxyEntryActive
                ? `0 0 0 3px ${alpha(theme.palette.success.main, 0.1)}`
                : 'none',
            }}
          />
          <Typography
            component="span"
            sx={{ fontSize: 12, fontWeight: 600, color: 'text.primary' }}
          >
            实时链路
          </Typography>
        </Box>
        <Box sx={{ display: 'flex', alignItems: 'center', gap: 1.5 }}>
          <Typography
            component="span"
            sx={{
              display: { xs: 'none', sm: 'block' },
              fontSize: 11,
              color: 'text.secondary',
              fontVariantNumeric: 'tabular-nums',
            }}
          >
            {connCount} 个活跃连接
          </Typography>
          <Box
            component="span"
            sx={{
              px: 1,
              py: 0.25,
              borderRadius: 999,
              fontSize: 10.5,
              fontWeight: 500,
              lineHeight: 1.4,
              color: isDirectMode
                ? 'text.secondary'
                : theme.palette.primary.main,
              backgroundColor: alpha(
                isDirectMode
                  ? theme.palette.text.secondary
                  : theme.palette.primary.main,
                isDark ? 0.12 : 0.08,
              ),
            }}
          >
            {modeLabel}
          </Box>
        </Box>
      </Box>

      <Box
        sx={{
          position: 'relative',
          flex: 1,
          minHeight: 0,
          // 端口代理竖列超出可视区时，滚动条只出现在 flux-stage 容器内
          overflowY: isParallelPortView ? 'auto' : 'hidden',
          overflowX: 'hidden',
        }}
      >
        <Box
          sx={{
            position: 'relative',
            width: '100%',
            height: fluxContentHeight,
            minHeight: '100%',
          }}
        >
          <Box
            component="svg"
            viewBox="0 0 1200 320"
            preserveAspectRatio="none"
            sx={{
              position: 'absolute',
              inset: 0,
              width: '100%',
              height: '100%',
              zIndex: 0,
              overflow: 'visible',
              '& .flux-packet': {
                animation: fluxMotionEnabled
                  ? `${travel} ${FLUX_DOT_DURATION}s linear infinite`
                  : 'none',
                transformBox: 'fill-box',
                transformOrigin: 'center',
                willChange: fluxMotionEnabled ? 'offset-distance' : 'auto',
                opacity: fluxMotionEnabled ? 1 : 0,
                '@media (prefers-reduced-motion: reduce)': {
                  animation: 'none',
                  opacity: 0,
                },
              },
            }}
          >
            <defs>
              {segments.map((s) => (
                <linearGradient
                  key={`gradient-${s.id}`}
                  id={`flux-link-gradient-${s.id}`}
                  x1="0%"
                  y1="0%"
                  x2="100%"
                  y2="0%"
                >
                  <stop offset="0%" stopColor={s.c0} />
                  <stop offset="100%" stopColor={s.c1} />
                </linearGradient>
              ))}
            </defs>
            {segments.map((s) => (
              <path
                key={`base-${s.id}`}
                d={s.d}
                fill="none"
                stroke={alpha(theme.palette.text.primary, isDark ? 0.14 : 0.12)}
                strokeWidth="1.25"
                strokeLinecap="round"
                strokeLinejoin="round"
              />
            ))}
            {segments.map((s) => (
              <path
                key={`gradient-${s.id}`}
                d={s.d}
                fill="none"
                stroke={`url(#flux-link-gradient-${s.id})`}
                strokeOpacity={isDark ? 0.42 : 0.3}
                strokeWidth="1.5"
                strokeLinecap="round"
                strokeLinejoin="round"
              />
            ))}
            {segments.map((s, i) => (
              <PacketIcon
                key={`packet-${s.id}`}
                id={s.id}
                d={s.d}
                delay={s.delay ?? -i * 0.8}
                duration={s.duration ?? FLUX_DOT_DURATION}
                accent={s.c1}
              />
            ))}
          </Box>

          {flowOrbs.map((o, i) => (
            <Orb
              key={o.key}
              left={o.left ?? `${orbLeftPercent(i, orbCount)}%`}
              top={o.top}
              size={o.size}
              badge={o.badge}
              compact={o.compact}
              accent={o.accent}
              active={o.active}
              onClick={o.onClick}
              icon={o.icon}
              title={o.title}
              caption={o.caption}
              tooltip={o.tooltip}
            />
          ))}

          {showDelayBadge && (
            <Tooltip title="点击重新测试出口节点延迟" arrow>
              <Box
                role="button"
                tabIndex={0}
                onClick={handleRetestDelay}
                onKeyDown={(event) => {
                  if (event.key === 'Enter' || event.key === ' ') {
                    event.preventDefault()
                    void handleRetestDelay()
                  }
                }}
                sx={{
                  position: 'absolute',
                  left: `${exitLeftPercent}%`,
                  top: '16%',
                  transform: 'translate(-50%, -50%)',
                  zIndex: 2,
                  px: 1.1,
                  py: 0.35,
                  borderRadius: 999,
                  cursor: 'pointer',
                  fontSize: 10.5,
                  fontWeight: 600,
                  fontVariantNumeric: 'tabular-nums',
                  color: delayColor,
                  backgroundColor: theme.palette.background.paper,
                  border: `1px solid ${alpha(delayColor, 0.25)}`,
                  boxShadow: `0 2px 8px ${alpha('#000000', isDark ? 0.16 : 0.06)}`,
                  transition:
                    'border-color .2s ease, box-shadow .2s ease, transform .2s ease',
                  '&:hover': {
                    transform: 'translate(-50%, calc(-50% - 1px))',
                    borderColor: alpha(delayColor, 0.45),
                    boxShadow: `0 4px 12px ${alpha('#000000', isDark ? 0.2 : 0.08)}`,
                  },
                  '&:focus-visible': {
                    outline: `2px solid ${alpha(delayColor, 0.5)}`,
                    outlineOffset: '3px',
                  },
                }}
              >
                {delayManager.formatDelay(exitDelay)}
              </Box>
            </Tooltip>
          )}
        </Box>
      </Box>
    </Box>
  )
}
