import { alpha, type Theme } from '@mui/material'

export type DesignMode = 'light' | 'dark'

export type DesignTokens = {
  canvas: string
  canvasEnd: string
  canvasShine: string
  surface: string
  surfaceRaised: string
  surfaceMuted: string
  surfaceShine: string
  border: string
  borderStrong: string
  hover: string
  primary: string
  primarySoft: string
  secondary: string
  shadow: string
  shadowLg: string
  focus: string
  header: string
  dock: string
  input: string
  tooltipBg: string
  tooltipText: string
  scrollbar: string
}

export const defaultDesignTokens: Record<DesignMode, DesignTokens> = {
  light: {
    canvas: '#F8FCF9',
    canvasEnd: '#F1F8F4',
    canvasShine:
      'linear-gradient(118deg, rgba(255, 255, 255, 0.72) 0%, rgba(255, 255, 255, 0.18) 34%, transparent 56%)',
    surface: 'rgba(255, 255, 255, 0.86)',
    surfaceRaised: 'rgba(255, 255, 255, 0.94)',
    surfaceMuted: '#E7F2EB',
    surfaceShine:
      'linear-gradient(135deg, rgba(255, 255, 255, 0.46), transparent 46%)',
    border: 'rgba(34, 54, 45, 0.09)',
    borderStrong: 'rgba(34, 54, 45, 0.16)',
    hover: 'rgba(47, 125, 104, 0.06)',
    primary: '#2F7D68',
    primarySoft: 'rgba(47, 125, 104, 0.1)',
    secondary: '#6E9F8C',
    shadow:
      '0 1px 2px rgba(34, 54, 45, 0.04), 0 14px 34px rgba(34, 54, 45, 0.07)',
    shadowLg:
      '0 2px 6px rgba(34, 54, 45, 0.05), 0 30px 76px rgba(34, 54, 45, 0.13)',
    focus: '0 0 0 3px rgba(47, 125, 104, 0.2)',
    header: 'rgba(255, 255, 255, 0.78)',
    dock: 'rgba(255, 255, 255, 0.84)',
    input: 'rgba(255, 255, 255, 0.9)',
    tooltipBg: '#22362D',
    tooltipText: '#F8FCF9',
    scrollbar: 'rgba(104, 122, 112, 0.38)',
  },
  dark: {
    canvas: '#0D1211',
    canvasEnd: '#101816',
    canvasShine:
      'linear-gradient(118deg, rgba(255, 255, 255, 0.08) 0%, rgba(255, 255, 255, 0.02) 34%, transparent 56%)',
    surface: 'rgba(21, 28, 26, 0.82)',
    surfaceRaised: 'rgba(29, 37, 33, 0.92)',
    surfaceMuted: '#111715',
    surfaceShine:
      'linear-gradient(135deg, rgba(255, 255, 255, 0.08), transparent 46%)',
    border: 'rgba(226, 238, 232, 0.1)',
    borderStrong: 'rgba(226, 238, 232, 0.18)',
    hover: 'rgba(226, 238, 232, 0.065)',
    primary: '#7FA6F2',
    primarySoft: 'rgba(127, 166, 242, 0.14)',
    secondary: '#9AB8F5',
    shadow: '0 1px 2px rgba(0, 0, 0, 0.3), 0 16px 38px rgba(0, 0, 0, 0.25)',
    shadowLg: '0 2px 8px rgba(0, 0, 0, 0.36), 0 30px 76px rgba(0, 0, 0, 0.44)',
    focus: '0 0 0 3px rgba(127, 166, 242, 0.28)',
    header: 'rgba(13, 18, 17, 0.82)',
    dock: 'rgba(21, 28, 26, 0.86)',
    input: 'rgba(21, 28, 26, 0.86)',
    tooltipBg: '#EEF3F2',
    tooltipText: '#151C1A',
    scrollbar: 'rgba(154, 168, 164, 0.4)',
  },
}

export const applyDefaultDesignTokens = (
  root: HTMLElement,
  mode: DesignMode,
): void => {
  const tokens = defaultDesignTokens[mode]
  const values: Record<string, string> = {
    '--ultra-canvas': tokens.canvas,
    '--ultra-canvas-end': tokens.canvasEnd,
    '--ultra-canvas-shine': tokens.canvasShine,
    '--ultra-surface': tokens.surface,
    '--ultra-surface-raised': tokens.surfaceRaised,
    '--ultra-surface-muted': tokens.surfaceMuted,
    '--ultra-surface-shine': tokens.surfaceShine,
    '--ultra-border': tokens.border,
    '--ultra-border-strong': tokens.borderStrong,
    '--ultra-hover': tokens.hover,
    '--ultra-primary': tokens.primary,
    '--ultra-primary-soft': tokens.primarySoft,
    '--ultra-secondary': tokens.secondary,
    '--ultra-shadow': tokens.shadow,
    '--ultra-shadow-lg': tokens.shadowLg,
    '--ultra-focus': tokens.focus,
    '--ultra-header': tokens.header,
    '--ultra-dock': tokens.dock,
    '--ultra-input': tokens.input,
    '--ultra-tooltip-bg': tokens.tooltipBg,
    '--ultra-tooltip-text': tokens.tooltipText,
    '--ultra-scrollbar': tokens.scrollbar,
    '--background-color': tokens.canvas,
    '--divider-color': tokens.border,
    '--scroller-color': tokens.scrollbar,
    '--app-surface': tokens.surface,
    '--app-surface-strong': tokens.surfaceRaised,
    '--app-surface-border': tokens.border,
    '--app-surface-hover': tokens.hover,
    '--app-soft-shadow': tokens.shadow,
    '--app-focus-ring': tokens.focus,
    '--window-border-color': tokens.border,
    '--scrollbar-bg': tokens.surfaceMuted,
    '--scrollbar-thumb': tokens.scrollbar,
  }

  Object.entries(values).forEach(([key, value]) => {
    root.style.setProperty(key, value)
  })
}

export const createDefaultDesignShadows = (mode: DesignMode) => {
  const tokens = defaultDesignTokens[mode]
  return [
    'none',
    tokens.shadow,
    `0 2px 4px ${alpha(tokens.canvas, 0.04)}, ${tokens.shadow}`,
    `0 4px 10px ${alpha(tokens.canvas, 0.05)}, ${tokens.shadow}`,
    `0 8px 20px ${alpha(tokens.canvas, 0.06)}, ${tokens.shadow}`,
    `0 12px 28px ${alpha(tokens.canvas, 0.07)}, ${tokens.shadow}`,
    `0 16px 36px ${alpha(tokens.canvas, 0.08)}, ${tokens.shadow}`,
    `0 20px 44px ${alpha(tokens.canvas, 0.09)}, ${tokens.shadow}`,
    `0 24px 52px ${alpha(tokens.canvas, 0.1)}, ${tokens.shadow}`,
    `0 28px 60px ${alpha(tokens.canvas, 0.11)}, ${tokens.shadow}`,
    tokens.shadowLg,
    tokens.shadowLg,
    tokens.shadowLg,
    tokens.shadowLg,
    tokens.shadowLg,
    tokens.shadowLg,
    tokens.shadowLg,
    tokens.shadowLg,
    tokens.shadowLg,
    tokens.shadowLg,
    tokens.shadowLg,
    tokens.shadowLg,
    tokens.shadowLg,
    tokens.shadowLg,
    tokens.shadowLg,
  ]
}

export const getDefaultThemeComponents = (
  mode: DesignMode,
): Theme['components'] => {
  const tokens = defaultDesignTokens[mode]

  return {
    MuiButtonBase: {
      styleOverrides: {
        root: ({ theme }) => ({
          borderRadius: 10,
          transition: theme.transitions.create(
            [
              'background-color',
              'border-color',
              'color',
              'box-shadow',
              'transform',
            ],
            { duration: 160 },
          ),
        }),
      },
    },
    MuiButton: {
      defaultProps: {
        disableElevation: true,
      },
      styleOverrides: {
        root: ({ theme }) => ({
          borderRadius: 10,
          paddingInline: 15,
          paddingBlock: 8,
          fontSize: 13,
          fontWeight: 650,
          letterSpacing: '-0.01em',
          textTransform: 'none',
          boxShadow: 'none',
          '&::before': { display: 'none' },
          '&.Mui-disabled': {
            color: theme.palette.text.disabled,
          },
        }),
        contained: ({ theme }) => ({
          color: theme.palette.primary.contrastText,
          backgroundColor: theme.palette.primary.main,
          backgroundImage: 'none',
          '&:hover': {
            backgroundColor: theme.palette.primary.dark,
            backgroundImage: 'none',
            boxShadow: `0 8px 20px ${alpha(theme.palette.primary.main, 0.2)}`,
          },
        }),
        outlined: ({ theme }) => ({
          borderColor: tokens.borderStrong,
          backgroundColor: tokens.surface,
          color: theme.palette.text.primary,
          '&:hover': {
            borderColor: alpha(theme.palette.primary.main, 0.42),
            backgroundColor: tokens.primarySoft,
          },
        }),
        text: ({ theme }) => ({
          color: theme.palette.text.secondary,
          '&:hover': {
            backgroundColor: tokens.hover,
            color: theme.palette.text.primary,
          },
        }),
      },
    },
    MuiIconButton: {
      styleOverrides: {
        root: ({ theme }) => ({
          borderRadius: 10,
          color: theme.palette.text.secondary,
          '&:hover': {
            backgroundColor: tokens.hover,
            color: theme.palette.text.primary,
          },
        }),
      },
    },
    MuiPaper: {
      styleOverrides: {
        root: {
          backgroundImage: 'none',
          backgroundColor: tokens.surface,
        },
        rounded: {
          borderRadius: 14,
        },
      },
    },
    MuiCard: {
      styleOverrides: {
        root: {
          borderRadius: 16,
          border: `1px solid ${tokens.border}`,
          backgroundColor: tokens.surface,
          backgroundImage: 'none',
          boxShadow: tokens.shadow,
        },
      },
    },
    MuiDialog: {
      styleOverrides: {
        paper: {
          borderRadius: 20,
          border: `1px solid ${tokens.border}`,
          backgroundColor: tokens.surfaceRaised,
          backgroundImage: 'none',
          boxShadow: tokens.shadowLg,
        },
      },
    },
    MuiDialogTitle: {
      styleOverrides: {
        root: ({ theme }) => ({
          padding: '22px 24px 12px',
          fontSize: 18,
          fontWeight: 720,
          letterSpacing: '-0.02em',
          color: theme.palette.text.primary,
        }),
      },
    },
    MuiDialogContent: {
      styleOverrides: {
        root: {
          padding: '12px 24px 20px',
        },
      },
    },
    MuiDialogActions: {
      styleOverrides: {
        root: {
          padding: '12px 24px 22px',
          gap: 8,
        },
      },
    },
    MuiMenu: {
      styleOverrides: {
        paper: {
          borderRadius: 14,
          border: `1px solid ${tokens.border}`,
          backgroundColor: tokens.surfaceRaised,
          backgroundImage: 'none',
          boxShadow: tokens.shadowLg,
          padding: 6,
        },
      },
    },
    MuiPopover: {
      styleOverrides: {
        paper: {
          borderRadius: 14,
          border: `1px solid ${tokens.border}`,
          backgroundColor: tokens.surfaceRaised,
          backgroundImage: 'none',
          boxShadow: tokens.shadowLg,
        },
      },
    },
    MuiMenuItem: {
      styleOverrides: {
        root: ({ theme }) => ({
          borderRadius: 9,
          margin: '2px 4px',
          padding: '8px 10px',
          fontSize: 13,
          fontWeight: 550,
          color: theme.palette.text.secondary,
          '&:hover': {
            backgroundColor: tokens.hover,
            color: theme.palette.text.primary,
          },
          '&.Mui-selected': {
            backgroundColor: tokens.primarySoft,
            color: theme.palette.primary.main,
          },
        }),
      },
    },
    MuiListItemButton: {
      styleOverrides: {
        root: ({ theme }) => ({
          borderRadius: 11,
          '&:hover': {
            backgroundColor: tokens.hover,
          },
          '&.Mui-selected': {
            backgroundColor: tokens.primarySoft,
            color: theme.palette.primary.main,
          },
        }),
      },
    },
    MuiListItemText: {
      styleOverrides: {
        primary: ({ theme }) => ({
          fontSize: 13.5,
          fontWeight: 600,
          color: theme.palette.text.primary,
        }),
        secondary: ({ theme }) => ({
          fontSize: 12,
          color: theme.palette.text.secondary,
        }),
      },
    },
    MuiOutlinedInput: {
      styleOverrides: {
        root: ({ theme }) => ({
          borderRadius: 11,
          backgroundColor: tokens.input,
          fontSize: 13,
          '&:hover .MuiOutlinedInput-notchedOutline': {
            borderColor: alpha(theme.palette.primary.main, 0.38),
          },
          '&.Mui-focused .MuiOutlinedInput-notchedOutline': {
            borderColor: theme.palette.primary.main,
            borderWidth: 1.5,
          },
          '&.Mui-focused': {
            boxShadow: tokens.focus,
          },
          '&.Mui-error': {
            boxShadow: `0 0 0 3px ${alpha(theme.palette.error.main, 0.14)}`,
          },
        }),
        notchedOutline: {
          borderColor: tokens.borderStrong,
        },
        input: {
          paddingBlock: 10,
          paddingInline: 12,
        },
      },
    },
    MuiTextField: {
      defaultProps: {
        size: 'small',
      },
    },
    MuiSelect: {
      styleOverrides: {
        root: {
          borderRadius: 11,
          fontSize: 13,
        },
        select: {
          paddingBlock: 10,
          paddingInline: 12,
        },
      },
    },
    MuiChip: {
      styleOverrides: {
        root: ({ theme }) => ({
          borderRadius: 999,
          borderColor: tokens.border,
          backgroundColor: tokens.surfaceMuted,
          color: theme.palette.text.secondary,
          fontSize: 11.5,
          fontWeight: 650,
          '&.MuiClickable:hover': {
            backgroundColor: tokens.primarySoft,
            color: theme.palette.primary.main,
          },
        }),
        filled: ({ theme }) => ({
          backgroundColor: tokens.primarySoft,
          color: theme.palette.primary.main,
        }),
        outlined: {
          backgroundColor: 'transparent',
        },
      },
    },
    MuiTabs: {
      styleOverrides: {
        root: {
          minHeight: 42,
          borderBottom: `1px solid ${tokens.border}`,
        },
        indicator: {
          height: 3,
          borderRadius: 999,
          backgroundColor: tokens.primary,
        },
      },
    },
    MuiTab: {
      styleOverrides: {
        root: ({ theme }) => ({
          minHeight: 42,
          padding: '8px 16px',
          fontSize: 13,
          fontWeight: 650,
          textTransform: 'none',
          color: theme.palette.text.secondary,
          '&.Mui-selected': {
            color: theme.palette.primary.main,
          },
        }),
      },
    },
    MuiTooltip: {
      styleOverrides: {
        tooltip: {
          borderRadius: 8,
          backgroundColor: tokens.tooltipBg,
          color: tokens.tooltipText,
          fontSize: 11.5,
          fontWeight: 550,
          padding: '6px 9px',
          boxShadow: tokens.shadow,
        },
        arrow: {
          color: tokens.tooltipBg,
        },
      },
    },
    MuiAlert: {
      styleOverrides: {
        root: ({ theme }) => ({
          borderRadius: 12,
          border: `1px solid ${tokens.border}`,
          fontSize: 13,
          '&.MuiAlert-standardSuccess': {
            backgroundColor: alpha(theme.palette.success.main, 0.1),
            color: theme.palette.text.primary,
          },
          '&.MuiAlert-standardWarning': {
            backgroundColor: alpha(theme.palette.warning.main, 0.12),
            color: theme.palette.text.primary,
          },
          '&.MuiAlert-standardError': {
            backgroundColor: alpha(theme.palette.error.main, 0.1),
            color: theme.palette.text.primary,
          },
        }),
      },
    },
    MuiTableHead: {
      styleOverrides: {
        root: {
          backgroundColor: tokens.surfaceMuted,
          '& .MuiTableCell-root': {
            fontSize: 11.5,
            fontWeight: 700,
            letterSpacing: '0.04em',
            textTransform: 'uppercase',
            color: tokens.tooltipText,
            borderBottom: `1px solid ${tokens.border}`,
          },
        },
      },
    },
    MuiTableCell: {
      styleOverrides: {
        root: ({ theme }) => ({
          fontSize: 12.5,
          color: theme.palette.text.secondary,
          borderBottom: `1px solid ${tokens.border}`,
          padding: '11px 14px',
        }),
        head: ({ theme }) => ({
          color: theme.palette.text.primary,
        }),
      },
    },
    MuiTableRow: {
      styleOverrides: {
        root: {
          '&:last-child .MuiTableCell-root': {
            borderBottom: 0,
          },
          '&:hover': {
            backgroundColor: tokens.hover,
          },
        },
      },
    },
    MuiSwitch: {
      styleOverrides: {
        root: ({ theme }) => ({
          width: 42,
          height: 24,
          padding: 0,
          '& .MuiSwitch-switchBase': {
            padding: 0,
            margin: 2,
            transitionDuration: '180ms',
            '&.Mui-checked': {
              transform: 'translateX(18px)',
              color: theme.palette.primary.contrastText,
              '& + .MuiSwitch-track': {
                backgroundColor: theme.palette.primary.main,
                opacity: 1,
                border: 0,
                boxShadow: 'none',
              },
            },
          },
          '& .MuiSwitch-thumb': {
            width: 20,
            height: 20,
            boxShadow: '0 1px 3px rgba(0, 0, 0, 0.24)',
          },
          '& .MuiSwitch-track': {
            borderRadius: 999,
            backgroundColor: `color-mix(in srgb, ${tokens.borderStrong} 72%, ${tokens.surfaceMuted})`,
            opacity: 1,
          },
        }),
      },
    },
    MuiCheckbox: {
      styleOverrides: {
        root: ({ theme }) => ({
          color: theme.palette.text.disabled,
          '&.Mui-checked': {
            color: theme.palette.primary.main,
          },
        }),
      },
    },
    MuiRadio: {
      styleOverrides: {
        root: ({ theme }) => ({
          color: theme.palette.text.disabled,
          '&.Mui-checked': {
            color: theme.palette.primary.main,
          },
        }),
      },
    },
    MuiDivider: {
      styleOverrides: {
        root: {
          borderColor: tokens.border,
        },
      },
    },
    MuiSkeleton: {
      styleOverrides: {
        root: {
          borderRadius: 10,
          backgroundColor: alpha(tokens.borderStrong, 0.42),
        },
      },
    },
    MuiLinearProgress: {
      styleOverrides: {
        root: {
          borderRadius: 999,
          backgroundColor: tokens.surfaceMuted,
        },
        bar: {
          borderRadius: 999,
          backgroundColor: tokens.primary,
        },
      },
    },
    MuiCircularProgress: {
      styleOverrides: {
        root: {
          color: tokens.primary,
        },
      },
    },
  }
}
