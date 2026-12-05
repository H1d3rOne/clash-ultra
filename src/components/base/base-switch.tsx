import { alpha } from '@mui/material'
import { styled } from '@mui/material/styles'
import { default as MuiSwitch, type SwitchProps } from '@mui/material/Switch'

export const Switch = styled((props: SwitchProps) => (
  <MuiSwitch
    focusVisibleClassName=".Mui-focusVisible"
    disableRipple
    {...props}
  />
))(({ theme }) => ({
  width: 42,
  height: 24,
  padding: 0,
  marginRight: 1,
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
      '&.Mui-disabled + .MuiSwitch-track': {
        opacity: 0.5,
      },
    },
    '&.Mui-focusVisible .MuiSwitch-thumb': {
      boxShadow: `0 0 0 4px ${alpha(theme.palette.primary.main, 0.16)}`,
    },
    '&.Mui-disabled .MuiSwitch-thumb': {
      color:
        theme.palette.mode === 'light'
          ? theme.palette.grey[100]
          : theme.palette.grey[600],
    },
    '&.Mui-disabled + .MuiSwitch-track': {
      opacity: theme.palette.mode === 'light' ? 0.7 : 0.3,
    },
  },
  '& .MuiSwitch-thumb': {
    boxSizing: 'border-box',
    width: 20,
    height: 20,
    boxShadow: '0 1px 3px rgba(0, 0, 0, 0.24)',
  },
  '& .MuiSwitch-track': {
    borderRadius: 999,
    backgroundColor: alpha(theme.palette.text.secondary, 0.28),
    opacity: 1,
    transition: theme.transitions.create(['background-color'], {
      duration: 180,
    }),
  },
}))
