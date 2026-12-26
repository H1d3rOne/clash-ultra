import { ContentCopyRounded, SettingsRounded } from '@mui/icons-material'
import { Typography } from '@mui/material'
import type { Update } from '@tauri-apps/plugin-updater'
import { useCallback, useMemo, useRef } from 'react'
import { useTranslation } from 'react-i18next'

import { DialogRef, TooltipIcon } from '@/components/base'
import { useVerge } from '@/hooks/use-app-config'
import { updateLastCheckTime, updateQueryKey } from '@/hooks/use-update'
import {
  exitApp,
  exportDiagnosticInfo,
  openAppDir,
  openCoreDir,
  openDevTools,
  openLogsDir,
} from '@/services/cmds'
import { showNotice } from '@/services/notice-service'
import { queryClient } from '@/services/query-client'
import {
  checkUpdateSafe as checkUpdate,
  resolveUpdateProxy,
} from '@/services/update'
import { version } from '@root/package.json'

import { BackupViewer } from './mods/backup-viewer'
import { ConfigViewer } from './mods/config-viewer'
import { HotkeyViewer } from './mods/hotkey-viewer'
import { LayoutViewer } from './mods/layout-viewer'
import { LiteModeViewer } from './mods/lite-mode-viewer'
import { MiscViewer } from './mods/misc-viewer'
import { SettingItem, SettingList } from './mods/setting-comp'
import { ThemeViewer } from './mods/theme-viewer'
import { UpdateSettingsViewer } from './mods/update-settings-viewer'
import { UpdateViewer } from './mods/update-viewer'
import { UserAgentViewer } from './mods/user-agent-viewer'

interface Props {
  onError?: (err: Error) => void
}

const SettingAppAdvanced = ({ onError: _ }: Props) => {
  const { t } = useTranslation()
  const { verge } = useVerge()

  // 更新入口：与 use-update 一致，按当前代理模式解析检查更新用的代理
  const updateProxy = useMemo(
    () =>
      resolveUpdateProxy(verge?.proxy_host, verge?.verge_mixed_port, {
        entry: verge?.update_proxy_entry,
        enableTunMode: verge?.enable_tun_mode,
        enableSystemProxy: verge?.enable_system_proxy,
        portProxies: verge?.port_proxies,
      }),
    [
      verge?.proxy_host,
      verge?.verge_mixed_port,
      verge?.update_proxy_entry,
      verge?.enable_tun_mode,
      verge?.enable_system_proxy,
      verge?.port_proxies,
    ],
  )

  const accelPrefix =
    verge?.update_proxy_entry === 'accel'
      ? verge?.update_accel_prefix
      : undefined

  const configRef = useRef<DialogRef>(null)
  const hotkeyRef = useRef<DialogRef>(null)
  const miscRef = useRef<DialogRef>(null)
  const themeRef = useRef<DialogRef>(null)
  const layoutRef = useRef<DialogRef>(null)
  const updateRef = useRef<DialogRef>(null)
  const updateSettingsRef = useRef<DialogRef>(null)
  const backupRef = useRef<DialogRef>(null)
  const liteModeRef = useRef<DialogRef>(null)
  const userAgentRef = useRef<DialogRef>(null)

  const onCheckUpdate = async () => {
    try {
      const info = await checkUpdate({ proxy: updateProxy, accelPrefix })
      updateLastCheckTime()
      // 同步到 useUpdate 的查询缓存，确保弹窗展示的是本次检查到的版本与说明
      queryClient.setQueryData(updateQueryKey(updateProxy, accelPrefix), info)
      if (!info?.available) {
        showNotice.success(
          'settings.components.app.advanced.notifications.latestVersion',
        )
      } else {
        updateRef.current?.open()
      }
    } catch (err: any) {
      // 网络抖动时若已有缓存的可用更新，直接展示弹窗而不是报错
      const cached = queryClient.getQueryData<Update | null>(
        updateQueryKey(updateProxy, accelPrefix),
      )
      if (cached?.available && cached.version) {
        updateRef.current?.open()
        return
      }
      showNotice.error(err)
    }
  }

  const onExportDiagnosticInfo = useCallback(async () => {
    await exportDiagnosticInfo()
    showNotice.success('shared.feedback.notifications.common.copySuccess', 1000)
  }, [])

  const copyVersion = useCallback(() => {
    navigator.clipboard.writeText(`v${version}`).then(() => {
      showNotice.success(
        'settings.components.app.advanced.notifications.versionCopied',
        1000,
      )
    })
  }, [])

  return (
    <SettingList title={t('settings.components.app.advanced.title')}>
      <ThemeViewer ref={themeRef} />
      <ConfigViewer ref={configRef} />
      <HotkeyViewer ref={hotkeyRef} />
      <MiscViewer ref={miscRef} />
      <LayoutViewer ref={layoutRef} />
      <UpdateViewer ref={updateRef} />
      <UpdateSettingsViewer ref={updateSettingsRef} />
      <BackupViewer ref={backupRef} />
      <LiteModeViewer ref={liteModeRef} />
      <UserAgentViewer ref={userAgentRef} />

      <SettingItem
        onClick={() => backupRef.current?.open()}
        label={t('settings.components.app.advanced.fields.backupSetting')}
        extra={
          <TooltipIcon
            title={t('settings.components.app.advanced.tooltips.backupInfo')}
            sx={{ opacity: '0.7' }}
          />
        }
      />

      <SettingItem
        onClick={() => configRef.current?.open()}
        label={t('settings.components.app.advanced.fields.runtimeConfig')}
      />

      <SettingItem
        onClick={() => userAgentRef.current?.open()}
        label={t(
          'settings.components.app.advanced.fields.subscriptionUserAgent',
        )}
        extra={
          <TooltipIcon
            title={t(
              'settings.components.app.advanced.tooltips.subscriptionUserAgent',
            )}
            sx={{ opacity: '0.7' }}
          />
        }
      />

      <SettingItem
        onClick={openAppDir}
        label={t('settings.components.app.advanced.fields.openConfDir')}
        extra={
          <TooltipIcon
            title={t('settings.components.app.advanced.tooltips.openConfDir')}
            sx={{ opacity: '0.7' }}
          />
        }
      />

      <SettingItem
        onClick={openCoreDir}
        label={t('settings.components.app.advanced.fields.openCoreDir')}
      />

      <SettingItem
        onClick={openLogsDir}
        label={t('settings.components.app.advanced.fields.openLogsDir')}
      />

      <SettingItem
        onClick={onCheckUpdate}
        label={t('settings.components.app.advanced.fields.checkUpdates')}
        extra={
          <TooltipIcon
            icon={SettingsRounded}
            title={t(
              'settings.components.app.advanced.tooltips.updateSettings',
            )}
            onClick={(e) => {
              e.stopPropagation()
              updateSettingsRef.current?.open()
            }}
          />
        }
      />

      <SettingItem
        onClick={openDevTools}
        label={t('settings.components.app.advanced.fields.openDevTools')}
      />

      <SettingItem
        label={t('settings.components.app.advanced.fields.liteModeSettings')}
        extra={
          <TooltipIcon
            title={t('settings.components.app.advanced.tooltips.liteMode')}
            sx={{ opacity: '0.7' }}
          />
        }
        onClick={() => liteModeRef.current?.open()}
      />

      <SettingItem
        onClick={() => {
          exitApp()
        }}
        label={t('settings.components.app.advanced.fields.exit')}
      />

      <SettingItem
        label={t('settings.components.app.advanced.fields.exportDiagnostics')}
        extra={
          <TooltipIcon
            icon={ContentCopyRounded}
            onClick={onExportDiagnosticInfo}
          />
        }
      ></SettingItem>

      <SettingItem
        label={t('settings.components.app.advanced.fields.appVersion')}
        extra={
          <TooltipIcon
            icon={ContentCopyRounded}
            onClick={copyVersion}
            title={t('settings.components.app.advanced.actions.copyVersion')}
          />
        }
      >
        <Typography sx={{ py: '7px', pr: 1 }}>v{version}</Typography>
      </SettingItem>
    </SettingList>
  )
}

export default SettingAppAdvanced
