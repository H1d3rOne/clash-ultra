import { Box, alpha, useTheme } from '@mui/material'

export const FluxBackground = () => {
  const theme = useTheme()
  const isDark = theme.palette.mode === 'dark'
  const primary = theme.palette.primary.main
  const secondary = theme.palette.secondary.main

  return (
    <Box
      aria-hidden
      sx={{
        position: 'absolute',
        inset: 0,
        overflow: 'hidden',
        pointerEvents: 'none',
        zIndex: 0,
      }}
    >
      <Box
        sx={{
          position: 'absolute',
          inset: 0,
          background: `
            radial-gradient(ellipse 62% 42% at 8% 0%, ${alpha(primary, isDark ? 0.1 : 0.07)}, transparent 70%),
            radial-gradient(ellipse 58% 40% at 96% 6%, ${alpha(secondary, isDark ? 0.08 : 0.055)}, transparent 72%),
            radial-gradient(ellipse 70% 50% at 50% 108%, ${alpha(primary, isDark ? 0.05 : 0.035)}, transparent 72%)
          `,
        }}
      />
      <Box
        sx={{
          position: 'absolute',
          inset: 0,
          backgroundImage: `radial-gradient(circle, ${alpha(
            isDark ? '#ffffff' : primary,
            isDark ? 0.07 : 0.09,
          )} 0.7px, transparent 0.9px)`,
          backgroundSize: '24px 24px',
          maskImage:
            'radial-gradient(ellipse 64% 54% at 50% 32%, #000 0%, transparent 78%)',
          WebkitMaskImage:
            'radial-gradient(ellipse 64% 54% at 50% 32%, #000 0%, transparent 78%)',
          opacity: 0.32,
        }}
      />
    </Box>
  )
}
