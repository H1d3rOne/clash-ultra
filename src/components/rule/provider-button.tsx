import {
  CloudSyncRounded,
  RefreshRounded,
  StorageOutlined,
} from '@mui/icons-material'
import {
  Alert,
  Box,
  Button,
  Dialog,
  DialogActions,
  DialogContent,
  DialogTitle,
  Divider,
  IconButton,
  List,
  ListItem,
  ListItemText,
  Typography,
  alpha,
  styled,
} from '@mui/material'
import { useLockFn } from 'ahooks'
import dayjs from 'dayjs'
import { useEffect, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { updateRuleProvider } from 'tauri-plugin-mihomo-api'

import { useAppRefreshers, useRulesData } from '@/providers/app-data-context'
import {
  getBuiltinRuleSets,
  updateBuiltinRuleSets,
  type BuiltinRuleSetStatus,
} from '@/services/cmds'
import { showNotice } from '@/services/notice-service'

const BUILTIN_RULE_PROVIDER_ITEMS = [
  {
    name: 'Reject',
    target: '全球拦截',
    file: 'reject.yaml',
  },
  {
    name: 'Direct',
    target: '全球直连',
    file: 'direct.yaml',
  },
  {
    name: 'Proxy',
    target: '节点选择',
    file: 'proxy.yaml',
  },
] as const
const BUILTIN_RULE_PROVIDER_NAMES = BUILTIN_RULE_PROVIDER_ITEMS.map(
  (item) => item.name,
)
const BUILTIN_UPDATE_KEY = '__builtin_ruleset__'

const isBuiltinRuleProviderName = (name: string, providerName: string) =>
  name === providerName || name.endsWith(` - ${providerName}`)

const getBuiltinUpdateKey = (providerName: string) =>
  `${BUILTIN_UPDATE_KEY}:${providerName}`

const isBuiltinRuleProvider = (name: string) =>
  BUILTIN_RULE_PROVIDER_NAMES.some((providerName) =>
    isBuiltinRuleProviderName(name, providerName),
  )

// 辅助组件 - 类型框
const TypeBox = styled(Box)<{ component?: React.ElementType }>(({ theme }) => ({
  display: 'inline-block',
  border: '1px solid #ccc',
  borderColor: alpha(theme.palette.secondary.main, 0.5),
  color: alpha(theme.palette.secondary.main, 0.8),
  borderRadius: 4,
  fontSize: 10,
  marginRight: '4px',
  padding: '0 2px',
  lineHeight: 1.25,
}))

export const ProviderButton = () => {
  const { t } = useTranslation()
  const [open, setOpen] = useState(false)
  const { ruleProviders } = useRulesData()
  const { refreshRules, refreshRuleProviders } = useAppRefreshers()
  const [updating, setUpdating] = useState<Record<string, boolean>>({})
  const [builtinRuleSets, setBuiltinRuleSets] = useState<
    BuiltinRuleSetStatus[]
  >([])
  const [isLoadingBuiltinRuleSets, setIsLoadingBuiltinRuleSets] =
    useState(false)

  // 检查是否有提供者
  const hasProviders = Object.keys(ruleProviders || {}).length > 0
  const isUpdatingBuiltin = Boolean(updating[BUILTIN_UPDATE_KEY])
  const otherRuleProviders = Object.entries(ruleProviders || {}).filter(
    ([name]) => !isBuiltinRuleProvider(name),
  )

  useEffect(() => {
    if (!open) return

    let cancelled = false

    getBuiltinRuleSets()
      .then((items) => {
        if (!cancelled) setBuiltinRuleSets(items)
      })
      .catch((error) => {
        if (!cancelled) showNotice.error('读取本地内置规则集失败', error)
      })
      .finally(() => {
        if (!cancelled) setIsLoadingBuiltinRuleSets(false)
      })

    return () => {
      cancelled = true
    }
  }, [open])

  // 更新单个规则提供者
  const updateProvider = useLockFn(async (name: string) => {
    try {
      // 设置更新状态
      setUpdating((prev) => ({ ...prev, [name]: true }))

      await updateRuleProvider(name)

      // 刷新数据
      await refreshRules()
      await refreshRuleProviders()

      showNotice.success(
        'rules.feedback.notifications.provider.updateSuccess',
        {
          name,
        },
      )
    } catch (err) {
      showNotice.error('rules.feedback.notifications.provider.updateFailed', {
        name,
        message: String(err),
      })
    } finally {
      // 清除更新状态
      setUpdating((prev) => ({ ...prev, [name]: false }))
    }
  })

  // 更新所有规则提供者
  const updateAllProviders = useLockFn(async () => {
    try {
      // 获取所有非内置 provider 的名称；内置规则集走本地缓存更新入口。
      const allProviders = otherRuleProviders.map(([name]) => name)
      if (allProviders.length === 0) {
        showNotice.info('rules.feedback.notifications.provider.none')
        return
      }

      // 设置所有provider为更新中状态
      const newUpdating = allProviders.reduce(
        (acc, key) => {
          acc[key] = true
          return acc
        },
        {} as Record<string, boolean>,
      )
      setUpdating(newUpdating)

      // 改为串行逐个更新所有provider
      for (const name of allProviders) {
        try {
          await updateRuleProvider(name)
          // 每个更新完成后更新状态
          setUpdating((prev) => ({ ...prev, [name]: false }))
        } catch (err) {
          console.error(`更新 ${name} 失败`, err)
          // 继续执行下一个，不中断整体流程
        }
      }

      // 刷新数据
      await refreshRules()
      await refreshRuleProviders()

      showNotice.success('rules.feedback.notifications.provider.allUpdated')
    } catch (err) {
      showNotice.error('rules.feedback.notifications.provider.genericError', {
        message: String(err),
      })
    } finally {
      // 清除所有更新状态
      setUpdating({})
    }
  })

  // 明确更新内置 Loyalsoldier 规则集：直接下载并写入本地缓存，不依赖当前运行配置是否已加载 provider。
  const updateBuiltinProviders = useLockFn(async () => {
    try {
      setUpdating((prev) => ({ ...prev, [BUILTIN_UPDATE_KEY]: true }))

      const items = await updateBuiltinRuleSets()
      setBuiltinRuleSets(items)
      await Promise.all([refreshRules(), refreshRuleProviders()]).catch(
        () => {},
      )

      showNotice.success('内置规则集已更新到本地缓存')
    } catch (err) {
      showNotice.error('更新内置规则集失败', err)
    } finally {
      setUpdating((prev) => {
        const next = { ...prev }
        delete next[BUILTIN_UPDATE_KEY]
        return next
      })
    }
  })

  // 更新单个内置规则集：直接下载并写入本地缓存，不依赖当前运行配置是否已加载 provider。
  const updateBuiltinProvider = useLockFn(async (providerName: string) => {
    const rowUpdateKey = getBuiltinUpdateKey(providerName)

    try {
      setUpdating((prev) => ({ ...prev, [rowUpdateKey]: true }))

      const items = await updateBuiltinRuleSets([providerName])
      setBuiltinRuleSets(items)
      await Promise.all([refreshRules(), refreshRuleProviders()]).catch(
        () => {},
      )

      showNotice.success(`${providerName} 本地规则集已更新`)
    } catch (err) {
      showNotice.error(`${providerName} 本地规则集更新失败`, err)
    } finally {
      setUpdating((prev) => {
        const next = { ...prev }
        delete next[rowUpdateKey]
        return next
      })
    }
  })

  const handleOpen = () => {
    setIsLoadingBuiltinRuleSets(true)
    setOpen(true)
  }

  const handleClose = () => {
    setOpen(false)
    setIsLoadingBuiltinRuleSets(false)
  }

  return (
    <>
      <Button
        variant="outlined"
        size="small"
        startIcon={<StorageOutlined />}
        onClick={handleOpen}
      >
        {t('rules.page.provider.trigger')}
      </Button>

      <Dialog open={open} onClose={handleClose} maxWidth="sm" fullWidth>
        <DialogTitle>
          <Box
            sx={{
              display: 'flex',
              justifyContent: 'space-between',
              alignItems: 'center',
            }}
          >
            <Typography variant="h6">
              {t('rules.page.provider.dialogTitle')}
            </Typography>
            <Box sx={{ display: 'flex', gap: 1, flexWrap: 'wrap' }}>
              <Button
                variant="outlined"
                size="small"
                startIcon={<CloudSyncRounded />}
                onClick={updateBuiltinProviders}
                disabled={isUpdatingBuiltin}
              >
                {isUpdatingBuiltin ? '更新中...' : '更新内置规则集'}
              </Button>
              {otherRuleProviders.length > 0 && (
                <Button
                  variant="contained"
                  size="small"
                  onClick={updateAllProviders}
                >
                  {t('rules.page.provider.actions.updateAll')}
                </Button>
              )}
            </Box>
          </Box>
        </DialogTitle>

        <DialogContent>
          <Box sx={{ display: 'flex', flexDirection: 'column', gap: 2 }}>
            <Box>
              <Typography variant="subtitle2" sx={{ mb: 1 }}>
                内置规则集
              </Typography>
              <List sx={{ py: 0 }}>
                {BUILTIN_RULE_PROVIDER_ITEMS.map((item) => {
                  const status = builtinRuleSets.find(
                    (ruleSet) => ruleSet.name === item.name,
                  )
                  const time = status?.updatedAt
                    ? dayjs(status.updatedAt)
                    : null
                  const isUpdating =
                    Boolean(updating[getBuiltinUpdateKey(item.name)]) ||
                    isUpdatingBuiltin

                  return (
                    <ListItem
                      key={item.name}
                      sx={[
                        {
                          p: 0,
                          mb: '8px',
                          borderRadius: 2,
                          overflow: 'hidden',
                          transition: 'all 0.2s',
                        },
                        ({ palette: { mode, primary } }) => {
                          const bgcolor =
                            mode === 'light' ? '#ffffff' : '#24252f'
                          const hoverColor =
                            mode === 'light'
                              ? alpha(primary.main, 0.1)
                              : alpha(primary.main, 0.2)

                          return {
                            backgroundColor: bgcolor,
                            '&:hover': {
                              backgroundColor: hoverColor,
                              borderColor: alpha(primary.main, 0.3),
                            },
                          }
                        },
                      ]}
                    >
                      <ListItemText
                        sx={{ px: 2, py: 1 }}
                        primary={
                          <Box
                            sx={{
                              display: 'flex',
                              justifyContent: 'space-between',
                              alignItems: 'center',
                              gap: 1,
                            }}
                          >
                            <Typography
                              variant="subtitle1"
                              component="div"
                              noWrap
                              title={item.name}
                              sx={{ display: 'flex', alignItems: 'center' }}
                            >
                              <span style={{ marginRight: '8px' }}>
                                {item.name}
                              </span>
                              <TypeBox component="span">{item.target}</TypeBox>
                              <TypeBox component="span">{item.file}</TypeBox>
                              {isLoadingBuiltinRuleSets ? (
                                <TypeBox component="span">读取中</TypeBox>
                              ) : status?.exists ? (
                                <TypeBox component="span">
                                  {status.ruleCount}
                                </TypeBox>
                              ) : (
                                <TypeBox component="span">未下载</TypeBox>
                              )}
                            </Typography>

                            {time && (
                              <Typography
                                variant="body2"
                                color="text.secondary"
                                noWrap
                              >
                                <small>{t('shared.labels.updateAt')}: </small>
                                {time.fromNow()}
                              </Typography>
                            )}
                          </Box>
                        }
                        secondary={
                          <Box
                            sx={{
                              display: 'flex',
                              alignItems: 'center',
                              gap: 0.5,
                              minWidth: 0,
                            }}
                          >
                            <TypeBox component="span">本地缓存</TypeBox>
                            {status?.error ? (
                              <Typography
                                variant="caption"
                                color="error"
                                noWrap
                                title={status.error}
                              >
                                {status.error}
                              </Typography>
                            ) : (
                              <>
                                <TypeBox component="span">
                                  {status?.exists ? '已保存' : '等待下载'}
                                </TypeBox>
                                <Typography
                                  variant="caption"
                                  color="text.secondary"
                                  noWrap
                                  title={status?.path || status?.url || ''}
                                  sx={{ minWidth: 0 }}
                                >
                                  {status?.path || status?.url || ''}
                                </Typography>
                              </>
                            )}
                          </Box>
                        }
                      />
                      <Divider orientation="vertical" flexItem />
                      <Box
                        sx={{
                          width: 40,
                          display: 'flex',
                          justifyContent: 'center',
                          alignItems: 'center',
                        }}
                      >
                        <IconButton
                          size="small"
                          color="primary"
                          onClick={() => updateBuiltinProvider(item.name)}
                          disabled={isUpdating}
                          aria-label={`${item.name} ${t(
                            'rules.page.provider.actions.update',
                          )}`}
                          sx={{
                            animation: isUpdating
                              ? 'spin 1s linear infinite'
                              : 'none',
                            '@keyframes spin': {
                              '0%': { transform: 'rotate(0deg)' },
                              '100%': { transform: 'rotate(360deg)' },
                            },
                          }}
                          title={`${item.name} ${t(
                            'rules.page.provider.actions.update',
                          )}`}
                        >
                          <RefreshRounded />
                        </IconButton>
                      </Box>
                    </ListItem>
                  )
                })}
              </List>
            </Box>

            {!hasProviders && (
              <Alert severity="info" sx={{ width: '100%' }}>
                下方内置规则集更新的是本地缓存文件，不依赖当前运行配置；运行配置加载这些
                provider 后会使用该缓存。
              </Alert>
            )}

            {otherRuleProviders.length > 0 && (
              <Box>
                <Typography variant="subtitle2" sx={{ mb: 1 }}>
                  其他规则集合
                </Typography>
                <List sx={{ py: 0 }}>
                  {otherRuleProviders
                    .sort(([a], [b]) => a.localeCompare(b))
                    .map(([key, item]) => {
                      const provider = item
                      const time = dayjs(provider.updatedAt)
                      const isUpdating = updating[key]

                      return (
                        <ListItem
                          key={key}
                          sx={[
                            {
                              p: 0,
                              mb: '8px',
                              borderRadius: 2,
                              overflow: 'hidden',
                              transition: 'all 0.2s',
                            },
                            ({ palette: { mode, primary } }) => {
                              const bgcolor =
                                mode === 'light' ? '#ffffff' : '#24252f'
                              const hoverColor =
                                mode === 'light'
                                  ? alpha(primary.main, 0.1)
                                  : alpha(primary.main, 0.2)

                              return {
                                backgroundColor: bgcolor,
                                '&:hover': {
                                  backgroundColor: hoverColor,
                                  borderColor: alpha(primary.main, 0.3),
                                },
                              }
                            },
                          ]}
                        >
                          <ListItemText
                            sx={{ px: 2, py: 1 }}
                            primary={
                              <Box
                                sx={{
                                  display: 'flex',
                                  justifyContent: 'space-between',
                                  alignItems: 'center',
                                }}
                              >
                                <Typography
                                  variant="subtitle1"
                                  component="div"
                                  noWrap
                                  title={key}
                                  sx={{
                                    display: 'flex',
                                    alignItems: 'center',
                                  }}
                                >
                                  <span style={{ marginRight: '8px' }}>
                                    {key}
                                  </span>
                                  <TypeBox component="span">
                                    {provider.ruleCount}
                                  </TypeBox>
                                </Typography>

                                <Typography
                                  variant="body2"
                                  color="text.secondary"
                                  noWrap
                                >
                                  <small>{t('shared.labels.updateAt')}: </small>
                                  {time.fromNow()}
                                </Typography>
                              </Box>
                            }
                            secondary={
                              <Box sx={{ display: 'flex' }}>
                                <TypeBox component="span">
                                  {provider.vehicleType}
                                </TypeBox>
                                <TypeBox component="span">
                                  {provider.behavior}
                                </TypeBox>
                              </Box>
                            }
                          />
                          <Divider orientation="vertical" flexItem />
                          <Box
                            sx={{
                              width: 40,
                              display: 'flex',
                              justifyContent: 'center',
                              alignItems: 'center',
                            }}
                          >
                            <IconButton
                              size="small"
                              color="primary"
                              onClick={() => updateProvider(key)}
                              disabled={isUpdating}
                              aria-label={t(
                                'rules.page.provider.actions.update',
                              )}
                              sx={{
                                animation: isUpdating
                                  ? 'spin 1s linear infinite'
                                  : 'none',
                                '@keyframes spin': {
                                  '0%': { transform: 'rotate(0deg)' },
                                  '100%': { transform: 'rotate(360deg)' },
                                },
                              }}
                              title={t('rules.page.provider.actions.update')}
                            >
                              <RefreshRounded />
                            </IconButton>
                          </Box>
                        </ListItem>
                      )
                    })}
                </List>
              </Box>
            )}

            {hasProviders && otherRuleProviders.length === 0 && (
              <Alert severity="info" sx={{ width: '100%' }}>
                没有其他可通过 Mihomo API
                更新的规则集合；内置规则集请使用上方本地缓存更新。
              </Alert>
            )}
          </Box>
        </DialogContent>

        <DialogActions>
          <Button onClick={handleClose} variant="outlined">
            {t('shared.actions.close')}
          </Button>
        </DialogActions>
      </Dialog>
    </>
  )
}
