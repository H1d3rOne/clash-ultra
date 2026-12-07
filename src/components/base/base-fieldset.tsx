import { Box, alpha } from '@mui/material'
import type { ReactNode } from 'react'

type Props = {
  label: string
  fontSize?: string
  width?: string
  padding?: string
  children?: ReactNode
}

export const BaseFieldset: React.FC<Props> = ({
  label,
  fontSize,
  width,
  padding,
  children,
}: Props) => {
  const fieldsetPadding = padding ?? '16px'

  return (
    <Box
      component="fieldset"
      sx={(theme) => ({
        position: 'relative',
        minWidth: 0,
        border: '1px solid',
        borderColor: alpha(theme.palette.text.primary, 0.14),
        borderRadius: 2,
        width: width ?? 'auto',
        padding: fieldsetPadding,
      })}
    >
      <Box
        component="legend"
        sx={{
          position: 'absolute',
          top: '-10px',
          left: fieldsetPadding,
          px: 0.75,
          backgroundColor: 'background.paper',
          color: 'text.secondary',
          fontSize: fontSize ?? '0.82em',
          fontWeight: 650,
          letterSpacing: '0.01em',
        }}
      >
        {label}
      </Box>
      {children}
    </Box>
  )
}
