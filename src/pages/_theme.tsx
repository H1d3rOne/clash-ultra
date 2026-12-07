import getSystem from '@/utils/get-system'
const OS = getSystem()

// default theme setting
export const defaultTheme = {
  primary_color: '#2F7D68',
  secondary_color: '#6E9F8C',
  primary_text: '#22362D',
  secondary_text: '#687A70',
  info_color: '#4F8F86',
  error_color: '#C25B5B',
  warning_color: '#B9893C',
  success_color: '#2F7D68',
  background_color: '#F8FCF9',
  font_family: `-apple-system, BlinkMacSystemFont,"Microsoft YaHei UI", "Microsoft YaHei", Roboto, "Helvetica Neue", Arial, sans-serif, "Apple Color Emoji"${
    OS === 'windows' ? ', twemoji mozilla' : ''
  }`,
}

// dark mode
export const defaultDarkTheme = {
  ...defaultTheme,
  primary_color: '#7FA6F2',
  secondary_color: '#9AB8F5',
  primary_text: '#EEF3F2',
  background_color: '#0D1211',
  secondary_text: '#9AA8A4',
  info_color: '#8FB4D9',
  error_color: '#E58C82',
  warning_color: '#D8B074',
  success_color: '#83B89E',
}
