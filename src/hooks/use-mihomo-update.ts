import { useQuery } from '@tanstack/react-query'
import { useEffect } from 'react'
import { getVersion } from 'tauri-plugin-mihomo-api'

import {
  buildMihomoUpdateInfo,
  fetchLatestMihomoVersion,
  type MihomoUpdateInfo,
  resolveMihomoUpdateChannel,
} from '@/services/mihomo-update'
import { showNotice } from '@/services/notice-service'
import { queryClient } from '@/services/query-client'

import { useVerge } from './use-app-config'

const LAST_CHECK_KEY = 'last_check_mihomo_update'
const LAST_NOTICE_KEY = 'last_notified_mihomo_update'

export const getMihomoUpdateNoticeKey = (
  info: Pick<MihomoUpdateInfo, 'channel' | 'latestVersion'>,
) => `${info.channel}:${info.latestVersion}`

export const markMihomoUpdateNoticeSeen = (
  info: Pick<MihomoUpdateInfo, 'channel' | 'latestVersion'>,
) => {
  localStorage.setItem(LAST_NOTICE_KEY, getMihomoUpdateNoticeKey(info))
}

export const readLastMihomoUpdateCheckTime = (): number | null => {
  const stored = localStorage.getItem(LAST_CHECK_KEY)
  if (!stored) return null
  const ts = Number.parseInt(stored, 10)
  return Number.isNaN(ts) ? null : ts
}

const updateLastMihomoUpdateCheckTime = (timestamp?: number) => {
  const now = timestamp ?? Date.now()
  localStorage.setItem(LAST_CHECK_KEY, now.toString())
  queryClient.setQueryData([LAST_CHECK_KEY], now)
  return now
}

export const useMihomoUpdateCheck = (
  enabled: boolean = true,
  notify: boolean = true,
) => {
  const { verge } = useVerge()
  const shouldCheck =
    enabled && Boolean(verge) && verge?.auto_check_mihomo_update !== false

  const query = useQuery({
    queryKey: ['checkMihomoUpdate', verge?.clash_core ?? 'auto'],
    queryFn: async () => {
      const current = await getVersion()
      const channel = resolveMihomoUpdateChannel(verge?.clash_core, current)
      const latestVersion = await fetchLatestMihomoVersion(channel)

      updateLastMihomoUpdateCheckTime()

      return buildMihomoUpdateInfo(current, latestVersion, channel)
    },
    enabled: shouldCheck,
    retry: 1,
    staleTime: 6 * 60 * 60 * 1000,
    refetchInterval: 24 * 60 * 60 * 1000,
    refetchOnWindowFocus: false,
    refetchOnReconnect: true,
  })

  const { data: lastCheckMihomoUpdate } = useQuery({
    queryKey: [LAST_CHECK_KEY],
    queryFn: readLastMihomoUpdateCheckTime,
    refetchOnWindowFocus: false,
    refetchOnReconnect: false,
  })

  useEffect(() => {
    if (!shouldCheck || !notify || !query.data?.available) return

    const noticeKey = getMihomoUpdateNoticeKey(query.data)
    if (localStorage.getItem(LAST_NOTICE_KEY) === noticeKey) return

    markMihomoUpdateNoticeSeen(query.data)
    showNotice.info(
      'settings.feedback.notifications.clash.mihomoUpdateAvailable',
      {
        current: query.data.currentVersion,
        latest: query.data.latestVersion,
      },
      10_000,
    )
  }, [notify, query.data, shouldCheck])

  return {
    ...query,
    updateInfo: query.data,
    lastCheckMihomoUpdate: lastCheckMihomoUpdate ?? null,
  }
}
