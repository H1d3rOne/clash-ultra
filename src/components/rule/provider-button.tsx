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
import { useState } from 'react'
import { useTranslation } from 'react-i18next'
import { getRuleProviders, updateRuleProvider } from 'tauri-plugin-mihomo-api'
import type { RuleProvider } from 'tauri-plugin-mihomo-api'

import { useAppRefreshers, useRulesData } from '@/providers/app-data-context'
import { enhanceProfiles } from '@/services/cmds'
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

const getBuiltinRuleProviderNames = (
  providers: Record<string, unknown>,
  providerName?: string,
) => {
  const names = Object.keys(providers || {})
  const targetNames = providerName
    ? [providerName]
    : BUILTIN_RULE_PROVIDER_NAMES
  const builtinNames = targetNames.flatMap((name) =>
    names.filter((provider) => isBuiltinRuleProviderName(provider, name)),
  )

  return [...new Set(builtinNames)]
}

const getRuleProviderRecord = (value: unknown): Record<string, unknown> => {
  if (!value || typeof value !== 'object' || Array.isArray(value)) return {}

  const providers = (value as { providers?: unknown }).providers
  if (!providers || typeof providers !== 'object' || Array.isArray(providers)) {
    return {}
  }

  return providers as Record<string, unknown>
}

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

  // 检查是否有提供者
  const hasProviders = Object.keys(ruleProviders || {}).length > 0
  const isUpdatingBuiltin = Boolean(updating[BUILTIN_UPDATE_KEY])
  const otherRuleProviders = Object.entries(ruleProviders || {}).filter(
    ([name]) => !isBuiltinRuleProvider(name),
  )

  const loadBuiltinProviderNames = async (providerName?: string) => {
    let builtinProviders = getBuiltinRuleProviderNames(
      ruleProviders || {},
      providerName,
    )

    if (builtinProviders.length > 0) return builtinProviders

    const applied = await enhanceProfiles().catch((error) => {
      showNotice.error('重新应用运行配置失败，无法加载内置规则集', error)
      return false
    })

    if (!applied) {
      showNotice.info(
        '已尝试重新应用运行配置，但校验未通过。请先在“默认规则模板”选择通用推荐模板或内置规则集模板并保存应用。',
      )
      return []
    }

    await Promise.all([refreshRules(), refreshRuleProviders()])

    const latestProviders = await getRuleProviders().catch(() => null)
    builtinProviders = getBuiltinRuleProviderNames(
      getRuleProviderRecord(latestProviders),
      providerName,
    )

    return builtinProviders
  }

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
      // 获取所有provider的名称
      const allProviders = Object.keys(ruleProviders || {})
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

  // 明确更新内置 Loyalsoldier 规则集；如果运行配置尚未加载 provider，先重新应用配置。
  const updateBuiltinProviders = useLockFn(async () => {
    let builtinProviders: string[] = []

    try {
      setUpdating((prev) => ({ ...prev, [BUILTIN_UPDATE_KEY]: true }))

      builtinProviders = getBuiltinRuleProviderNames(ruleProviders || {})

      if (builtinProviders.length === 0) {
        const applied = await enhanceProfiles().catch((error) => {
          showNotice.error('重新应用运行配置失败，无法加载内置规则集', error)
          return false
        })

        if (!applied) {
          showNotice.info(
            '已尝试重新应用运行配置，但校验未通过。请先在“默认规则模板”选择通用推荐模板或内置规则集模板并保存应用。',
          )
          return
        }

        await Promise.all([refreshRules(), refreshRuleProviders()])

        const latestProviders = await getRuleProviders().catch(() => null)
        builtinProviders = getBuiltinRuleProviderNames(
          getRuleProviderRecord(latestProviders),
        )
      }

      if (builtinProviders.length === 0) {
        showNotice.info(
          '当前运行配置中没有 Reject / Direct / Proxy 内置规则集。请先在“默认规则模板”选择通用推荐模板或内置规则集模板并保存应用。',
        )
        return
      }

      setUpdating((prev) => ({
        ...prev,
        ...Object.fromEntries(builtinProviders.map((name) => [name, true])),
      }))

      const failed: string[] = []
      for (const name of builtinProviders) {
        try {
          await updateRuleProvider(name)
        } catch (error) {
          console.error(`更新内置规则集 ${name} 失败`, error)
          failed.push(`${name}: ${String(error)}`)
        } finally {
          setUpdating((prev) => ({ ...prev, [name]: false }))
        }
      }

      await Promise.all([refreshRules(), refreshRuleProviders()])

      if (failed.length > 0) {
        showNotice.error(`内置规则集部分更新失败：${failed.join('；')}`)
      } else {
        showNotice.success('内置规则集已更新')
      }
    } catch (err) {
      showNotice.error('更新内置规则集失败', err)
    } finally {
      setUpdating((prev) => {
        const next = { ...prev }
        delete next[BUILTIN_UPDATE_KEY]
        for (const name of builtinProviders) {
          delete next[name]
        }
        return next
      })
    }
  })

  // 更新单个内置规则集；如果当前运行配置尚未加载该 provider，先重新应用配置。
  const updateBuiltinProvider = useLockFn(async (providerName: string) => {
    const rowUpdateKey = getBuiltinUpdateKey(providerName)
    let builtinProviders: string[] = []

    try {
      setUpdating((prev) => ({ ...prev, [rowUpdateKey]: true }))

      builtinProviders = await loadBuiltinProviderNames(providerName)

      if (builtinProviders.length === 0) {
        showNotice.info(
          `当前运行配置中没有 ${providerName} 内置规则集。请先在“默认规则模板”选择通用推荐模板或内置规则集模板并保存应用。`,
        )
        return
      }

      setUpdating((prev) => ({
        ...prev,
        ...Object.fromEntries(builtinProviders.map((name) => [name, true])),
      }))

      const failed: string[] = []
      for (const name of builtinProviders) {
        try {
          await updateRuleProvider(name)
        } catch (error) {
          console.error(`更新内置规则集 ${name} 失败`, error)
          failed.push(`${name}: ${String(error)}`)
        } finally {
          setUpdating((prev) => ({ ...prev, [name]: false }))
        }
      }

      await Promise.all([refreshRules(), refreshRuleProviders()])

      if (failed.length > 0) {
        showNotice.error(`${providerName} 规则集更新失败：${failed.join('；')}`)
      } else {
        showNotice.success(`${providerName} 规则集已更新`)
      }
    } catch (err) {
      showNotice.error(`${providerName} 规则集更新失败`, err)
    } finally {
      setUpdating((prev) => {
        const next = { ...prev }
        delete next[rowUpdateKey]
        for (const name of builtinProviders) {
          delete next[name]
        }
        return next
      })
    }
  })

  const handleClose = () => {
    setOpen(false)
  }

  return (
    <>
      <Button
        variant="outlined"
        size="small"
        startIcon={<StorageOutlined />}
        onClick={() => setOpen(true)}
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
              {hasProviders && (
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
                  const providerNames = getBuiltinRuleProviderNames(
                    ruleProviders || {},
                    item.name,
                  )
                  const providers = providerNames
                    .map((name) => ruleProviders?.[name])
                    .filter(Boolean) as RuleProvider[]
                  const primaryProvider = providers[0]
                  const ruleCount = providers.reduce(
                    (sum, provider) => sum + (provider.ruleCount || 0),
                    0,
                  )
                  const time = primaryProvider
                    ? dayjs(primaryProvider.updatedAt)
                    : null
                  const isUpdating =
                    Boolean(updating[getBuiltinUpdateKey(item.name)]) ||
                    providerNames.some((name) => updating[name])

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
                              {primaryProvider ? (
                                <TypeBox component="span">{ruleCount}</TypeBox>
                              ) : (
                                <TypeBox component="span">未加载</TypeBox>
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
                          <Box sx={{ display: 'flex' }}>
                            {primaryProvider ? (
                              <>
                                <TypeBox component="span">
                                  {primaryProvider.vehicleType}
                                </TypeBox>
                                <TypeBox component="span">
                                  {primaryProvider.behavior}
                                </TypeBox>
                                {providerNames.map((name) => (
                                  <TypeBox component="span" key={name}>
                                    {name}
                                  </TypeBox>
                                ))}
                              </>
                            ) : (
                              <Typography
                                variant="caption"
                                color="text.secondary"
                              >
                                当前运行配置尚未加载该规则集，点击右侧按钮会先尝试加载再更新。
                              </Typography>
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
                          disabled={isUpdating || isUpdatingBuiltin}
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
                当前运行配置还没有加载规则集合。可点击上方内置规则集右侧的更新按钮，先重新应用运行配置，再更新对应规则集。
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
                当前运行配置只加载了上方内置规则集。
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
