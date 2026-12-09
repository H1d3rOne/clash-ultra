import { Button, Stack, Switch } from '@mui/material'
import { invoke } from '@tauri-apps/api/core'
import { useEffect, useState } from 'react'
import { useTranslation } from 'react-i18next'

import { showNotice } from '@/services/notice-service'

import { SettingItem, SettingList } from './mods/setting-comp'

interface McpStatus {
  enabled: boolean
  control: boolean
  tests: boolean
  endpoint: string
}

export const SettingMcp = () => {
  const { t } = useTranslation()
  const [status, setStatus] = useState<McpStatus>()
  const [busy, setBusy] = useState(false)

  useEffect(() => {
    let active = true
    invoke<McpStatus>('mcp_status')
      .then((value) => {
        if (active) setStatus(value)
      })
      .catch((err) => {
        if (active) showNotice.error(err)
      })
    return () => {
      active = false
    }
  }, [])

  const run = async (action: () => Promise<void>) => {
    if (busy) return
    setBusy(true)
    try {
      await action()
    } catch (err) {
      showNotice.error(String(err))
      // A settings save failure closes the endpoint; discard stale switch state.
      setStatus(await invoke<McpStatus>('mcp_status').catch(() => undefined))
    } finally {
      setBusy(false)
    }
  }
  const label = t('settings.mcp.enable')
  return (
    <SettingList title="MCP">
      <SettingItem label={label} secondary={status?.endpoint}>
        <Switch
          checked={status?.enabled ?? false}
          disabled={!status || busy}
          slotProps={{ input: { 'aria-label': label } }}
          onChange={(_, enabled) =>
            void run(async () => {
              setStatus(await invoke<McpStatus>('set_mcp_enabled', { enabled }))
            })
          }
        />
      </SettingItem>
      {status?.enabled && (
        <SettingItem
          label={t('settings.mcp.control')}
          secondary={t('settings.mcp.controlHint')}
        >
          <Switch
            checked={status.control}
            disabled={busy}
            slotProps={{ input: { 'aria-label': t('settings.mcp.control') } }}
            onChange={(_, allow) =>
              void run(async () => {
                setStatus(await invoke<McpStatus>('set_mcp_control', { allow }))
              })
            }
          />
        </SettingItem>
      )}
      {status?.enabled && (
        <SettingItem
          label={t('settings.mcp.tests')}
          secondary={t('settings.mcp.testsHint')}
        >
          <Switch
            checked={status.tests}
            disabled={busy}
            slotProps={{ input: { 'aria-label': t('settings.mcp.tests') } }}
            onChange={(_, allow) =>
              void run(async () => {
                setStatus(await invoke<McpStatus>('set_mcp_tests', { allow }))
              })
            }
          />
        </SettingItem>
      )}
      {status?.enabled && (
        <SettingItem label={t('settings.mcp.credentials')}>
          <Stack direction="row" spacing={1}>
            <Button
              disabled={busy}
              onClick={() =>
                void run(async () => {
                  await invoke('copy_mcp_token')
                  showNotice.success(
                    'shared.feedback.notifications.common.copySuccess',
                  )
                })
              }
            >
              {t('settings.mcp.copy')}
            </Button>
            <Button
              disabled={busy}
              onClick={() =>
                void run(async () => {
                  await invoke('rotate_mcp_token')
                  showNotice.success('settings.mcp.rotated')
                })
              }
            >
              {t('settings.mcp.rotate')}
            </Button>
          </Stack>
        </SettingItem>
      )}
    </SettingList>
  )
}
