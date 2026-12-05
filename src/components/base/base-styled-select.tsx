import { Select, alpha, type SelectProps, styled } from '@mui/material'

export const BaseStyledSelect = styled((props: SelectProps<string>) => {
  return (
    <Select
      size="small"
      autoComplete="new-password"
      sx={{
        width: 120,
        height: 36,
        mr: 1,
        '[role="button"]': { py: 0.8 },
      }}
      {...props}
    />
  )
})(({ theme }) => ({
  borderRadius: 11,
  backgroundColor:
    theme.palette.mode === 'light'
      ? alpha('#ffffff', 0.96)
      : alpha(theme.palette.background.paper, 0.92),
  boxShadow: 'none',
  transition: theme.transitions.create(
    ['border-color', 'background-color', 'box-shadow'],
    { duration: 160 },
  ),
  '&:hover': {
    backgroundColor:
      theme.palette.mode === 'light'
        ? '#ffffff'
        : alpha(theme.palette.background.paper, 0.98),
  },
  '&.Mui-focused': {
    boxShadow: `0 0 0 3px ${alpha(theme.palette.primary.main, 0.16)}`,
  },
  '& .MuiOutlinedInput-notchedOutline': {
    borderColor: alpha(theme.palette.text.primary, 0.14),
  },
}))
