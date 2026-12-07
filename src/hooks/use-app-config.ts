import { useQuery, useQueryClient } from '@tanstack/react-query'
import { useCallback } from 'react'

import { getUltraConfig, patchUltraConfig } from '@/services/cmds'
import { getPreloadConfig, setPreloadConfig } from '@/services/preload'

/** 配置写入串行队列：保证「写入 -> 读回」按 patch 顺序执行，
 * 避免多个并发 patch 的读回请求互相覆盖（例如启用订阅后立即切页）。
 * 用对象持有 promise，避免在 hook 内重赋值模块级变量。 */
const patchQueue: { current: Promise<unknown> } = { current: Promise.resolve() }

const enqueuePatch = (task: () => Promise<void>): Promise<void> => {
  const next = patchQueue.current.then(task)
  patchQueue.current = next.catch(() => undefined)
  return next
}

export const useAppConfig = () => {
  const qc = useQueryClient()
  const initialAppConfig = getPreloadConfig()

  const { data: appConfig, refetch } = useQuery({
    queryKey: ['getUltraConfig'],
    queryFn: async () => {
      const config = await getUltraConfig()
      setPreloadConfig(config)
      return config
    },
    initialData: initialAppConfig ?? undefined,
    staleTime: 5000,
  })

  const mutateAppConfig = (
    updaterOrData?:
      | IVergeConfig
      | ((prev: IVergeConfig | undefined) => IVergeConfig | undefined)
      | undefined,
    _revalidate?: boolean,
  ) => {
    if (updaterOrData === undefined) {
      void refetch()
      return
    }
    if (typeof updaterOrData === 'function') {
      const prev = qc.getQueryData<IVergeConfig>(['getUltraConfig'])
      const next = updaterOrData(prev)
      qc.setQueryData(['getUltraConfig'], next)
    } else {
      qc.setQueryData(['getUltraConfig'], updaterOrData)
    }
  }

  const patchAppConfig = useCallback(
    async (value: Partial<IVergeConfig>) => {
      return enqueuePatch(async () => {
        await patchUltraConfig(value)
        // 直接读回后端最新配置写入缓存，不用 refetch()。refetch 会与
        // 其他组件挂载/并发 patch 的 refetch 竞争，旧快照可能后到并覆盖
        // 刚启用的订阅状态。readback 走串行队列，确保顺序一致。
        const config = await getUltraConfig()
        setPreloadConfig(config)
        qc.setQueryData(['getUltraConfig'], config)
      })
    },
    [qc],
  )

  return {
    appConfig,
    mutateAppConfig,
    patchAppConfig,
    // Legacy aliases retained while the rest of the UI code migrates.
    verge: appConfig,
    mutateVerge: mutateAppConfig,
    patchVerge: patchAppConfig,
  }
}

export const useVerge = useAppConfig
