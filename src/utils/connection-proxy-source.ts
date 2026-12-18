/// 根据连接的入站信息，解析它来自哪种代理模式及其端口。
///
/// - 端口代理：连接 inboundName / inboundPort 命中某个已启用的端口代理，显示该端口代理名字。
/// - 虚拟网卡代理：TUN 模式开启且入站不是主 mixed 端口，显示「虚拟网卡代理」。
/// - 全局代理：其余走主 mixed 端口的流量（系统代理 / 主入口）。
///
/// 端口显示：端口代理用其配置端口；全局代理用主 mixed 端口；虚拟网卡无 TCP 端口，返回空串。

export interface ProxySourcePortProxy {
  name?: string
  port?: number
  enabled?: boolean
}

export interface ProxySourceVerge {
  mixed_port?: number
  verge_mixed_port?: number
  enable_tun_mode?: boolean
  enable_system_proxy?: boolean
  port_proxies?: ProxySourcePortProxy[]
}

export interface ProxySource {
  /** 代理模式：端口代理名字 / 虚拟网卡代理 / 全局代理 */
  proxy: string
  /** 代理端口 */
  proxyPort: string
}

const TUN_NAME_TOKENS = ['tun', 'mihomo', 'utun', 'warp']

const normalizeName = (value?: string) => (value ?? '').trim().toLowerCase()

export const resolveConnectionProxySource = (
  metadata: { inboundName?: string; inboundPort?: string } | undefined,
  verge: ProxySourceVerge | undefined,
  proxyLabels: {
    global: string
    tun: string
  },
): ProxySource => {
  const inboundPortRaw = metadata?.inboundPort ?? ''
  const inboundPort = Number.parseInt(inboundPortRaw, 10)
  const inboundName = normalizeName(metadata?.inboundName)
  const portProxies = verge?.port_proxies ?? []

  // 1) 端口代理：名字或端口命中
  const matched =
    portProxies.find(
      (item) =>
        item.enabled !== false &&
        Number.isFinite(item.port) &&
        Number.parseInt(inboundPortRaw, 10) === item.port,
    ) ??
    portProxies.find(
      (item) =>
        item.enabled !== false &&
        Boolean(item.name) &&
        inboundName === normalizeName(item.name),
    )

  if (matched) {
    return {
      proxy: matched.name?.trim() || String(matched.port ?? ''),
      proxyPort: Number.isFinite(matched.port)
        ? String(matched.port)
        : inboundPortRaw,
    }
  }

  const mixedPort = verge?.mixed_port ?? verge?.verge_mixed_port

  // 2) 虚拟网卡代理：TUN 开启且入站名带 tun 特征（且不是明确的主 mixed 端口）
  const isTunName = TUN_NAME_TOKENS.some((token) => inboundName.includes(token))
  const isMixedPort = Number.isFinite(mixedPort) && inboundPort === mixedPort
  if (verge?.enable_tun_mode && isTunName && !isMixedPort) {
    return { proxy: proxyLabels.tun, proxyPort: '' }
  }

  // 3) 全局代理（系统代理 / 主 mixed 端口）
  return {
    proxy: proxyLabels.global,
    proxyPort:
      inboundPortRaw || (Number.isFinite(mixedPort) ? String(mixedPort) : ''),
  }
}
