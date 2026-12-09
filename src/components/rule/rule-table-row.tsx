import { Box, Typography } from '@mui/material'

import type { SourcedRule } from '@/hooks/use-all-rules'

const COLOR = [
  'primary',
  'secondary',
  'info.main',
  'warning.main',
  'success.main',
]

const parseColor = (text: string) => {
  if (text === 'REJECT' || text === 'REJECT-DROP') return 'error.main'
  if (text === 'DIRECT') return 'text.primary'

  let sum = 0
  for (let i = 0; i < text.length; i++) {
    sum += text.charCodeAt(i)
  }
  return COLOR[sum % COLOR.length]
}

interface Props {
  value: SourcedRule
  mainSourceLabel: string
  borderColor: string
}

export const RULE_TABLE_ROW_HEIGHT = 40

const RuleTableRow = ({ value, mainSourceLabel, borderColor }: Props) => {
  // 直接显示订阅名；订阅名为空时兜底（主订阅显示“主订阅”，端口代理显示其 id 由 hook 保证非空）
  const sourceLabel = value.source.trim()
    ? value.source
    : value.sourceKind === 'main'
      ? mainSourceLabel
      : '-'

  return (
    <Box
      sx={{
        display: 'flex',
        height: RULE_TABLE_ROW_HEIGHT,
        borderBottom: `1px solid ${borderColor}`,
        color: 'text.primary',
        fontSize: 13,
      }}
    >
      <Box
        sx={{
          flex: '0 0 200px',
          minWidth: 0,
          px: 1.5,
          display: 'flex',
          alignItems: 'center',
          borderRight: `1px solid ${borderColor}`,
        }}
      >
        <Typography
          variant="body2"
          noWrap
          title={sourceLabel}
          sx={{
            color:
              value.sourceKind === 'main' ? 'primary.main' : 'text.secondary',
          }}
        >
          {sourceLabel}
        </Typography>
      </Box>

      <Box
        sx={{
          flex: 1,
          minWidth: 0,
          px: 1.5,
          display: 'flex',
          alignItems: 'center',
          gap: 1.5,
        }}
      >
        <Typography
          component="span"
          variant="caption"
          noWrap
          sx={{ color: 'text.secondary', minWidth: 76, flexShrink: 0 }}
        >
          {value.type}
        </Typography>
        <Typography
          component="span"
          variant="body2"
          noWrap
          title={value.payload ?? ''}
          sx={{ userSelect: 'text', minWidth: 0 }}
        >
          {value.payload || '-'}
        </Typography>
      </Box>

      <Box
        sx={{
          flex: '0 0 200px',
          minWidth: 0,
          px: 1.5,
          display: 'flex',
          alignItems: 'center',
          borderLeft: `1px solid ${borderColor}`,
        }}
      >
        <Typography
          variant="body2"
          noWrap
          title={value.proxy}
          sx={{ color: parseColor(value.proxy), userSelect: 'text' }}
        >
          {value.proxy}
        </Typography>
      </Box>
    </Box>
  )
}

export default RuleTableRow
