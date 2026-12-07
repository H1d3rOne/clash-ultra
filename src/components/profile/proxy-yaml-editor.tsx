import {
  Button,
  Dialog,
  DialogActions,
  DialogContent,
  DialogTitle,
} from '@mui/material'
import yaml from 'js-yaml'
import { useEffect, useState } from 'react'
import { useTranslation } from 'react-i18next'

import { MonacoEditor } from '@/components/base'
import { showNotice } from '@/services/notice-service'
import { useThemeMode } from '@/services/states'
import getSystem from '@/utils/get-system'

interface Props {
  open: boolean
  proxy: IProxyConfig | null
  onClose: () => void
  onSave: (proxy: IProxyConfig) => void
}

/** 单个节点的 YAML 可视化编辑对话框（复用 Monaco 编辑器） */
export const ProxyYamlEditor = (props: Props) => {
  const { open, proxy, onClose, onSave } = props
  const { t } = useTranslation()
  const themeMode = useThemeMode()
  const [value, setValue] = useState('')

  // 对话框每次打开时以传入节点初始化编辑器内容；这是有意的受控初始化，
  // 不是渲染期的派生状态（Monaco 需要可变 value 供用户编辑）。
  useEffect(() => {
    if (open && proxy) {
      // eslint-disable-next-line @eslint-react/set-state-in-effect
      setValue(yaml.dump(proxy, { forceQuotes: true }))
    }
  }, [open, proxy])

  const handleSave = () => {
    try {
      const parsed = yaml.load(value) as IProxyConfig | null
      if (
        !parsed ||
        typeof parsed !== 'object' ||
        typeof parsed.name !== 'string' ||
        !parsed.name.trim() ||
        typeof parsed.type !== 'string' ||
        !parsed.type.trim()
      ) {
        showNotice.error('profiles.modals.proxiesEditor.invalidNode')
        return
      }
      onSave(parsed)
      onClose()
    } catch (err) {
      showNotice.error(err)
    }
  }

  return (
    <Dialog
      open={open}
      onClose={onClose}
      maxWidth="md"
      fullWidth
      disableEnforceFocus
    >
      <DialogTitle>
        {t('profiles.modals.proxiesEditor.title')}
        {proxy ? ` - ${proxy.name}` : ''}
      </DialogTitle>

      <DialogContent sx={{ height: '60vh' }}>
        <MonacoEditor
          height="100%"
          language="yaml"
          value={value}
          theme={themeMode === 'light' ? 'light' : 'vs-dark'}
          options={{
            tabSize: 2,
            minimap: {
              enabled: document.documentElement.clientWidth >= 1500,
            },
            mouseWheelZoom: true,
            quickSuggestions: {
              strings: true,
              comments: true,
              other: true,
            },
            padding: {
              top: 33,
            },
            fontFamily: `Fira Code, JetBrains Mono, Roboto Mono, "Source Code Pro", Consolas, Menlo, Monaco, monospace, "Courier New", "Apple Color Emoji"${
              getSystem() === 'windows' ? ', twemoji mozilla' : ''
            }`,
            fontLigatures: false,
            smoothScrolling: true,
          }}
          onChange={(next) => setValue(next ?? '')}
        />
      </DialogContent>

      <DialogActions>
        <Button onClick={onClose} variant="outlined">
          {t('shared.actions.cancel')}
        </Button>
        <Button onClick={handleSave} variant="contained">
          {t('shared.actions.save')}
        </Button>
      </DialogActions>
    </Dialog>
  )
}
