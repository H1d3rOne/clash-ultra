import {
  decodeAndTrim,
  parseBoolOrPresence,
  parseIpVersion,
  parsePortOrDefault,
  parseQueryStringNormalized,
  parseUrlLike,
  safeDecodeURIComponent,
  splitOnce,
  stripUriScheme,
} from './helpers'

const parseHttpUri = (line: string): IProxyHttpConfig => {
  // https:// scheme 表示 HTTP over TLS；stripUriScheme 会丢弃 scheme，
  // 所以这里先单独记住，避免解析出缺 tls 的 http 节点（连 TLS 端口会失败）
  const isHttpsScheme = /^https:\/\//i.test(line.trimStart())
  const afterScheme = stripUriScheme(
    line,
    ['http', 'https'],
    'Invalid http uri',
  )
  if (!afterScheme) {
    throw new Error('Invalid http uri')
  }
  const {
    auth: authRaw,
    host: server,
    port,
    query: addons,
    fragment: nameRaw,
  } = parseUrlLike(afterScheme, { errorMessage: 'Invalid http uri' })
  const portNum = parsePortOrDefault(port, isHttpsScheme ? 443 : 80)
  const auth = safeDecodeURIComponent(authRaw) ?? authRaw
  const decodedName = decodeAndTrim(nameRaw)

  const name = decodedName ?? `HTTP ${server}:${portNum}`
  const proxy: IProxyHttpConfig = {
    type: 'http',
    name,
    server,
    port: portNum,
    ...(isHttpsScheme ? { tls: true } : {}),
  }
  if (auth) {
    const [username, password] = splitOnce(auth, ':')
    proxy.username = username
    proxy.password = password
  }

  const params = parseQueryStringNormalized(addons)
  for (const [key, value] of Object.entries(params)) {
    switch (key) {
      case 'tls':
        proxy.tls = parseBoolOrPresence(value)
        break
      case 'fingerprint':
        proxy.fingerprint = value
        break
      case 'skip-cert-verify':
        proxy['skip-cert-verify'] = parseBoolOrPresence(value)
        break
      case 'ip-version':
        proxy['ip-version'] = parseIpVersion(value)
        break
      default:
        break
    }
  }

  return proxy
}

// 保持历史导出名（index.ts 以 http/https 两个 scheme 复用同一解析器）
export const URI_HTTP = parseHttpUri
