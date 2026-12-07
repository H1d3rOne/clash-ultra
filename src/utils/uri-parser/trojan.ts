import {
  decodeAndTrim,
  getIfNotBlank,
  parseBool,
  parseBoolOrPresence,
  parsePortOrDefault,
  parseQueryStringNormalized,
  parseUrlLike,
  safeDecodeURIComponent,
  stripUriScheme,
} from './helpers'

export function URI_Trojan(line: string): IProxyTrojanConfig {
  const afterScheme = stripUriScheme(line, 'trojan', 'Invalid trojan uri')
  if (!afterScheme) {
    throw new Error('Invalid trojan uri')
  }
  const {
    auth: passwordRaw,
    host: server,
    port,
    query: addons,
    fragment: nameRaw,
  } = parseUrlLike(afterScheme, {
    requireAuth: true,
    errorMessage: 'Invalid trojan uri',
  })
  const portNum = parsePortOrDefault(port, 443)
  const password = safeDecodeURIComponent(passwordRaw) ?? passwordRaw
  const name = decodeAndTrim(nameRaw) ?? `Trojan ${server}:${portNum}`
  const proxy: IProxyTrojanConfig = {
    type: 'trojan',
    name,
    server,
    port: portNum,
    password,
  }

  const params = parseQueryStringNormalized(addons)

  const network = params.type
  if (network && ['ws', 'grpc', 'h2', 'tcp'].includes(network)) {
    proxy.network = network as NetworkType
  }

  const host = getIfNotBlank(params.host)
  const path = getIfNotBlank(params.path)

  // TLS：v2rayN 等客户端导出 trojan 分享链接时用 security=tls / tls=1 表示
  // 走 TLS（443 端口的 trojan+ws 几乎都依赖它）。此前 trojan 解析器忽略了
  // 这些参数，导致导入后生成的 yaml 缺 tls:true，内核用明文 WS 连 443，
  // 握手失败 → 测速全部 502/Error。
  const security = params.security?.toLowerCase()
  if (security && security !== 'none') {
    proxy.tls = true
  }
  if (parseBool(params.tls) === true) {
    proxy.tls = true
  }
  // Reality 参数出现时隐含 TLS
  if (params.pbk || params.sid || params['public-key'] || params['short-id']) {
    proxy.tls = true
  }

  if (params.alpn) {
    proxy.alpn = params.alpn.split(',')
  }
  if (params.sni) {
    proxy.sni = params.sni
  }
  if (Object.prototype.hasOwnProperty.call(params, 'skip-cert-verify')) {
    proxy['skip-cert-verify'] = parseBoolOrPresence(params['skip-cert-verify'])
  }
  if (
    parseBool(params.insecure) === true ||
    parseBool(params['allow-insecure']) === true
  ) {
    proxy['skip-cert-verify'] = true
  }

  // fp / client-fingerprint 是"浏览器 TLS 指纹"（chrome/firefox...），
  // 必须映射到 client-fingerprint。新版 mihomo 里 fingerprint 字段表示
  // TLS 证书指纹锁定，把 "chrome" 写进去会被当成证书指纹导致连接失败。
  const browserFingerprint = params.fp ?? params['client-fingerprint']
  if (browserFingerprint) {
    proxy['client-fingerprint'] = browserFingerprint as ClientFingerprint
  }
  // 仅当显式给出 fingerprint 参数（真正的证书 pinning）时才写该字段。
  // 值若是常见浏览器名则同样视为指纹参数，走 client-fingerprint。
  const explicitFingerprint = params.fingerprint
  if (explicitFingerprint) {
    const browserNames = [
      'chrome',
      'firefox',
      'safari',
      'edge',
      'ios',
      'android',
      'random',
      'none',
      'qlv',
      'qq',
      'dw',
      'firefox-recent',
    ]
    if (browserNames.includes(explicitFingerprint.toLowerCase())) {
      proxy['client-fingerprint'] = explicitFingerprint as ClientFingerprint
    } else {
      proxy.fingerprint = explicitFingerprint
    }
  }

  if (params.encryption) {
    const encryption = params.encryption.split(';')
    if (encryption.length === 3) {
      proxy['ss-opts'] = {
        enabled: true,
        method: encryption[1],
        password: encryption[2],
      }
    }
  }

  if (proxy.network === 'ws') {
    const wsOpts: WsOptions = {}
    if (host) wsOpts.headers = { Host: host }
    if (path) wsOpts.path = path
    if (Object.keys(wsOpts).length > 0) {
      proxy['ws-opts'] = wsOpts
    }
  } else if (proxy.network === 'grpc') {
    const serviceName = getIfNotBlank(path)
    if (serviceName) {
      proxy['grpc-opts'] = { 'grpc-service-name': serviceName }
    }
  }

  return proxy
}
