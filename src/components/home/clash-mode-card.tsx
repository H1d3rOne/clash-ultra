import {
  DirectionsRounded,
  LanguageRounded,
  MultipleStopRounded,
} from '@mui/icons-material'
import {
  Box,
  ButtonBase,
  Stack,
  Typography,
  alpha,
  useTheme,
} from '@mui/material'
import { useLockFn } from 'ahooks'
import type { ReactNode } from 'react'
import { useTranslation } from 'react-i18next'
import { closeAllConnections } from 'tauri-plugin-mihomo-api'

import { useVerge } from '@/hooks/use-app-config'
import { useRuntimeConfig } from '@/hooks/use-clash'
import {
  useAppRefreshers,
  useClashConfigData,
  useCoreDataStatus,
} from '@/providers/app-data-context'
import { patchClashMode } from '@/services/cmds'
import type { TranslationKey } from '@/types/generated/i18n-keys'

const CLASH_MODES = ['rule', 'global', 'direct'] as const
type ClashMode = (typeof CLASH_MODES)[number]

const isClashMode = (mode: string): mode is ClashMode =>
  (CLASH_MODES as readonly string[]).includes(mode)

const toClashMode = (mode?: string | null) => {
  const normalized = mode?.toLowerCase()
  return normalized && isClashMode(normalized) ? normalized : undefined
}

const MODE_META: Record<
  ClashMode,
  { label: TranslationKey; description: TranslationKey }
> = {
  rule: {
    label: 'home.components.clashMode.labels.rule',
    description: 'home.components.clashMode.descriptions.rule',
  },
  global: {
    label: 'home.components.clashMode.labels.global',
    description: 'home.components.clashMode.descriptions.global',
  },
  direct: {
    label: 'home.components.clashMode.labels.direct',
    description: 'home.components.clashMode.descriptions.direct',
  },
}

const MODE_ICONS: Record<ClashMode, ReactNode> = {
  rule: <MultipleStopRounded fontSize="small" />,
  global: <LanguageRounded fontSize="small" />,
  direct: <DirectionsRounded fontSize="small" />,
}

export const ClashModeCard = () => {
  const { t } = useTranslation()
  const theme = useTheme()
  const accent = theme.palette.primary.main
  const { verge } = useVerge()
  const { clashConfig } = useClashConfigData()
  const { isCoreDataPending } = useCoreDataStatus()
  const { refreshClashConfig } = useAppRefreshers()

  const controllerMode = toClashMode(clashConfig?.mode)
  const { data: runtimeConfig, isPending: isRuntimeConfigPending } =
    useRuntimeConfig(!controllerMode)
  const runtimeMode = toClashMode(runtimeConfig?.mode)
  const currentMode = controllerMode ?? runtimeMode

  const modeDescription = currentMode
    ? t(MODE_META[currentMode].description)
    : isCoreDataPending || isRuntimeConfigPending
      ? '\u00A0'
      : t('home.components.clashMode.errors.communication')

  const onChangeMode = useLockFn(async (mode: ClashMode) => {
    if (mode === currentMode) return
    if (verge?.auto_close_connection) {
      closeAllConnections()
    }

    try {
      await patchClashMode(mode)
      refreshClashConfig()
    } catch (error) {
      console.error('Failed to change mode:', error)
    }
  })

  return (
    <Box sx={{ display: 'flex', flexDirection: 'column', width: '100%' }}>
      <Stack
        direction="row"
        spacing={0.75}
        sx={{
          display: 'flex',
          justifyContent: 'center',
          p: 0.5,
          borderRadius: 2,
          backgroundColor: alpha(theme.palette.text.primary, 0.035),
        }}
      >
        {CLASH_MODES.map((mode) => {
          const isActive = mode === currentMode
          return (
            <ButtonBase
              key={mode}
              onClick={() => onChangeMode(mode)}
              aria-pressed={isActive}
              sx={{
                flex: 1,
                minWidth: 0,
                px: 1.5,
                py: 1,
                display: 'flex',
                alignItems: 'center',
                justifyContent: 'center',
                gap: 0.75,
                borderRadius: 1.4,
                color: isActive ? accent : theme.palette.text.secondary,
                backgroundColor: isActive
                  ? theme.palette.background.paper
                  : 'transparent',
                boxShadow: isActive
                  ? '0 1px 4px rgba(15, 23, 42, 0.08)'
                  : 'none',
                transition: theme.transitions.create(
                  ['background-color', 'color', 'box-shadow'],
                  { duration: 160 },
                ),
                '&:hover': {
                  color: isActive ? accent : theme.palette.text.primary,
                  backgroundColor: isActive
                    ? theme.palette.background.paper
                    : alpha(theme.palette.text.primary, 0.04),
                },
              }}
            >
              {MODE_ICONS[mode]}
              <Typography
                variant="body2"
                sx={{
                  textTransform: 'capitalize',
                  fontWeight: isActive ? 650 : 550,
                }}
              >
                {t(MODE_META[mode].label)}
              </Typography>
            </ButtonBase>
          )
        })}
      </Stack>

      <Typography
        variant="caption"
        component="div"
        sx={{
          width: '100%',
          mt: 1.25,
          textAlign: 'center',
          color: 'text.secondary',
          lineHeight: 1.5,
          wordBreak: 'break-word',
        }}
      >
        {modeDescription}
      </Typography>
    </Box>
  )
}
