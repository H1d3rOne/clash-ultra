import { Box, Typography, alpha, useTheme } from '@mui/material'
import { forwardRef, type ReactNode } from 'react'

interface EnhancedCardProps {
  title: ReactNode
  icon: ReactNode
  action?: ReactNode
  children: ReactNode
  iconColor?: 'primary' | 'secondary' | 'error' | 'warning' | 'info' | 'success'
  minHeight?: number | string
  noContentPadding?: boolean
}

export const EnhancedCard = forwardRef<HTMLElement, EnhancedCardProps>(
  (
    {
      title,
      icon,
      action,
      children,
      iconColor = 'primary',
      minHeight,
      noContentPadding = false,
    },
    ref,
  ) => {
    const theme = useTheme()
    const accent = theme.palette[iconColor].main
    const titleTruncateStyle = {
      minWidth: 0,
      maxWidth: '100%',
      overflow: 'hidden',
      textOverflow: 'ellipsis',
      whiteSpace: 'nowrap',
      display: 'block',
    }

    return (
      <Box
        className="home-enhanced-card"
        ref={ref}
        sx={{
          position: 'relative',
          height: '100%',
          display: 'flex',
          flexDirection: 'column',
          overflow: 'hidden',
          borderRadius: 2.5,
          border: '1px solid',
          borderColor: alpha(theme.palette.text.primary, 0.08),
          backgroundColor: theme.palette.background.paper,
          boxShadow:
            theme.palette.mode === 'light'
              ? '0 1px 2px rgba(15, 23, 42, 0.04), 0 12px 32px rgba(15, 23, 42, 0.06)'
              : '0 1px 2px rgba(0, 0, 0, 0.28), 0 16px 38px rgba(0, 0, 0, 0.24)',
          transition: theme.transitions.create(
            ['transform', 'box-shadow', 'border-color'],
            { duration: 180 },
          ),
          '&:hover': {
            transform: 'translateY(-2px)',
            borderColor: alpha(accent, 0.24),
            boxShadow:
              theme.palette.mode === 'light'
                ? '0 2px 6px rgba(15, 23, 42, 0.06), 0 28px 72px rgba(15, 23, 42, 0.14)'
                : '0 2px 8px rgba(0, 0, 0, 0.34), 0 30px 76px rgba(0, 0, 0, 0.44)',
          },
        }}
      >
        <Box
          className="home-enhanced-card__header"
          sx={{
            position: 'relative',
            px: 2,
            py: 1.4,
            display: 'flex',
            alignItems: 'center',
            justifyContent: 'space-between',
            gap: 1.5,
            borderBottom: '1px solid',
            borderColor: alpha(theme.palette.text.primary, 0.07),
          }}
        >
          <Box
            sx={{
              display: 'flex',
              alignItems: 'center',
              minWidth: 0,
              flex: 1,
              overflow: 'hidden',
            }}
          >
            <Box
              className="home-enhanced-card__header-icon"
              sx={{
                display: 'flex',
                alignItems: 'center',
                justifyContent: 'center',
                width: 36,
                height: 36,
                mr: 1.5,
                flexShrink: 0,
                borderRadius: 1.4,
                border: '1px solid',
                borderColor: alpha(accent, 0.16),
                backgroundColor: alpha(accent, 0.1),
                color: accent,
              }}
            >
              {icon}
            </Box>
            <Box sx={{ minWidth: 0, flex: 1 }}>
              {typeof title === 'string' ? (
                <Typography
                  variant="h6"
                  sx={{
                    ...titleTruncateStyle,
                    fontSize: 15,
                    fontWeight: 680,
                    letterSpacing: '-0.015em',
                    color: theme.palette.text.primary,
                  }}
                  title={title}
                >
                  {title}
                </Typography>
              ) : (
                <Box sx={titleTruncateStyle}>{title}</Box>
              )}
            </Box>
          </Box>
          {action && (
            <Box
              sx={{
                flexShrink: 0,
                display: 'flex',
                alignItems: 'center',
                height: 28,
                '& .MuiButton-root, & .MuiIconButton-root': {
                  height: 26,
                  minWidth: 0,
                },
                '& .MuiIconButton-root': {
                  width: 26,
                },
              }}
            >
              {action}
            </Box>
          )}
        </Box>

        <Box
          className="home-enhanced-card__body"
          sx={{
            flex: 1,
            display: 'flex',
            flexDirection: 'column',
            p: noContentPadding ? 0 : 2,
            position: 'relative',
            minWidth: 0,
            ...(minHeight && { minHeight }),
          }}
        >
          {children}
        </Box>
      </Box>
    )
  },
)
