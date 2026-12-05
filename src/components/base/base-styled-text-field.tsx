import { TextField, alpha, type TextFieldProps, styled } from '@mui/material'
import { useTranslation } from 'react-i18next'

export const BaseStyledTextField = styled((props: TextFieldProps) => {
  const { t } = useTranslation()

  return (
    <TextField
      autoComplete="new-password"
      hiddenLabel
      fullWidth
      size="small"
      variant="outlined"
      spellCheck="false"
      placeholder={t('shared.placeholders.filter')}
      sx={{ input: { py: 0.8, px: 1.2 } }}
      {...props}
    />
  )
})(({ theme }) => ({
  '& .MuiInputBase-root': {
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
  },
  '& .MuiOutlinedInput-notchedOutline': {
    borderColor: alpha(theme.palette.text.primary, 0.14),
  },
}))
