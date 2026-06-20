import {
  RestartAltRounded,
  SwitchAccessShortcutRounded,
} from '@mui/icons-material'
import {
  Box,
  Button,
  Chip,
  CircularProgress,
  List,
  ListItemButton,
  ListItemText,
} from '@mui/material'
import { useLockFn } from 'ahooks'
import type { Ref } from 'react'
import { useImperativeHandle, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { closeAllConnections, upgradeCore } from 'tauri-plugin-mihomo-api'

import { BaseDialog, DialogRef } from '@/components/base'
import { useVerge } from '@/hooks/use-app-config'
import { useClash, useClashInfo } from '@/hooks/use-clash'
import {
  markMihomoUpdateNoticeSeen,
  useMihomoUpdateCheck,
} from '@/hooks/use-mihomo-update'
import { changeClashCore, restartCore } from '@/services/cmds'
import { showNotice } from '@/services/notice-service'
import { queryClient } from '@/services/query-client'

const VALID_CORE = [
  {
    name: 'Mihomo',
    core: 'ultra-mihomo',
    chipKey: 'settings.modals.clashCore.variants.release',
  },
  {
    name: 'Mihomo Alpha',
    core: 'ultra-mihomo-alpha',
    chipKey: 'settings.modals.clashCore.variants.alpha',
  },
]

export function ClashCoreViewer({ ref }: { ref?: Ref<DialogRef> }) {
  const { t } = useTranslation()

  const { verge, mutateVerge } = useVerge()
  const { version, mutateVersion } = useClash()
  const { invalidateClashConfig } = useClashInfo()

  const [open, setOpen] = useState(false)
  const [upgrading, setUpgrading] = useState(false)
  const [restarting, setRestarting] = useState(false)
  const [changingCore, setChangingCore] = useState<string | null>(null)

  useImperativeHandle(ref, () => ({
    open: () => setOpen(true),
    close: () => setOpen(false),
  }))

  const { clash_core = 'ultra-mihomo' } = verge ?? {}
  const autoCheckMihomoUpdate = verge?.auto_check_mihomo_update ?? true
  const {
    updateInfo: mihomoUpdateInfo,
    refetch: checkMihomoUpdate,
    isFetching: checkingMihomoUpdate,
  } = useMihomoUpdateCheck(autoCheckMihomoUpdate, false)

  const currentMihomoVersion =
    mihomoUpdateInfo?.currentVersion || version || '-'
  const latestMihomoVersion = checkingMihomoUpdate
    ? t('settings.sections.clash.form.fields.checkingMihomoUpdate')
    : mihomoUpdateInfo?.latestVersion

  const onCheckMihomoUpdate = useLockFn(async () => {
    try {
      const result = await checkMihomoUpdate()
      if (result.error) {
        showNotice.error(result.error)
        return
      }

      const info = result.data
      if (!info) return
      if (info.available) {
        markMihomoUpdateNoticeSeen(info)
      }

      showNotice.info(
        info.available
          ? 'settings.feedback.notifications.clash.mihomoUpdateAvailable'
          : 'settings.feedback.notifications.clash.mihomoAlreadyLatest',
        {
          current: info.currentVersion,
          latest: info.latestVersion,
        },
        8000,
      )
    } catch (err) {
      showNotice.error(err)
    }
  })

  const onCoreChange = useLockFn(async (core: string) => {
    if (core === clash_core) return

    try {
      setChangingCore(core)
      closeAllConnections()
      const errorMsg = await changeClashCore(core)

      if (errorMsg) {
        showNotice.error(errorMsg)
        setChangingCore(null)
        return
      }

      mutateVerge()
      await new Promise((resolve) => setTimeout(resolve, 500))
      invalidateClashConfig()
      mutateVersion()
      void queryClient.invalidateQueries({ queryKey: ['checkMihomoUpdate'] })
      showNotice.success(
        t('settings.feedback.notifications.clash.changeSuccess'),
      )
    } catch (err) {
      showNotice.error(err)
    } finally {
      setChangingCore(null)
    }
  })

  const onRestart = useLockFn(async () => {
    try {
      setRestarting(true)
      await restartCore()
      showNotice.success(
        t('settings.feedback.notifications.clash.restartSuccess'),
      )
      setRestarting(false)
    } catch (err) {
      setRestarting(false)
      showNotice.error(err)
    }
  })

  const onUpgrade = useLockFn(async () => {
    try {
      setUpgrading(true)
      await upgradeCore()
      setUpgrading(false)
      mutateVersion()
      void queryClient.invalidateQueries({ queryKey: ['checkMihomoUpdate'] })
      showNotice.success(
        t('settings.feedback.notifications.clash.versionUpdated'),
      )
    } catch (err: any) {
      setUpgrading(false)
      const errMsg = err?.response?.data?.message ?? String(err)
      const showMsg = errMsg.includes('already using latest version')
        ? t('settings.feedback.notifications.clash.alreadyLatestVersion')
        : errMsg
      showNotice.info(showMsg)
    }
  })

  return (
    <BaseDialog
      open={open}
      title={
        <Box sx={{ display: 'flex', justifyContent: 'space-between' }}>
          {t('settings.sections.clash.form.fields.clashCore')}
          <Box>
            <Button
              variant="contained"
              size="small"
              startIcon={<SwitchAccessShortcutRounded />}
              loadingPosition="start"
              loading={upgrading}
              disabled={restarting || changingCore !== null}
              sx={{ marginRight: '8px' }}
              onClick={onUpgrade}
            >
              {t('shared.actions.upgrade')}
            </Button>
            <Button
              variant="contained"
              size="small"
              startIcon={<RestartAltRounded />}
              loadingPosition="start"
              loading={restarting}
              disabled={upgrading}
              onClick={onRestart}
            >
              {t('shared.actions.restart')}
            </Button>
          </Box>
        </Box>
      }
      contentSx={{
        pb: 0,
        width: 400,
        height: 240,
        overflowY: 'auto',
        userSelect: 'text',
        marginTop: '-8px',
      }}
      disableOk
      cancelBtn={t('shared.actions.close')}
      onClose={() => setOpen(false)}
      onCancel={() => setOpen(false)}
    >
      <Box
        sx={(theme) => ({
          mx: 2,
          mt: 1,
          mb: 1,
          px: 1.5,
          py: 1.25,
          borderRadius: 2,
          border: `1px solid ${theme.palette.divider}`,
          background:
            theme.palette.mode === 'dark'
              ? 'rgba(255,255,255,0.045)'
              : 'rgba(18, 28, 45, 0.035)',
        })}
      >
        <Box
          sx={{
            display: 'flex',
            alignItems: 'center',
            justifyContent: 'space-between',
            gap: 1.5,
          }}
        >
          <Box
            sx={{
              minWidth: 0,
              display: 'flex',
              flexDirection: 'column',
              gap: 0.45,
              fontSize: 12,
              lineHeight: 1.45,
              color: 'text.secondary',
            }}
          >
            <Box component="span">
              {t('settings.sections.clash.form.fields.currentMihomoVersion')}：
              {currentMihomoVersion}
            </Box>
            {latestMihomoVersion && (
              <Box
                component="span"
                sx={{
                  color: mihomoUpdateInfo?.available
                    ? 'warning.main'
                    : 'success.main',
                }}
              >
                {t('settings.sections.clash.form.fields.latestMihomoVersion')}：
                {latestMihomoVersion}
              </Box>
            )}
          </Box>
          <Button
            size="small"
            variant="outlined"
            loading={checkingMihomoUpdate}
            disabled={
              checkingMihomoUpdate ||
              upgrading ||
              restarting ||
              changingCore !== null
            }
            onClick={onCheckMihomoUpdate}
            sx={{ flexShrink: 0, whiteSpace: 'nowrap' }}
          >
            {t('settings.sections.clash.form.fields.checkMihomoUpdate')}
          </Button>
        </Box>
      </Box>
      <List component="nav">
        {VALID_CORE.map((each) => (
          <ListItemButton
            key={each.core}
            selected={each.core === clash_core}
            onClick={() => onCoreChange(each.core)}
            disabled={changingCore !== null || restarting || upgrading}
          >
            <ListItemText primary={each.name} secondary={`/${each.core}`} />
            {changingCore === each.core ? (
              <CircularProgress size={20} sx={{ mr: 1 }} />
            ) : (
              <Chip label={t(each.chipKey)} size="small" />
            )}
          </ListItemButton>
        ))}
      </List>
    </BaseDialog>
  )
}
