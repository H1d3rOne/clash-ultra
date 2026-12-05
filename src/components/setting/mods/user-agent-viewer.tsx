import {
  Box,
  Button,
  FormControl,
  InputLabel,
  ListSubheader,
  MenuItem,
  Select,
  TextField,
  Typography,
} from '@mui/material'
import { useLockFn } from 'ahooks'
import { forwardRef, useImperativeHandle, useState } from 'react'
import { useTranslation } from 'react-i18next'

import { BaseDialog, DialogRef } from '@/components/base'
import { useVerge } from '@/hooks/use-app-config'
import { showNotice } from '@/services/notice-service'

type Preset = {
  key: string
  name: string
  value: string
}

type PresetGroup = {
  title: string
  items: Preset[]
}

const UA_GROUPS: PresetGroup[] = [
  {
    title: 'Clash Ultra',
    items: [{ key: 'default', name: 'default (clash-ultra/vX)', value: '' }],
  },
  {
    title: 'Clash',
    items: [
      {
        key: 'clash-verge',
        name: 'Clash Verge Rev 2.x',
        value: 'clash-verge/v2.1.17',
      },
      {
        key: 'clash-for-windows',
        name: 'Clash for Windows 0.x',
        value: 'ClashforWindows/0.20.39',
      },
      {
        key: 'clash-for-android',
        name: 'Clash for Android 2.x',
        value: 'ClashforAndroid/2.5.12',
      },
      {
        key: 'clash-meta-for-android',
        name: 'Clash Meta for Android 2.x',
        value: 'ClashMetaForAndroid/2.11.11 Meta',
      },
      {
        key: 'clashx',
        name: 'ClashX 1.x',
        value: 'ClashX/1.4.9',
      },
      {
        key: 'clash-meta',
        name: 'Clash Meta (mihomo) 1.x',
        value: 'clash-meta/v1.19.0',
      },
    ],
  },
  {
    title: 'V2Ray',
    items: [
      { key: 'v2rayng', name: 'v2rayNG 1.x', value: 'v2rayNG/1.8.29' },
      { key: 'v2rayn', name: 'v2rayN 6.x', value: 'v2rayN/6.40' },
      { key: 'v2rayu', name: 'V2rayU 3.x', value: 'V2rayU/3.0.7' },
    ],
  },
  {
    title: 'sing-box',
    items: [
      { key: 'sing-box', name: 'sing-box 1.x', value: 'sing-box/1.11.5' },
      {
        key: 'sing-box-android',
        name: 'sing-box Android 1.x',
        value: 'sing-box-android/1.11.5',
      },
    ],
  },
  {
    title: 'Browser',
    items: [
      {
        key: 'chrome-win',
        name: 'Chrome (Windows)',
        value:
          'Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36',
      },
      {
        key: 'chrome-mac',
        name: 'Chrome (macOS)',
        value:
          'Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36',
      },
      {
        key: 'chrome-android',
        name: 'Chrome (Android)',
        value:
          'Mozilla/5.0 (Linux; Android 14; Pixel 8) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Mobile Safari/537.36',
      },
      {
        key: 'chrome-ios',
        name: 'Chrome (iOS)',
        value:
          'Mozilla/5.0 (iPhone; CPU iPhone OS 18_2 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) CriOS/131.0.0.0 Mobile/15E148 Safari/604.1',
      },
      {
        key: 'firefox-win',
        name: 'Firefox (Windows)',
        value:
          'Mozilla/5.0 (Windows NT 10.0; Win64; x64; rv:133.0) Gecko/20100101 Firefox/133.0',
      },
      {
        key: 'firefox-mac',
        name: 'Firefox (macOS)',
        value:
          'Mozilla/5.0 (Macintosh; Intel Mac OS X 10.15; rv:133.0) Gecko/20100101 Firefox/133.0',
      },
      {
        key: 'safari-mac',
        name: 'Safari (macOS)',
        value:
          'Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.2 Safari/605.1.15',
      },
      {
        key: 'safari-ios',
        name: 'Safari (iOS)',
        value:
          'Mozilla/5.0 (iPhone; CPU iPhone OS 18_2 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.2 Mobile/15E148 Safari/604.1',
      },
      {
        key: 'edge-win',
        name: 'Edge (Windows)',
        value:
          'Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36 Edg/131.0.0.0',
      },
    ],
  },
  {
    title: 'Other',
    items: [
      {
        key: 'shadowrocket',
        name: 'Shadowrocket 2.x',
        value: 'Shadowrocket/2.2.9',
      },
      { key: 'stash', name: 'Stash 1.x', value: 'Stash/1.2.0' },
    ],
  },
]

const ALL_PRESETS = UA_GROUPS.flatMap((group) => group.items)

const findPresetKey = (value: string) =>
  ALL_PRESETS.find((preset) => preset.value === value)?.key

export const UserAgentViewer = forwardRef<DialogRef>((_, ref) => {
  const { t } = useTranslation()
  const { verge, patchVerge } = useVerge()

  const [open, setOpen] = useState(false)
  const [value, setValue] = useState('')
  const [selected, setSelected] = useState('default')

  useImperativeHandle(ref, () => ({
    open: () => {
      const current = verge?.subscription_user_agent ?? ''
      setValue(current)
      setSelected(findPresetKey(current) ?? 'custom')
      setOpen(true)
    },
    close: () => setOpen(false),
  }))

  const onPresetChange = (key: string) => {
    setSelected(key)
    if (key === 'custom') return // 保留当前值供编辑
    setValue(ALL_PRESETS.find((preset) => preset.key === key)?.value ?? '')
  }

  const onValueChange = (next: string) => {
    setValue(next)
    setSelected(findPresetKey(next) ?? 'custom')
  }

  const onSave = useLockFn(async () => {
    try {
      await patchVerge({ subscription_user_agent: value.trim() })
      setOpen(false)
      showNotice.success('settings.modals.userAgent.notifications.saved')
    } catch (err) {
      showNotice.error(err)
    }
  })

  return (
    <BaseDialog
      open={open}
      title={t('settings.modals.userAgent.title')}
      contentSx={{ width: 520 }}
      okBtn={t('shared.actions.save')}
      cancelBtn={t('shared.actions.cancel')}
      onClose={() => setOpen(false)}
      onCancel={() => setOpen(false)}
      onOk={onSave}
    >
      <Typography
        variant="body2"
        color="text.secondary"
        sx={{ mb: 2, lineHeight: 1.6 }}
      >
        {t('settings.modals.userAgent.description')}
      </Typography>

      <FormControl fullWidth size="small" sx={{ mb: 2 }}>
        <InputLabel id="ua-preset-label">
          {t('settings.modals.userAgent.presetsTitle')}
        </InputLabel>
        <Select
          labelId="ua-preset-label"
          value={selected}
          label={t('settings.modals.userAgent.presetsTitle')}
          onChange={(event) => onPresetChange(event.target.value)}
          MenuProps={{ slotProps: { paper: { sx: { maxHeight: 360 } } } }}
        >
          {UA_GROUPS.flatMap((group) => [
            <ListSubheader key={`header-${group.title}`}>
              {group.title}
            </ListSubheader>,
            ...group.items.map((preset) => (
              <MenuItem key={preset.key} value={preset.key}>
                {preset.key === 'default'
                  ? t('settings.modals.userAgent.defaultOption')
                  : preset.name}
              </MenuItem>
            )),
          ])}
          <ListSubheader key="header-custom">
            {t('settings.modals.userAgent.customGroup')}
          </ListSubheader>
          <MenuItem value="custom">
            {t('settings.modals.userAgent.customOption')}
          </MenuItem>
        </Select>
      </FormControl>

      <TextField
        fullWidth
        size="small"
        multiline
        minRows={2}
        maxRows={4}
        autoComplete="off"
        autoCorrect="off"
        autoCapitalize="off"
        spellCheck={false}
        label={t('settings.modals.userAgent.fieldLabel')}
        placeholder={t('settings.modals.userAgent.placeholder')}
        value={value}
        onChange={(event) => onValueChange(event.target.value)}
        slotProps={{
          htmlInput: {
            autoComplete: 'off',
            autocapitalize: 'off',
            spellcheck: false,
          },
        }}
      />

      <Box sx={{ mt: 1.5, display: 'flex', justifyContent: 'flex-end' }}>
        <Button
          size="small"
          variant="text"
          onClick={() => onPresetChange('default')}
        >
          {t('settings.modals.userAgent.reset')}
        </Button>
      </Box>

      <Typography
        variant="caption"
        color="text.secondary"
        sx={{ mt: 1, display: 'block', lineHeight: 1.6 }}
      >
        {t('settings.modals.userAgent.priorityNote')}
      </Typography>
    </BaseDialog>
  )
})
