import {
  List,
  ListItem,
  ListItemText,
  MenuItem,
  Select,
  TextField,
} from '@mui/material'
import { useLockFn } from 'ahooks'
import type { Ref } from 'react'
import { useImperativeHandle, useState } from 'react'
import { useTranslation } from 'react-i18next'

import { BaseDialog, DialogRef, Switch } from '@/components/base'
import { useVerge } from '@/hooks/use-app-config'
import { showNotice } from '@/services/notice-service'

type EntryOption = { value: string; label: string }

/** 规范化加速前缀：仅接受 https 地址（Tauri updater 强制 https endpoints），统一以 `/` 结尾 */
const normalizeAccelPrefix = (raw: string): string | null => {
  const trimmed = raw.trim().replace(/\/+$/, '')
  if (!trimmed) return null
  try {
    const url = new URL(trimmed)
    if (url.protocol !== 'https:') return null
    if (!url.hostname) return null
    return `${trimmed}/`
  } catch {
    return null
  }
}

export function UpdateSettingsViewer({ ref }: { ref?: Ref<DialogRef> }) {
  const { t } = useTranslation()
  const { verge, patchVerge } = useVerge()

  const [open, setOpen] = useState(false)
  const [values, setValues] = useState({
    autoCheckUpdate: true,
    updateProxyEntry: 'direct',
    accelPrefix: '',
  })

  // 三种代理模式互斥，只列出当前启用的那一种；外加固定「直连」。
  const entryOptions: EntryOption[] = []
  if (verge?.enable_tun_mode) {
    entryOptions.push({
      value: 'kernel',
      label: t('settings.modals.updateSettings.updateEntryTun'),
    })
  } else if (verge?.enable_system_proxy) {
    entryOptions.push({
      value: 'kernel',
      label: t('settings.modals.updateSettings.updateEntrySystem'),
    })
  } else {
    // 端口代理模式：列出所有已启用的端口代理
    for (const item of verge?.port_proxies ?? []) {
      if (!item.enabled || !item.port) continue
      entryOptions.push({
        value: `port:${item.id ?? ''}`,
        label: `${item.name || t('settings.modals.updateSettings.updateEntryPort')} (${item.port})`,
      })
    }
  }
  entryOptions.push({
    value: 'accel',
    label: t('settings.modals.updateSettings.updateEntryAccel'),
  })
  entryOptions.push({
    value: 'direct',
    label: t('settings.modals.updateSettings.updateEntryDirect'),
  })

  // 打开的瞬间把保存值归一到当前有效选项，避免模式切换后残留无效值
  const normalizeEntry = (saved?: string | null): string => {
    const valid = new Set(entryOptions.map((o) => o.value))
    if (saved && valid.has(saved)) return saved
    // 旧值 current / kernel 或失效值：优先选当前模式的第一个代理（不能误选 accel），否则直连
    if (saved === 'current' || saved === 'kernel') {
      const firstProxy = entryOptions.find(
        (o) => o.value !== 'direct' && o.value !== 'accel',
      )
      return firstProxy?.value ?? 'direct'
    }
    return 'direct'
  }

  useImperativeHandle(ref, () => ({
    open: () => {
      setValues({
        autoCheckUpdate: verge?.auto_check_update ?? true,
        updateProxyEntry: normalizeEntry(verge?.update_proxy_entry),
        accelPrefix: verge?.update_accel_prefix ?? '',
      })
      setOpen(true)
    },
    close: () => setOpen(false),
  }))

  const onSave = useLockFn(async () => {
    const normalizedPrefix = normalizeAccelPrefix(values.accelPrefix)
    if (values.updateProxyEntry === 'accel' && !normalizedPrefix) {
      showNotice.error('settings.modals.updateSettings.accelPrefixInvalid')
      return
    }
    try {
      await patchVerge({
        auto_check_update: values.autoCheckUpdate,
        update_proxy_entry: values.updateProxyEntry,
        // 空字符串表示清空（patch_config 仅在 Some 时覆盖字段）
        update_accel_prefix: normalizedPrefix ?? '',
      })
      setOpen(false)
    } catch (err) {
      showNotice.error(err)
    }
  })

  return (
    <BaseDialog
      open={open}
      title={t('settings.modals.updateSettings.title')}
      contentSx={{ width: 460 }}
      okBtn={t('shared.actions.save')}
      cancelBtn={t('shared.actions.cancel')}
      onClose={() => setOpen(false)}
      onCancel={() => setOpen(false)}
      onOk={onSave}
    >
      <List>
        <ListItem sx={{ padding: '5px 2px' }}>
          <ListItemText
            primary={t('settings.modals.updateSettings.autoCheckUpdate')}
            secondary={t('settings.modals.updateSettings.autoCheckUpdateDesc')}
          />
          <Switch
            edge="end"
            checked={values.autoCheckUpdate}
            onChange={(_, c) =>
              setValues((v) => ({ ...v, autoCheckUpdate: c }))
            }
          />
        </ListItem>

        <ListItem sx={{ padding: '5px 2px' }}>
          <ListItemText
            primary={t('settings.modals.updateSettings.updateEntry')}
            secondary={t('settings.modals.updateSettings.updateEntryDesc')}
          />
          <Select
            size="small"
            value={values.updateProxyEntry}
            onChange={(e) =>
              setValues((v) => ({
                ...v,
                updateProxyEntry: e.target.value as string,
              }))
            }
            sx={{ minWidth: 160, ml: 1 }}
          >
            {entryOptions.map((option) => (
              <MenuItem value={option.value} key={option.value}>
                {option.label}
              </MenuItem>
            ))}
          </Select>
        </ListItem>

        <ListItem sx={{ padding: '5px 2px 12px', display: 'block' }}>
          <ListItemText
            primary={t('settings.modals.updateSettings.accelPrefix')}
            secondary={t('settings.modals.updateSettings.accelPrefixDesc')}
            sx={{ mb: 1 }}
          />
          <TextField
            fullWidth
            size="small"
            placeholder="https://edgeone.gh-proxy.com/"
            value={values.accelPrefix}
            onChange={(e) =>
              setValues((v) => ({ ...v, accelPrefix: e.target.value }))
            }
          />
        </ListItem>
      </List>
    </BaseDialog>
  )
}
