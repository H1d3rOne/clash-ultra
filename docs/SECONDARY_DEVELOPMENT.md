# 二次开发变更整理

本文档用于整理 Clash Ultra 当前二次开发改动，方便后续继续开发、排查问题和交接。

## 1. 菜单与页面结构

### 左侧菜单

- 新增 `代理` 菜单页，路由为 `/ports`，用于承载新的代理模式管理。
- 原 `代理` 菜单显示名改为 `节点`，仍用于展示节点组和节点列表。
- `节点` 与 `订阅` 菜单位置已调整。
- `测试` 页面保留原解锁/可用性测试能力，并扩展为可选运行入口测试。

相关文件：

- `src/pages/_routers.tsx`
- `src/pages/_layout/hooks/use-nav-menu-order.ts`
- `src/locales/*/layout.json`
- `src/pages/ports.tsx`

## 2. 代理模式重构

### 三种代理模式

新的 `代理` 页中统一展示三种模式：

1. `系统代理`
   - 迁移原项目系统代理入口能力。
   - 使用原来的系统代理端口配置和开关逻辑。

2. `端口代理`
   - 新增能力。
   - 支持创建多个独立端口入口。
   - 每个端口代理可以单独开启/关闭。
   - 支持总开关批量开启/关闭已配置的端口代理。

3. `虚拟网卡代理`
   - 对应首页原 `虚拟网卡模式 / TUN`。
   - 使用原项目 TUN 开关逻辑。

### 互斥关系

- `系统代理`、`端口代理`、`虚拟网卡代理` 三者实际运行时互斥。
- 开启端口代理时，会关闭系统代理和 TUN。
- 开启系统代理或 TUN 时，会关闭端口代理。
- 页签切换只代表正在查看，不直接切换运行模式；只有开关动作才改变实际代理模式。

相关文件：

- `src/pages/ports.tsx`
- `src/components/home/proxy-tun-card.tsx`
- `src-tauri/src/config/app_config.rs`
- `src-tauri/src/feat/config.rs`

## 3. 端口代理功能

### 基本配置

每个端口代理支持：

- 名称
- 类型：`mixed` / `http` / `socks`
- 监听地址
- 端口
- UDP 开关（HTTP 类型除外）
- 路由策略：`规则` / `全局` / `直连`
- 绑定订阅
- 开启/关闭状态
- 独立链式代理配置
- 独立代理组选择状态

端口代理配置保存在 应用配置中：

```yaml
port_proxies:
  - id: ...
    name: ...
    type: mixed
    listen: 127.0.0.1
    port: 10001
    routeMode: rule
    enabled: true
    subscriptionUid: ...
    subscriptionName: ...
    nodeGroup: ...
    proxy: ...
    chain:
      enabled: false
      nodes: []
    selected:
      - name: 订阅名(端口代理名称) - 节点选择
        now: 订阅名 - 美国01
```

对应类型：

- `IVergePortProxy`
- `IVergePortProxyChain`

相关文件：

- `src-tauri/src/config/app_config.rs`
- `src/pages/ports.tsx`
- `src/types/global.d.ts`

### UI 行为

- 点击 `添加` 弹出新建端口代理对话框。
- 添加后立即保存，不再需要额外点击保存按钮。
- 每个端口代理以卡片/下拉栏展示。
- 卡片展示：名称、端口、类型、订阅、最近命中的节点组和节点、链式代理状态。
- 每个端口代理卡片内提供 `规则 / 全局 / 直连` 切换；该切换只影响当前端口。
- 新建/编辑端口代理对话框也可以设置默认路由策略。
- 展开卡片后展示节点组与节点，样式尽量与 `节点` 页面保持一致。
- 选中端口代理卡片后，再点击 `链式代理`，配置的是当前选中的端口代理链路。
- 端口代理已连接链式代理时，链式代理优先接管该端口流量，卡片内 `规则 / 全局 / 直连` 切换禁用，断开链式代理后恢复。

### 运行时生成

启用端口代理后，运行配置会生成 Mihomo `listeners`：

```yaml
listeners:
  - name: 示例端口代理
    type: mixed
    listen: 127.0.0.1
    port: 10001
    rule: port-proxy-xxx
```

核心逻辑：

- 没有开启链式代理时，根据端口自己的 `routeMode` 生成 listener：
  - `rule`：listener 使用 `rule` 指向端口专属 `sub-rules`，按订阅 rules / sub-rules 分流。
  - `global`：listener 使用 `proxy` 指向该端口绑定订阅的目标代理组/节点，该端口全部流量走代理，不再经过 rules。
  - `direct`：listener 使用 `proxy: DIRECT`，只让当前端口直连，不切换 Mihomo 顶层直连模式。
- 开启端口级链式代理：listener 使用 `proxy` 直接指向链式出口节点，进入该端口的流量走全局链式出口，不再走订阅 rules，且优先级高于 `routeMode`。
- 端口代理的运行监听地址跟随设置里的 `允许局域网连接`：
  - `allow-lan=true`：端口代理 listener 监听 `0.0.0.0`，允许局域网设备访问；
  - `allow-lan=false`：端口代理 listener 监听 `127.0.0.1`；
  - 设置变化后会重新生成 listeners 并重启核心，新增端口代理也会自动遵循该全局开关。
- 修改端口代理开关、端口、订阅、链式配置时，会重新生成运行配置并重启/刷新核心，确保端口真正打开或关闭。

相关文件：

- `src-tauri/src/config/config.rs`
- `src-tauri/src/config/runtime.rs`
- `src-tauri/src/feat/config.rs`
- `src/pages/ports.tsx`

## 4. 多订阅运行模型

### 概念区分

- `订阅库`
  - 所有已添加的 remote/local/script/merge 配置。
  - 只表示数据源，不代表一定参与运行。

- `启用订阅池`
  - 存储在 `enabled_profile_uids`。
  - 代表这些订阅可以被系统代理、端口代理、虚拟网卡代理选择。
  - 也用于节点页顶部订阅切换和首页订阅轮播。
  - 可为空。
  - 启用不等于运行，只是进入“可选池”。

- `代理入口运行订阅`
  - 系统代理：选择一个启用订阅作为运行订阅。
  - 虚拟网卡代理：选择一个启用订阅作为运行订阅。
  - 端口代理：每个端口代理选择一个启用订阅；多个端口代理可同时引用同一个订阅，也可引用不同订阅。

- `当前运行订阅实例`
  - 用户侧真正应该看到的是“当前有哪些入口实例正在使用哪些订阅”。
  - 系统代理 / TUN 模式下通常只有一个实例。
  - 端口代理模式下可以有多个实例，例如：

    ```text
    A订阅(工作端口)
    A订阅(游戏端口)
    B订阅(下载端口)
    ```

- `最终运行配置`
  - Mihomo 最终仍只加载一个完整 YAML。
  - 二开逻辑会根据当前代理模式和入口实例，把所需订阅、规则、节点组、listener、sub-rules 合成为这一个运行配置。

- `profiles.current`
  - 早期单订阅时代的兼容字段。
  - 二开后不再把它作为用户侧“当前订阅 / 主配置订阅”概念展示。
  - 短期兼容实现中，系统代理 / TUN 开启或切换订阅时会把所选订阅同步到 `profiles.current`，让原有 `enhance()` 流程继续生成该订阅的基础运行配置。
  - 长期建议把 `enhance()` 改造成可接收运行订阅 UID，彻底摆脱固定读取 `profiles.current` 的限制。

### 多订阅处理

- 节点页顶部增加启用订阅选项卡。
- 切换订阅选项卡后，只显示该订阅下的节点组和节点；当端口代理产生端口级运行实例时，也展示 `订阅名(端口代理名称)` 视图。
- 系统代理 / 虚拟网卡代理在代理页选择一个启用订阅后再开启。
- 端口代理添加/编辑时可选择启用订阅中的某一个订阅。
- 启用订阅本身不等于全部都直接参与运行，只有被当前模式或端口代理引用时才进入最终运行配置。
- 端口代理自己的代理组选择状态保存在对应的 `port_proxies[].selected` 中，不再依赖用户侧“当前订阅”。

相关文件：

- `src/pages/profiles.tsx`
- `src/pages/proxies.tsx`
- `src/components/proxy/proxy-groups.tsx`
- `src/components/proxy/use-render-list.ts`
- `src-tauri/src/config/config.rs`
- `src-tauri/src/config/app_config.rs`

## 5. 端口代理规则隔离

### 设计目标

多个端口代理可以绑定不同订阅，且不同端口之间链路相互独立，不能把节点组、规则、节点混在一起。

### 实现方式

- 每个端口代理生成一个独立的 listener。
- 每个 listener 指向独立 `sub-rules`。
- 端口代理绑定的订阅规则会复制成该 listener 专属规则。
- 如果订阅本身带有 `sub-rules`，会复制为端口专属 `sub-rules`，并改写 `SUB-RULE` 引用，避免多个端口共享同名子规则。
- 如果端口代理引用了尚未出现在基础运行配置中的订阅，会把该订阅的：
  - `proxies`
  - `proxy-groups`
  - `proxy-providers`
  - `rule-providers`
  合并进最终运行配置。

### 名称前缀

为避免多个订阅中的节点组、节点、provider 同名冲突，跨订阅合并时会加订阅前缀：

```text
订阅名 - 原名称
```

例如：

```text
布丁猫 - 节点选择
嘉豪CLOUD - 节点选择
```

如果同一个订阅被多个端口代理同时使用，则每个端口代理会额外生成端口级代理组副本：

```text
订阅名(端口代理名称) - 原代理组名
```

例如：

```text
iKuuu_V2(工作端口) - 节点选择
iKuuu_V2(游戏端口) - 节点选择
```

这样每个端口代理拥有独立的 `select` 状态，可以在同一订阅、同一代理组下选择不同节点。真实节点和 provider 不按端口复制，只复用订阅级名称，避免生成大量重复节点。

相关函数：

- `make_subscription_scoped_name`
- `make_port_proxy_scope_prefix`
- `merge_port_scoped_proxy_groups`
- `merge_prefixed_subscription`
- `rewrite_rule_targets`

相关文件：

- `src-tauri/src/config/config.rs`

## 6. 默认规则模板

### 背景

有些 remote 订阅或 local 节点配置只有节点，没有规则。为了让系统代理、TUN、端口代理都能通过规则路径工作，新增默认规则模板能力。

### 默认行为

当导入或读取到的配置没有 `rules` 时，自动补齐：

- `proxy-groups`
- `rules`
- 必要的 `rule-providers`

最小模板示例：

```yaml
proxy-groups:
  - name: 节点选择
    type: select
    proxies:
      - __ALL_PROXIES__
    use:
      - __ALL_PROXY_PROVIDERS__
rules:
  - MATCH,节点选择
```

占位符：

- `__ALL_PROXIES__`：展开为待补规则配置中的全部节点。
- `__ALL_PROXY_PROVIDERS__`：展开为待补规则配置中的全部 proxy provider。

### 内置模板

当前内置多种模板：

- 通用推荐模板：`GEOSITE` / `GEOIP` + 内置 Loyalsoldier `Reject` / `Direct` / `Proxy` 规则集快照兜底，支持在线更新。
- 内置规则集 - 手动选择
- 内置规则集 - 手动 + 自动
- 内置规则集 - 自动测速
- 内置规则集 - 故障转移
- 内置规则集 - 负载均衡

通用推荐模板和 `内置规则集` 系列默认使用随应用打包的 Loyalsoldier 规则集快照作为离线兜底，同时配置为 `http` rule-provider，支持通过规则页更新入口在线更新到同一路径。

这些模板的差异主要在命中 `节点选择` 后如何选节点：

- `select`：手动选节点。
- `手动 + 自动`：`rules` 仍然命中 `节点选择`；`自动选择` 是 `节点选择` 里的一个候选代理组，选择它后再由 `url-test` 自动挑选节点。
- `url-test`：按延迟自动选。
- `fallback`：按顺序故障转移。
- `load-balance`：负载均衡。

### 模板管理

- 内置模板只读。
- 支持新增、编辑、删除自定义模板。
- 选择模板后需要保存才会写入配置并生效。
- 规则模板采用分层模型：
  - **基础模板层**：当前选择的内置模板或自定义模板。内置模板始终只读，只作为稳定基础。
  - **用户补充规则层**：用户从连接页、测试页或规则页弹窗新增的规则，单独保存，不直接修改基础模板。
  - **最终生效模板**：运行时将启用的用户补充规则插入到基础模板 `MATCH` 规则之前。
- 连接页、测试页可以把域名/IP/进程规则添加到“用户补充规则层”，并选择加入哪个通用代理组策略。

### 用户补充规则层

补充规则不再写回 `default_rule_template`，而是保存到独立字段：

```rust
pub default_rule_template_extra_rules: Option<Vec<IRuleTemplateExtraRule>>;
```

建议 YAML 结构：

```yaml
default_rule_template_extra_rules:
  - id: rule_xxx
    enabled: true
    rule: DOMAIN,example.com,节点选择
    source: connection
    created_at: "2026-06-20T00:00:00.000Z"
    updated_at: "2026-06-20T00:00:00.000Z"
```

字段约定：

- `id`：稳定 ID，用于删除、排序、启用/禁用。
- `enabled`：是否参与运行时合并。
- `rule`：完整 Mihomo 规则字符串。
- `source`：来源，当前可为 `connection` / `unlock` / `manual`。
- `created_at` / `updated_at`：用户侧管理辅助信息。

补充规则层只允许引用通用代理组：

- `节点选择`：走当前基础模板的主代理策略。
- `全球直连`：直连。
- `全球拦截`：拒绝连接。

所有内置模板必须包含这些通用代理组，才能保证补充规则在不同基础模板之间可复用。自定义模板如果缺少某个通用代理组，引用该组的补充规则应在 UI 中标记为不可用，运行时也应跳过，避免生成无效配置。

运行时合并规则：

1. 读取当前基础模板 `default_rule_template`。
2. 读取 `default_rule_template_extra_rules` 中 `enabled = true` 的规则。
3. 校验规则目标策略是否存在于基础模板 `proxy-groups`。
4. 将有效补充规则按数组顺序插入到基础模板 `rules` 的第一条 `MATCH` 之前；如果没有 `MATCH`，追加到末尾。
5. 展开 `__ALL_PROXIES__` / `__ALL_PROXY_PROVIDERS__` 占位符并生成最终配置。

“默认规则模板”入口已从设置页高级区域迁移到规则页顶部，避免规则模板管理和规则浏览/编辑能力分散。该入口打开的弹窗使用 Tab 页组织规则模板能力：

- 基础模板：选择内置模板或自定义模板；内置模板只读。
- 用户补充规则：查看、新增、启用/禁用、删除、排序补充规则。

不要在设置页再提供单独的“用户补充规则”入口，避免与“最终生效模板 = 基础模板 + 补充规则层”的模型割裂。连接页、测试页添加的规则仍写入 `default_rule_template_extra_rules`，并在规则页“默认规则模板”弹窗的“用户补充规则”Tab 中统一管理。

### 无规则订阅的 rules 增强层
无规则订阅同样支持订阅右键“编辑规则”，该增强层单独保存，不写回原订阅文件：

- 原始配置已有 `rules`：保持原有顺序，rules 增强层在增强链前半段应用（脚本可见）。
- 原始配置没有 `rules`：先套用默认规则模板生成基础 `rules`，再合并 rules 增强层，避免被模板整体覆盖。
- 增强层只影响当前 profile 的运行时合成结果，不写回原订阅文件，也不修改全局默认规则模板或 `default_rule_template_extra_rules`。
- `profile_has_rules()` 只看原始订阅文件，不应用 rules 增强层。无规则订阅即使添加了自定义规则，仍按“默认规则模板 + 增强层”模型处理，不会因此变成可开启双模式的“自带规则订阅”。
- 合并顺序：
  - `prepend`：放在默认规则最前面，优先级最高；
  - `append`：放在第一条 `MATCH` 之前，即默认规则之后、兜底之前；没有 `MATCH` 时放到末尾；
  - `delete`：删除默认规则中完全相同的规则项。

这样既能用“置顶添加”覆盖默认 GEOSITE/GEOIP 规则，也能用“尾部添加”只调整兜底前的行为。

### 代理组增强层

订阅的“编辑代理组”采用与默认规则模板一致的分层模型，避免把可更新的基础内容改写为用户内容：

- **基础代理组层**：
  - `remote` 订阅原始配置里的 `proxy-groups` 只读，订阅更新后仍以远端内容为准。
  - `local` 或无规则订阅由默认规则模板生成的 `proxy-groups` 也视为只读基础层；内置规则模板保持只读。
- **用户代理组增强层**：
  - 保存到订阅选项对应的 groups 增强文件，沿用 `prepend` / `append` / `delete` 结构。
  - 用户新增的代理组写入 `prepend` 或 `append`，可以编辑、删除、拖拽排序。
  - 节点页“新增代理组”抽屉支持“从剪贴板导入”：只接受裸节点分享链接（含 Base64 裸节点列表与裸 http(s) 端点），拒绝普通订阅 URL、URL 编码订阅、Base64 订阅、`clash://` 软跳转和 HTML 软跳转。
  - 剪贴板导入的节点在保存时写入当前订阅的 proxies 增强层，并自动加入新建代理组；从代理组中移除后不再写入。基础代理组和原订阅文件仍不被改写。
  - 基础代理组不能编辑；删除动作只写入 `delete`，表示隐藏，不改原订阅或内置模板；再次点击可还原。
- **最终有效代理组**：
  - 运行时顺序为 `prepend + 基础代理组过滤 delete + append`。
  - 对 `local` / 无规则订阅，必须先套默认规则模板生成基础代理组，再应用 groups 增强层。
  - 节点页展示也按同一顺序读取最终有效代理组，保证“编辑代理组”保存后与运行配置一致。

这样可以同时满足：

- 远端订阅更新不会覆盖用户新增代理组，也不会被用户编辑污染。
- 内置模板仍然只读，但由模板生成的基础代理组可以被用户隐藏/还原。
- 用户新增代理组是明确的增强层资产，可独立编辑和排序。

### 内置 Loyalsoldier 规则集快照

通用推荐模板和 `内置规则集` 系列模板都使用“内置快照 + 在线更新”模式：打包时内置一份规则集到本地路径，模板中仍使用 `http` rule-provider，Mihomo 可按 `interval` 在线刷新同一路径；规则页“规则集合”弹窗的内置规则集更新按钮则由应用后端直接下载远程文件并写入本地缓存。

```yaml
rule-providers:
  Reject:
    type: http
    behavior: domain
    format: yaml
    url: https://gcore.jsdelivr.net/gh/Loyalsoldier/clash-rules@release/reject.txt
    path: ./ruleset/builtin/loyalsoldier/reject.yaml
    interval: 86400
  Direct:
    type: http
    behavior: domain
    format: yaml
    url: https://gcore.jsdelivr.net/gh/Loyalsoldier/clash-rules@release/direct.txt
    path: ./ruleset/builtin/loyalsoldier/direct.yaml
    interval: 86400
  Proxy:
    type: http
    behavior: domain
    format: yaml
    url: https://gcore.jsdelivr.net/gh/Loyalsoldier/clash-rules@release/proxy.txt
    path: ./ruleset/builtin/loyalsoldier/proxy.yaml
    interval: 86400
```

资源文件位于：

- `src-tauri/resources/ruleset/builtin/loyalsoldier/reject.yaml`
- `src-tauri/resources/ruleset/builtin/loyalsoldier/direct.yaml`
- `src-tauri/resources/ruleset/builtin/loyalsoldier/proxy.yaml`

应用启动时会把这些打包资源复制到 `app_home_dir()/ruleset/builtin/loyalsoldier/`，供 Mihomo 运行配置按相对路径优先加载；在线更新会继续写回这个目录。规则页的“规则集合”弹窗会列出 `Reject` / `Direct` / `Proxy` 三个内置规则集，每一栏都有独立更新按钮，也保留“更新内置规则集”批量入口。这里更新的是本地缓存文件，不依赖当前 Mihomo 运行配置是否已经加载对应 provider，也不会因为运行配置缺少 `Reject` / `Direct` / `Proxy` 而拦截更新。运行配置后续加载这些 provider 时，会直接使用该目录中的缓存文件。旧配置中保存的 Loyalsoldier 远程 `http` provider 或上一版纯本地 `file` provider，会在前端和 Rust 运行时归一化为上述“内置路径 + 在线更新 URL”的 `http` provider，保留兼容性。

内置规则集更新命令：

- `get_builtin_rule_sets`：读取本地缓存状态，返回每个规则集的本地路径、是否存在、规则数量、更新时间和校验错误。
- `update_builtin_rule_sets`：按名称更新指定内置规则集，未传名称时更新全部；下载后校验 YAML `payload`，再用临时文件替换本地缓存，并保留 `.bak` 备份用于失败恢复。

私有/局域网地址直连规则会固定前置到所有内置模板的规则列表顶部，覆盖：

- `GEOSITE,private`
- `.local` / `.lan`
- IPv4 私有、回环、链路本地、CGNAT、多播网段
- IPv6 回环、ULA、链路本地网段

这样无论使用通用推荐模板还是内置规则集模板，局域网、路由器、NAS、Docker/虚拟网卡等私有地址都不会误走代理。

相关文件：

- `src/utils/default-rule-template.ts`
- `src/pages/rules.tsx`
- `src/components/setting/mods/default-rule-template-viewer.tsx`
- `src-tauri/src/utils/subscription.rs`
- `src-tauri/src/enhance/mod.rs`
- `src-tauri/src/config/prfitem.rs`

## 7. 链式代理

### 原链式代理

原项目链式代理基于 Mihomo `dialer-proxy`：

```text
浏览器 -> 入站端口 -> 节点 A -> 节点 B -> 节点 C -> 目标网站
```

原链式代理主要面向系统代理当前入口，属于单条全局链。

### 二开后的端口级链式代理

端口代理支持端口级链式代理：

- 每个端口代理可以配置自己的链式节点列表。
- 一个端口代理开启链式代理后，该端口的所有流量直接走链式出口。
- 端口链式代理与该端口绑定，不影响其他端口代理。
- 链式代理使用端口作为入站，但不先经过端口代理订阅 rules。
- 在 `代理` 页切换到端口代理页签时，顶部 `链式代理` 按钮会打开右侧链式配置面板，并作用于当前选中的端口代理。
- 端口代理为 `直连` 模式时不配置链式代理；需要先切换到 `规则` 或 `全局` 模式。

示例：

```text
浏览器 -> 10001 -> A -> B -> C -> 目标网站
浏览器 -> 10002 -> D -> E -> 目标网站
```

相关文件：

- `src/pages/ports.tsx`
- `src/components/proxy/proxy-chain.tsx`
- `src-tauri/src/config/config.rs`
- `src-tauri/src/config/runtime.rs`

## 8. 剪贴板导入节点/订阅

### 支持导入内容

剪贴板导入按钮位于订阅页。

支持：

- 远程订阅 URL：`http(s)://...`
- `clash://` / `clash-ultra://` 中携带的订阅 URL
- Clash/Mihomo YAML
- Base64 V2Ray 订阅
- sing-box JSON
- 单行或多行节点 URI

支持的 URI 协议包括：

- `ss`
- `ssr`
- `vmess`
- `vless`
- `trojan`
- `anytls`
- `hysteria` / `hy`
- `hysteria2` / `hy2`
- `tuic`
- `wireguard` / `wg`
- `http` / `https`
- `socks` / `socks5`

### 导入类型

- 剪贴板是远程订阅 URL：按 `remote` 订阅导入，支持更新。
- 剪贴板是节点或完整配置：创建 `local` 配置。
- 同一个订阅重复导入时支持共存，并自动改名避免重名。
- 导入成功后会加入启用订阅池；为了兼容原项目流程，导入完成后仍可能同步一次 `profiles.current`。

相关文件：

- `src/pages/profiles.tsx`
- `src/utils/uri-parser/*`
- `src-tauri/src/cmd/profile.rs`
- `src-tauri/src/config/prfitem.rs`
- `src-tauri/src/utils/subscription.rs`

## 9. 节点页增强

### 多订阅切换

- 启用多个订阅后，节点页顶部展示订阅选项卡。
- 切换订阅后，下方只展示该订阅的节点组和节点。
- 节点页顶部不再承载 `规则 / 全局 / 直连 / 链式代理` 控制；这些入口统一放在 `代理` 页，避免节点浏览页和运行入口配置混在一起。
- 端口代理运行视图只负责展示/切换该端口的端口级代理组状态，端口自己的 `规则 / 全局 / 直连` 和链式代理仍在 `代理` 页端口卡片内配置。

### 节点多选

节点卡片支持类似系统文件选择的多选行为：

- 单击：选择当前节点并清空之前多选。
- `Ctrl` / `Command` + 单击：增减选中节点。
- `Shift` + 单击：连续范围选择。
- 被多选的节点卡片高亮。
- 不使用复选框。

### 右键菜单

节点右键菜单支持：

- 测试延迟
- 测试速度
- 导出到剪贴板
- 删除节点

如果当前已有多个节点被选中，右键菜单作用于已选节点。

相关文件：

- `src/components/proxy/proxy-groups.tsx`
- `src/components/proxy/proxy-render.tsx`
- `src/components/proxy/proxy-item.tsx`
- `src/components/proxy/proxy-item-mini.tsx`

## 10. 延迟测试与测速

### 延迟测试

- 延迟测试恢复使用 Mihomo 原生 delay API。
- 支持单节点和批量节点延迟测试。
- 测试目标使用默认延迟测试 URL，可在设置中配置。

### 下载测速

新增下载测速能力：

- 后端为每个待测速节点创建临时 listener。
- 通过临时 listener 下载测速 URL 数据。
- 计算下载速度并回传前端。
- 支持批量测速、并发控制、超时控制、备用测速源回退。
- 处理部分测速源错误的 `Content-Encoding` 响应，避免解码失败。

设置项：

- `default_speed_test`
- `default_speed_test_concurrency`
- `default_speed_test_timeout`

相关文件：

- `src-tauri/src/feat/clash.rs`
- `src/services/speed.ts`
- `src/hooks/use-proxy-speed-state.ts`
- `src/components/proxy/proxy-head.tsx`
- `src/components/proxy/proxy-item.tsx`
- `src/components/proxy/proxy-speed-error-dialog.tsx`

## 11. 测试页增强

### 测试入口选择

测试页新增运行入口选择：

- 系统网络
- 当前开启的端口代理

选择端口代理时，测试流量会通过该端口代理入口发起。

### 自定义测试项

- 支持添加自定义测试项。
- 支持编辑名称和地址。
- 支持删除。
- 内置测试项也支持右键编辑/删除逻辑，删除内置项会记录隐藏状态。
- 单个测试项可以重复测试，状态会随测试刷新。

### 规则模板联动

测试项右键菜单支持把域名加入默认规则模板的“用户补充规则层”，并选择目标通用代理组策略。

### 测试项视觉状态

- 测试项卡片在浅色/深色默认主题下分别优化状态色和结果色，避免 `待测试 / 测试中 / 成功 / 失败` 在卡片背景上不明显。
- 深色模式下测试卡片的白色高光改为更柔和的散射/羽化效果，避免局部扫光过亮。
- 测试页动效需要与浅色模式保持一致；深色模式只调整亮度、透明度和背景质感，不应直接移除动效。

相关文件：

- `src/pages/unlock.tsx`
- `src/components/test/test-box.tsx`
- `src/components/test/test-item.tsx`
- `src/pages/_layout/hooks/use-custom-theme.ts`
- `src-tauri/src/cmd/media_unlock_checker/*`
- `src/utils/default-rule-template.ts`

## 12. 连接页增强

连接页右键菜单新增把连接信息加入默认规则模板的“用户补充规则层”：

- 主机名：`DOMAIN`
- 目标 IP：`IP-CIDR` / `IP-CIDR6`
- 进程名：`PROCESS-NAME`
- 进程路径：`PROCESS-PATH`

添加时需要选择加入哪个通用代理组策略，规则不会直接修改基础模板。

相关文件：

- `src/pages/connections.tsx`
- `src/components/connection/*`
- `src/utils/default-rule-template.ts`

## 13. 首页调整

### 订阅卡轮播

- 首页订阅卡不再只展示早期单订阅字段 `profiles.current`。
- 改为展示所有已启用订阅。
- 多个启用订阅时自动轮播。

### 当前代理卡轮播

- 端口代理模式下，当前代理卡展示已开启端口代理。
- 多个端口代理时自动轮播。
- 卡片标题显示端口代理名称。

### 卡片命名

- `网络设置` 改为 `代理模式`。
- `代理模式卡` 改为 `分流规则卡`。
- 规则模式文案调整为 `规则分流`。

### 首页卡片排版约束

- 首页卡片尺寸以当前代理卡、IP 信息卡为统一基准；首页设置里勾选其它卡片后，也不应该改变同一栅格内卡片的整体尺寸。
- 调整卡片视觉时优先修改卡片内部 header、图标、光影、留白和内容密度，不要挤占 `FluxStage` 的空间，不要改变首页外围布局尺寸。
- `home-enhanced-card__ambient` 作为纯内部装饰层，高度应保持为 `0`，避免它参与布局把卡片撑高。
- 当首页只显示两个卡片时，不应因为卡片 header 或底部间距过大导致出现滚动条。

相关文件：

- `src/pages/home.tsx`
- `src/components/home/enhanced-card.tsx`
- `src/components/home/home-profile-card.tsx`
- `src/components/home/current-proxy-card.tsx`
- `src/components/home/proxy-tun-card.tsx`
- `src/locales/zh/home.json`

## 14. 主题与 UI 二开

### 主题预设

新增/扩展多套主题预设，例如：

- 默认主题
- 液态玻璃
- 日系漫画
- 赛博朋克
- 其他实验风格主题

主题预设目标不只是改颜色，也包括组件边框、阴影、背景、卡片质感、菜单和节点卡片状态等样式。

### 默认主题模式

- 新安装、配置缺失或配置异常时，默认主题模式为 `dark`。
- 用户显式选择 `light` 时继续使用浅色模式。
- 用户显式选择 `system` 时仍跟随系统浅色/深色，不强制改成深色。
- 前端预加载、Tauri 窗口初始化脚本、后端默认配置和设置页主题切换器需要保持同一个默认值，避免启动时先闪浅色再切深色，或设置页选中态与实际主题不一致。

相关文件：

- `src-tauri/src/config/app_config.rs`
- `src-tauri/src/utils/resolve/window.rs`
- `src-tauri/src/utils/resolve/window_script.rs`
- `src/services/preload.ts`
- `src/components/setting/mods/theme-mode-switch.tsx`

### 注意事项

- 主题只应该影响界面样式，不应该影响核心代理功能。
- 下拉框、弹窗、右键菜单宽度需要避免被全局主题样式撑满应用宽度。
- 需要保证浅色、深色、系统模式有明显差异。
- 节点选中态、按钮状态、文字颜色在所有主题下都要可读。

### 默认主题运行时视觉优化

- 默认主题的浅色/深色基础风格通过 `use-custom-theme.ts` 注入运行时 CSS，统一页面背景、卡片、按钮、开关、Tabs、节点卡、测试卡、解锁页和代理页的视觉质感。
- 默认深色模式应避免明显条纹线；背景以柔和渐变、低透明度光晕和羽化高光为主。
- 浅色模式与深色模式的卡片/节点/测试页动效保持一致；深色模式只降低亮度和透明度，不应因为模式不同而缺失动效。
- 深色模式开关组件需要强化启用/未启用区分：轨道、拇指、内发光和 checked 态颜色都要有可见差异。
- `DEFAULT_FRESH_MINT_PERSONALITY_CSS`、`TEST_PAGE_DARK_SURFACE_CSS`、`UNLOCK_PAGE_DARK_FEATHER_CSS`、`PROXIES_PAGE_DARK_SHINE_CSS`、`DEFAULT_CARD_MOTION_SYNC_CSS` 等运行时 CSS 负责默认主题的细节补强。

### 默认主题文字可读性兜底

- 运行时同步维护以下文字变量：
  - `--text-primary`
  - `--text-secondary`
  - `--text-disabled`
  - `--text-inverse`
- `TEXT_CONTRAST_GUARD_CSS` 放在运行时样式末尾，作为普通文本可读性兜底：
  - 浅色模式避免白字/浅色字落在浅背景上不可读；
  - 深色模式避免黑字/深色字落在深背景上不可读；
  - 覆盖 Typography、列表、表格、输入框、菜单、Chip、placeholder、disabled 等常规文本；
  - 不覆盖 `error` / `success` / `warning` / `info` 等语义状态色。
- 后续修改主题时，普通文本应优先使用主题语义变量，不要在组件内硬编码 `#fff` / `#000`。

### UI 轻量优化开关

- 轻量模式设置中新增 `enable_ui_lightweight_optimizations`，默认开启。
- 该开关只影响前端刷新频率、动效密度和连接数据展示方式，不改变 Mihomo 运行模式、订阅合并或端口代理生成逻辑。
- 开启后，页面不可见时暂停/降低高频刷新，首页卡片、FluxStage、Dock 流量胶囊和端口代理页连接视图会优先使用轻量摘要数据。
- 连接数据轻量化目标是减少无流量或后台状态下 WebView 的内存和 CPU 波动；需要完整连接明细时可关闭该开关，回到原始 `connections` 数据流。
- UI 轻量优化与“立即进入轻量模式 / 自动进入轻量模式”是两层概念：前者是常驻的前端性能策略，后者是窗口关闭后进入更低资源占用的应用状态。

相关文件：

- `src/components/setting/mods/lite-mode-viewer.tsx`
- `src/hooks/use-connection-data.ts`
- `src/providers/app-data-provider.tsx`
- `src/services/query-client.ts`
- `src/components/home/clash-info-card.tsx`
- `src/components/home/current-proxy-card.tsx`
- `src/components/home/flux/flux-stage.tsx`
- `src/components/layout/dock-traffic.tsx`
- `src/pages/ports.tsx`

相关文件：

- `src/components/setting/mods/theme-presets.ts`
- `src/components/setting/mods/theme-viewer.tsx`
- `src/components/setting/mods/theme-mode-switch.tsx`
- `src/pages/_layout/hooks/use-custom-theme.ts`
- `src/assets/styles/index.scss`
- `src/assets/styles/layout.scss`
- `src/components/proxy/proxy-item.tsx`
- `src/components/proxy/proxy-item-mini.tsx`
- `src/pages/profiles.tsx`

## 15. Flux / Dock UI 实验

当前分支还有一组 UI 重构实验：

- Flux glass 首页舞台背景。
- macOS 风格 Dock 导航。
- 页面切换圆盘动画。
- 默认窗口尺寸调整。
- 图标替换为猫形图标。
- 左上角 `New` 更新提示在所有模式下保持红色，并收窄按钮宽度。
- Dock 鱼眼放大需要保持图标清晰，避免放大后模糊。
- FluxStage 线上运动元素由普通圆点改为数据包图标。
- 内核球猫眼增加眨眼动画，当前周期约 `5.4s`，并遵守 `prefers-reduced-motion`。

### FluxStage 节点玻璃球

- FluxStage 每个节点增加透明玻璃 / 水晶 / 琥珀 3D 质感，通过内部高光、折射层、内阴影和 hover 上浮实现。
- 只修改节点内部视觉表现，不改变 FluxStage 外围容器尺寸、节点尺寸和节点布局位置。
- 节点外轮廓必须保持正圆：
  - `borderRadius: 50%`
  - `aspectRatio: 1 / 1`
  - `flex: 0 0 auto`
- 不要用不规则圆角或椭圆渐变改变节点外形；水滴、玻璃、琥珀效果应由内部圆形高光和折射层完成。

相关文件：

- `src/components/home/flux/*`
- `src/components/layout/dock-item.tsx`
- `src/components/layout/dock-traffic.tsx`
- `src/components/layout/update-button.tsx`
- `src/pages/_layout.tsx`
- `src/assets/styles/layout.scss`
- `src-tauri/icons/icon.icns`
- `src/assets/image/icon_dark.svg`
- `src/assets/image/icon_light.svg`

## 16. 后端配置字段汇总

新增或扩展的 应用配置字段主要有：

```rust
pub theme_preset: Option<String>;
pub default_speed_test: Option<String>;
pub default_speed_test_concurrency: Option<u8>;
pub default_speed_test_timeout: Option<u64>;
pub test_list: Option<Vec<IVergeTestItem>>;
pub port_proxies: Option<Vec<IVergePortProxy>>;
pub enabled_profile_uids: Option<Vec<String>>;
pub system_proxy_profile_uid: Option<String>;
pub tun_proxy_profile_uid: Option<String>;
pub default_rule_template: Option<String>;
pub default_rule_template_key: Option<String>;
pub default_rule_template_extra_rules: Option<Vec<IRuleTemplateExtraRule>>;
pub rule_template_items: Option<Vec<IRuleTemplateItem>>;
pub enable_auto_light_weight_mode: Option<bool>;
pub auto_light_weight_minutes: Option<u64>;
pub enable_ui_lightweight_optimizations: Option<bool>;
pub subscription_user_agent: Option<String>;
```

字段说明：

- `enabled_profile_uids`：订阅启用池，只表示可被代理入口选择。
- `system_proxy_profile_uid`：系统代理入口选择的运行订阅 UID。
- `tun_proxy_profile_uid`：虚拟网卡代理入口选择的运行订阅 UID。
- `port_proxies[].subscriptionUid`：端口代理入口选择的运行订阅 UID。
- `port_proxies[].routeMode`：端口代理自己的路由策略，可为 `rule` / `global` / `direct`，只影响当前 listener，不修改 Mihomo 顶层 `mode`。
- `port_proxies[].selected`：端口代理自己的代理组选择状态，`name` / `now` 使用运行时端口级名称，避免污染订阅自身的 `profiles.current.selected`。
- `enable_auto_light_weight_mode` / `auto_light_weight_minutes`：窗口关闭后自动进入轻量模式的开关与延迟。
- `enable_ui_lightweight_optimizations`：UI 轻量优化开关，默认 `true`，控制前端高频刷新、连接数据摘要和部分非必要动效，不影响代理核心功能。
- `subscription_user_agent`：全局订阅 User-Agent。设置后作为所有订阅拉订阅时的 UA fallback（订阅级 UA 优先于它），详见第 23 章。

相关文件：

- `src-tauri/src/config/app_config.rs`
- `src/types/global.d.ts`

## 17. 运行逻辑重点

### Mihomo 最终仍只有一个运行配置

无论启用多少订阅、开启多少端口代理，最终交给 Mihomo 的仍是一个完整 YAML 运行配置。

二开逻辑是在生成这个最终 YAML 时：

1. 先根据当前实际运行模式确定入口实例：
   - 系统代理：`system_proxy_profile_uid` 对应的一个订阅。
   - 虚拟网卡代理：`tun_proxy_profile_uid` 对应的一个订阅。
   - 端口代理：所有已开启 `port_proxies` 各自绑定的订阅。
2. 系统代理 / TUN 当前仍通过把入口选择同步到 `profiles.current` 走原 `enhance()` 兼容路径。
3. 端口代理根据开启的端口代理加载其绑定订阅。
4. 跨订阅合并时给节点组、节点、provider 加 `订阅名 - 原名称` 前缀。
5. 同一订阅被多个端口代理引用时，再为代理组生成端口级副本：`订阅名(端口代理名称) - 原代理组名`。
6. 为每个端口代理生成独立 listener。
7. 为每个 listener 生成独立 sub-rule。
8. 如端口代理开启链式代理，则 listener 直接指向端口级链式出口。
9. 端口级代理组的 `now` 从该端口代理自己的 `selected` 恢复；旧数据才回退读取兼容层 `profiles.current.selected`。

### 规则模式关系

- 系统代理 / TUN：仍可以使用 Mihomo 顶层 `rule` / `global` / `direct` 模式。
- 端口代理运行时：Mihomo 顶层 `mode` 会保持/强制为 `rule`，避免托盘、快捷键或其它入口把内核切到 `global` / `direct` 后绕过端口 listener 的专属规则。
- 端口代理自己的 `规则 / 全局 / 直连` 不再依赖 Mihomo 顶层 `mode`，而是写入 `port_proxies[].routeMode` 后在生成 listener 时生效：
  - `rule`：当前端口走 listener `rule` / `sub-rules`；
  - `global`：当前端口 listener 直接 `proxy` 到该端口的目标代理组/节点；
  - `direct`：当前端口 listener 直接 `proxy: DIRECT`。
- 端口级链式代理：本质是该端口的全局链式出口，不再经过订阅 rules，并且优先级高于 `routeMode`。

### UI 轻量优化运行规则

UI 轻量优化是前端运行时策略，重点控制数据订阅和渲染压力：

- `use-connection-data.ts` 在轻量策略下优先提供摘要数据，避免无流量时仍持续推动完整连接大对象渲染。
- 首页当前代理卡、FluxStage 和端口代理页会按页面可见性控制连接数据订阅；页面不可见时暂停或降频。
- Dock 流量胶囊在空闲状态下复用最近一次样本，并降低内存/流量指标刷新频率。
- `app-data-provider.tsx` 和 `query-client.ts` 调整缓存、轮询、`staleTime` / `gcTime`，减少后台常驻查询压力。
- 如果需要排查连接明细丢失、实时性不足或动态图表不刷新，先确认设置页轻量模式中的“启用界面轻量优化”是否开启。

## 18. 已知注意点与后续建议

1. `sub-rules`、`listeners.rule` 依赖 Mihomo 内核支持，打包时需要确保内核版本支持。
2. 多订阅合并时要严格避免把运行时加前缀后的节点组写回原订阅文件。
3. 端口代理关闭后必须确认运行配置中对应 listener 被移除，并确保核心释放端口。
4. 主题样式不要写过宽的全局选择器，避免影响 MUI Select/Menu/Dialog 宽度。
5. 节点删除/导出/导入需要保持协议解析和 YAML 序列化一致，否则导出的节点可能无法再次导入。
6. 默认规则模板修改后，需要重新应用运行配置才能影响端口代理和无规则订阅。
7. 端口代理模式下如果访问被直连，优先检查：
   - 端口代理绑定的订阅是否正确；
   - 端口代理自己的 `routeMode` 是否为 `direct`；
   - 该订阅 rules 是否命中 DIRECT；
   - 是否开启了端口级链式代理；
   - 运行配置里 listener 是 `rule` 还是 `proxy`；
   - 合并后的规则目标是否被正确加前缀。
8. 端口代理开启时 Mihomo 顶层 `mode` 应保持为 `rule`；端口自己的 `全局/直连` 通过 listener `proxy` 实现，不要把顶层模式切到 `global/direct`。
9. 默认主题文字颜色应通过主题变量和 `TEXT_CONTRAST_GUARD_CSS` 保证可读，避免在组件内硬编码普通文本白色/黑色。
10. FluxStage 节点后续做 3D/水滴/玻璃效果时，只能改内部高光和折射层，不要改变节点外轮廓或外围布局尺寸。
11. 运行时注入 CSS 的顺序很重要；兜底可读性样式应保持在较后位置，避免被 Emotion/MUI 动态样式覆盖。
12. 视觉优化优先改组件内部层（阴影、渐变、图标、文字层级、hover/active 状态），不要随意改页面外层容器尺寸，否则会破坏首页/FluxStage/Dock 的整体排版。
13. 默认主题模式现在以深色为缺省值；不要只改前端或只改后端的默认值，否则可能导致启动背景、React 初始主题和设置页选中态不一致。
14. 本地构建不需要 updater 签名，应使用 `pnpm run build:local` / `pnpm run build:fast:local`；正式 release 构建才使用 `pnpm build` 并配置 `TAURI_SIGNING_PRIVATE_KEY`。
15. 生产构建后的前端 WebView 在系统中可能显示为 `tauri://localhost`，它相当于开发模式下 `localhost:3300` 的打包前端，不代表外部网站或额外服务。
16. 订阅页“导入”按钮只要求文字颜色与旁边“新建”按钮一致，浅色/深色模式都不要额外改按钮背景，避免破坏现有按钮层级。
17. UI 轻量优化默认开启；新增高频数据面板、动画或轮询请求时，需要接入页面可见性和 `enable_ui_lightweight_optimizations`，避免空闲状态内存持续上涨。

## 19. 常用检查命令

前端检查：

```bash
./node_modules/.bin/biome format --write <changed-files>
./node_modules/.bin/tsc --noEmit --pretty false
pnpm exec eslint -c eslint.config.ts <changed-files>
pnpm exec tsc --noEmit --pretty false
```

后端检查：

```bash
cargo check --manifest-path src-tauri/Cargo.toml
```

本地生产构建（不生成 updater 签名产物）：

```bash
source ~/.nvm/nvm.sh
nvm use 22.23.0
pnpm run build:local
open "target/release/bundle/macos/Clash Ultra.app"
```

`build` / `build:fast` / `build:local` / `build:fast:local` 都会通过 pnpm lifecycle 自动先执行 `scripts/prebuild.mjs`，从本地 `crates/clash-ultra-service-ipc` 构建 service 三件套并复制到打包资源目录。

快速本地构建：

```bash
source ~/.nvm/nvm.sh
nvm use 22.23.0
pnpm run build:fast:local
open "target/fast-release/bundle/macos/Clash Ultra.app"
```

正式发布构建：

```bash
source ~/.nvm/nvm.sh
nvm use 22.23.0
export TAURI_SIGNING_PRIVATE_KEY=...
export TAURI_SIGNING_PRIVATE_KEY_PASSWORD=...
pnpm build
```

查看运行配置相关问题时，重点检查生成后的：

```yaml
listeners:
sub-rules:
proxies:
proxy-groups:
rule-providers:
rules:
```

## 20. 同一订阅多端口代理的端口级运行视图

已确认采用“前端端口运行视图 + 后端端口级代理组隔离”的组合方案。

### 目标

当多个端口代理选择同一个订阅时，每个端口代理都应该拥有独立的代理组选择状态，避免出现：

```text
10001 和 10002 都绑定 A 订阅，但二者共享 A 订阅里的同一个 select 代理组当前节点
```

最终效果：

```text
10001 -> A订阅(工作端口) - 节点选择 -> 美国01
10002 -> A订阅(游戏端口) - 节点选择 -> 日本01
```

### 前端显示规则

节点页面顶部订阅/运行视图按运行入口动态生成。

显示规则：

```text
同一订阅只被一个端口代理引用：订阅名
同一订阅被多个端口代理引用：订阅名(端口代理名称)
```

例如：

```text
A订阅
B订阅(工作端口)
B订阅(ChatGPT端口)
```

规则：

- 一个开启并绑定订阅的端口代理 = 一个端口代理运行视图。
- 端口代理运行视图只在端口代理模式实际生效时展示；系统代理 / 虚拟网卡模式下，不用端口代理视图遮蔽对应订阅。
- 同一订阅只被一个端口代理引用时，页签显示订阅名；同一订阅被多个端口代理引用时，才显示多个同名订阅的端口视图，并用端口代理名称区分。
- 节点页页签顺序按订阅页的订阅顺序展开；被端口代理使用的订阅不会统一追加到最后。
- 端口视图只展示运行配置中该端口代理自己的 scoped proxy-groups。
- 已被开启端口代理引用的订阅，不再额外显示一个原订阅视图，避免出现 `A订阅` 与 `A订阅(端口代理)` 重复。
- 未被开启端口代理引用的启用订阅，仍显示原订阅视图，展示订阅本身的节点组。
- 端口代理运行视图里，运行时真实代理组名仍保留 `订阅名(端口代理名称) - 原代理组名`，但节点页展示层会去掉运行前缀，只显示原代理组名；所有 API 调用、测速、选择、定位仍使用真实名称。

### 后端生成规则

Mihomo 最终仍只加载一个完整运行配置。端口代理模式下，生成运行配置时按：

```text
端口代理 ID + 订阅 UID
```

生成端口级代理组副本。

命名格式：

```text
订阅名(端口代理名称) - 原代理组名
```

处理原则：

- `proxy-groups`：生成端口级副本，用于隔离 select/url-test/fallback 等组状态。
- `rules` / `sub-rules`：每个 listener 使用自己的 sub-rule，并把规则目标改写到端口级 proxy-groups。
- `proxies` / `proxy-providers`：继续复用订阅级前缀后的真实节点/provider，避免重复复制大量节点配置。
- `rule-providers`：继续复用订阅级前缀后的 provider，并改写 `RULE-SET` 引用。
- 端口级链式代理仍是 listener 直接指向链式出口，不先经过订阅 rules。

### 选择状态

端口运行视图里的节点选择通过 Mihomo API 写到端口级代理组，例如：

```text
A订阅(工作端口) - 节点选择 -> 美国01
A订阅(游戏端口) - 节点选择 -> 日本01
```

这样 Mihomo 会认为它们是两个不同代理组，选择状态互不影响。

当前持久化策略把端口级选择状态保存到对应 `port_proxies[].selected`，保存的 groupName 是运行时端口级 group 名，避免污染订阅自身的 `profiles.current.selected` 兼容状态。

## 21. 项目品牌化与运行产物命名

当前二次开发项目的用户可见品牌已统一为：

```text
显示名：Clash Ultra
包名/slug：clash-ultra
Bundle Identifier：app.clash-ultra.desktop
默认数据目录名：clash-ultra
开发服务端口：3300
```

主要改动范围：

- Tauri 应用名、包标识、发布产物名改为 `Clash Ultra` / `clash-ultra`。
- Rust workspace 内部自研 crate 已改为 `clash-ultra-*` / `tauri-plugin-clash-ultra-sysinfo`。
- Linux desktop 模板改为 `src-tauri/packages/linux/clash-ultra.desktop`。
- Windows/macOS/Linux 打包配置中的应用标识已统一为 `app.clash-ultra.desktop`。
- README、Issue 模板、CI 发布标题、安装包/便携包命名已替换为 Clash Ultra。
- 开发特性名从 `verge-dev` 改为 `ultra-dev`，脚本临时目录从 `node_modules/.verge` 改为 `node_modules/.ultra`。
- 开发前端端口从 `3000` 改为 `3300`，对应 `vite.config.mts`、`tauri.conf.json` 的 `devUrl`、开发环境 CORS 白名单和 Dev Container 端口转发。
- 应用数据目录从 `app.clash-ultra.desktop` 调整为更独立的 `clash-ultra`；开发模式为 `clash-ultra-dev`。首次启动时会把当前分支旧数据目录 `app.clash-ultra.desktop` / `app.clash-ultra.desktop.dev` 迁移到新目录。
- Deep Link 同时保留通用 `clash://` 兼容入口和独立 `clash-ultra://` 入口；Windows 注册表、Linux desktop MimeType 和 Linux `mimeapps.list` 初始化都覆盖两个 scheme。
- Linux deb/rpm 打包配置不再声明与自身 `clash-ultra` 冲突或替换，避免独立包自冲突。
- Windows 安装器只结束 Clash Ultra 自己的服务和 `ultra-mihomo*` 进程，不再结束通用 `clash-meta*` 进程，避免误伤其他应用。
- Windows 安装器只处理 Clash Ultra 自己的运行进程、服务、快捷方式、注册表和自动启动任务；安装/更新阶段不删除应用数据目录。卸载时只有用户勾选删除应用数据才移除 `clash-ultra` / 早期 `app.clash-ultra.desktop` 数据目录。
- Windows 便携包脚本优先打包 Tauri 产物 `Clash Ultra.exe`，并兼容旧的 `clash-ultra.exe` 文件名。
- 默认深色主题仍通过配置模板 `theme_mode: dark` 生效。

### 应用配置与前端运行标识

为了减少运行时和 DevTools 中的旧项目痕迹：

- 应用级配置文件统一为 `ultra.yaml`。
- 不再自动迁移旧上游配置文件名；首次启动只读取 Clash Ultra 当前配置文件，避免继续保留旧项目兼容包袱。
- 主题预注入全局变量、HTML 根节点数据属性、前端内部事件通道、自定义主题 style 节点、调试开关缓存均统一使用 `ultra` / `ULTRA` 命名。
- 前端应用配置 Hook 路径改为 `src/hooks/use-app-config.ts`，Tauri 命令改为 `get_ultra_config` / `patch_ultra_config`。
- Rust 应用配置模块文件改为 `src-tauri/src/config/app_config.rs` / `src-tauri/src/cmd/app_config.rs`，生成到 Mihomo 配置中的端口代理扩展字段使用 `x-ultra-port-proxy-*`。

### Mihomo sidecar 命名

为了减少原项目痕迹，应用内置 Mihomo sidecar 名称已从旧名称迁移为：

```text
ultra-mihomo
ultra-mihomo-alpha
```

相关位置：

- `src-tauri/tauri.conf.json`
- `src-tauri/tauri.linux.conf.json`
- `scripts/prebuild.mjs`
- `scripts/portable.mjs`
- `scripts/portable-fixed-webview2.mjs`
- `src-tauri/src/config/app_config.rs`
- `src/components/setting/mods/clash-core-viewer.tsx`
- `src-tauri/src/enhance/chain.rs`
- `src-tauri/src/utils/dirs.rs`

当前策略：

- 只接受 Clash Ultra 当前核心名：`ultra-mihomo` / `ultra-mihomo-alpha`。
- 无效或缺失的 `clash_core` 会自动回退到 `ultra-mihomo`。
- 本地 socket/pipe 使用 `ultra-mihomo.sock` / `\\.\pipe\ultra-mihomo`，避免继续生成旧命名运行痕迹。

### Service sidecar 独立命名

为避免 Clash Ultra 与原应用同时运行时共用同一个系统服务，服务端 IPC crate 已本地化为：

- crate：`crates/clash-ultra-service-ipc`
- Rust 依赖：`clash-ultra-service-ipc`
- 二进制：
  - `clash-ultra-service`
  - `clash-ultra-service-install`
  - `clash-ultra-service-uninstall`
- Windows 服务名：`clash_ultra_service`
- Unix IPC：`/tmp/clash-ultra/clash-ultra-service.sock`
- Windows pipe：`\\.\pipe\clash-ultra-service`
- macOS launchd id：`app.clash-ultra.desktop.service`
- Linux systemd：`clash-ultra-service.service`
- 安装环境变量：`CLASH_ULTRA_SERVICE_GID`

`scripts/prebuild.mjs` 不再下载上游 service release，而是从本地 crate 构建上述二进制后复制到 `src-tauri/resources` 或 Linux sidecar 目录。安装/卸载脚本只处理 Clash Ultra 自己的服务，不主动删除原应用的服务。Linux 打包路径兼容 Tauri externalBin 的 target-triple 后缀，运行时会同时查找无后缀和 `-{target_triple}` 后缀的 service install/uninstall 二进制；Linux service installer 内部也会同时兼容无后缀与 target-triple 后缀的 service 主程序，deb/rpm 的 post-install / pre-remove 脚本同样兼容两种文件名。

交互策略：

- Release 包内置 `clash-ultra-service`、`clash-ultra-service-install`、`clash-ultra-service-uninstall`。
- 安装应用时不强制注册系统服务，避免安装器阶段触发额外权限、安全拦截或平台差异问题。
- 服务安装/卸载交互保持原项目逻辑：应用启动、开启 TUN、托盘菜单或快捷键入口都不会自动提权安装服务。
- 如果当前既不是管理员运行、服务也不可用，TUN / 虚拟网卡入口保持不可用；用户需要在设置页高级维护入口手动点击“安装服务”。
- 启动时如果读取到当前配置中的 `enable_tun_mode: true`，但当前没有管理员权限且服务不可用，会按原项目逻辑自动关闭 TUN 并保存配置，避免反复启动失败。
- 托盘里的 TUN 菜单项会根据管理员权限或 service 可用状态启用/禁用，保持与原项目一致。
- 与原项目的差异仅在服务二进制来源和命名：原项目从上游下载 service IPC release，Clash Ultra 改为从本地 `crates/clash-ultra-service-ipc` 构建独立命名的 service。

### 暂时保留的上游痕迹

以下内容暂时不强行改名，避免破坏依赖或历史记录可追溯性：

- 上游 Git 依赖 URL：`tauri-plugin-mihomo`、`sysproxy-rs`、`clash-verge-logger`。
- 历史更新日志 `docs/Changelog.history.md` 中的旧项目记录。

已清理用户可见 README/docs 中的旧项目致谢条目、上游推广段落、发布通知中的旧推广域名，以及托盘/页面版本字段中的 `vergeVersion` 内部 key，统一改为 `appVersion`；设置页 i18n 分组从 `settings.components.verge` 改为 `settings.components.app`。旧上游配置文件名和旧核心名迁移兼容已移除。


## 22. 双模式（原配置 + 节点副本）

### 目标

让用户可以对**任意自带规则的订阅**（local 或 remote）一键开启双模式：保留原配置不动，同时建立一个**只有节点、不带规则**的副本。开启后可以用卡片上的两个反向箭头按钮在两个形态间自由切换。

判断标准只有一个：**订阅原始文件里有没有非空 `rules`**（不把 rules seq 增强层算入）。无规则订阅即使为运行时合成添加了自定义规则增强层，也仍按默认模板模型处理，无需也不允许开启双模式。

### 核心原理：切换的本质是"换源文件"，不是"改规则"

理解双模式的关键是：**它不改写任何规则，也不修改 enhance 合成链，只是在读取订阅时多了一次"选文件"的动作。**

这套机制能成立，依赖项目已有的一个既定行为——`ensure_default_rule_template_with_template()`：

- 当 enhance 合成时检测到**最终配置里没有 `rules`**，就自动套用默认三态规则模板（节点选择 / 自动选择 / 故障转移 / 全球直连 / 全球拦截，自带 rule-providers）。
- 因此，只要准备一份"只有节点、没有 rules"的 YAML，让它参与正常合成，就自然得到"默认三态规则"形态，无需任何额外开关。

于是双模式被拆成两件独立的事：

1. **造一个无规则文件**：节点副本（`<uid>.nodes.yaml`），只保留 `proxies` + `proxy-providers`。
2. **决定读哪个文件**：原文件 → 原规则体系；副本文件 → 无 rules → 合成时自动套默认模板。

切换形态 = 把读取指针从原文件挪到副本文件，除此之外什么都不做。这也是为什么它能做到"随时切回、两边节点同源"——因为规则从未被破坏，只是切换了输入。

### 数据模型

`PrfItem` 新增两个可选字段：

| 字段 | 含义 |
|---|---|
| `variant_file: Option<String>` | 节点副本文件名。存在即表示已开启双模式 |
| `active_variant: Option<String>` | 当前形态：`None` = 原配置，`Some("copy")` = 节点副本 |

前端对应 `IProfileItem.variant_file` / `active_variant`。旧数据缺省为未开启，完全兼容。

关键读取入口是 `PrfItem::active_file()`：

```rust
pub fn active_file(&self) -> Option<&String> {
    if self.is_copy_active() {              // active_variant == Some("copy")
        self.variant_file.as_ref().or(self.file.as_ref())  // 副本优先，缺失时兜底原文件
    } else {
        self.file.as_ref()                  // 原配置
    }
}
```

所有"读订阅内容"的路径统一走它，这是形态切换能一处生效的根本保证：

- `config/profiles.rs current_mapping()`：主页当前配置
- `config/config.rs read_profile_mapping()`：端口代理订阅
- `cmd/profile.rs read_profile_file()` / `view_profile()`：节点页代理组、查看/编辑页
- `cmd/save_profile.rs save_profile_file()`：编辑保存也写回当前形态文件（否则会出现"编辑默认规则却改到原配置"的错位）

副本由 `build_nodes_snapshot()` 从原配置提取 `proxies` + `proxy-providers` 生成，**并合并 proxies seq 覆盖层**，保证副本节点与用户当前编辑结果一致。remote 订阅更新成功后调用 `refresh_variant_snapshot()` 重建副本，保证两形态节点同源。

### 命令与刷新分流

后端四个命令：

- `profile_has_rules(index) -> bool`：只读原始文件，判断 `rules` 是否非空；不合并 rules seq 增强层。供前端决定是否显示「开启双模式」入口。
- `convert_to_dual_mode(index)`：建立节点副本并写入 `variant_file`，要求订阅自带规则。**开启时默认停在原配置形态**（`active_variant = None`），开启动作本身不切换当前生效配置。
- `switch_dual_mode(index)`：在 `None`（原配置）与 `Some("copy")`（副本）之间切换 `active_variant`。
- `disable_dual_mode(index)`：**关闭双模式**。删除 `<uid>.nodes.yaml` 副本文件，并把 `variant_file` / `active_variant` 两个字段都显式清空为 `None`。若当前停在副本形态，关闭后 `active_file()` 自动回退到原配置文件，即"回到原配置（带规则）"。要求订阅已开启双模式。

**刷新分流机制（重要）**：双模式是**订阅配置自身**的属性，与"当前正在使用哪个订阅"（`current` / `profiles.current`）无关。命令层用 `profile_affects_runtime(&profiles, &index).await` 判断该订阅是否影响当前运行配置。判断范围包括三类：

1. 该订阅就是当前运行订阅（`current`）；
2. 该订阅是 `current` 的 merge / script / rules / proxies / groups 覆盖层；
3. **该订阅被某个启用中的端口代理选中**（`port_proxies[].subscriptionUid` / `subscriptionUids`）——这类订阅虽非 current，但会被 `read_port_proxy_subscription_configs()` 合成进内核 runtime 配置，形态变化必须重合成，否则节点页端口视图读到的 runtime 代理组仍是旧形态。

分流处理：

| 情况 | 处理 |
|---|---|
| `affects_runtime = true`（含端口代理选中的订阅） | `update_config_forced()` 强制重合成 + `refresh_clash()` 刷新内核 |
| `affects_runtime = false` | 不碰内核（避免误伤运行中的配置） |

**两个分支都会发 `notify_profile_changed(&index)`**：订阅列表据此刷新 `active_variant`、节点页缓存失效后按 `active_file()` 重新解析代理组。`refresh_clash` 事件只 revalidate runtime 类数据（getProxies 等），不含 getProfiles，所以不能替代 `notify_profile_changed`——两者缺一不可。

这条链路是多次踩坑后补上的：早期无条件刷新内核会误伤运行中的配置；后来只通知不重合成，导致"端口代理选中的订阅切换形态后，订阅页显示原配置、节点页端口视图却仍是默认规则组"。现在既按"是否进入内核"精确重合成，又统一发通知保证所有读取点同步。形态本身由 `set_active_variant()` 显式写回，只有切换命令/开启命令/订阅更新恢复三处会改，访问网站等运行时行为不会改变形态。

### 为什么切回原配置 / 关闭双模式曾会"卡死"：`patch!` 宏与 `None`

`patch_item` 依赖 `patch!` 宏按字段逐项覆盖，但它**无法把有值字段写回 `None`**（缺省字段会被跳过）。而"切回原配置"需要把 `active_variant` 从 `Some("copy")` 写回 `None`，"关闭双模式"更要把 `variant_file` 和 `active_variant` **两个字段都清空**。

解决办法是专用方法 `IProfiles::set_active_variant(uid, Option<String>)`：

```rust
pub async fn set_active_variant(&mut self, uid: &str, value: Option<String>) -> Result<()> {
    // 显式赋值，即使 value 为 None 也写回
    ...
    each.active_variant = value;
    ...
}
```

关闭双模式需要同时清空两个字段，用 `IProfiles::clear_dual_mode(uid)`——同样是显式赋值 `each.variant_file = None; each.active_variant = None;` 后 `save_file()`。

`switch_dual_mode()`、`disable_dual_mode()` 和订阅更新后的形态恢复都必须走这些专用方法，不能用 `patch_item`。这是本项目所有"需要把可选字段清空"场景的通用注意点。

### 订阅更新时如何保住用户选择

用户选的形态属于"主动选择"，订阅刷新/更新不应改变它。但 `perform_profile_update()` 会重写订阅 item，存在覆盖字段的风险。

`update_profile()` 的处理是**先记录、后恢复**：

1. 更新前记录 `(variant_file, active_variant)`；
2. 下载写回 + `refresh_variant_snapshot()` 重建副本之后，重新读取当前形态；
3. 若与记录不一致，用 `patch_item`（恢复 `variant_file`）+ `set_active_variant`（恢复 `active_variant`，可为 `None`）显式写回。

这样无论更新走哪条路径（正常 / Clash 代理 / 系统代理），用户选的形态都能保住。

### 节点页代理组为什么会跟着变：`notify_profile_changed`

节点页的代理组有两条完全不同的数据源：

| 订阅 | 代理组来源 |
|---|---|
| 当前使用的订阅 | 内核 runtime 代理组（`getProxies`） |
| 其他订阅（双模式订阅多数属于这种） | 前端读该订阅**当前形态文件**，套默认模板模拟解析 |

对非当前订阅，`switch_dual_mode()` 走的是"只发通知、不碰内核"分支。前端 `app-data-provider` 收到 `notify_profile_changed` 后 invalidate `getProfiles` → `profileItems` 更新 → `loadProfileGroups` 重新读 `active_file()` 并套模板 → 代理组随形态更新。这就是必须补发通知的原因：光改后端字段，节点页的缓存不会可靠失效。

### 前端

- 右键菜单（local / remote 共用同一份 `dualModeMenu`，避免本地配置开了关不掉）：自带规则、未开启双模式的主订阅显示「开启双模式」；**已开启双模式的订阅显示「关闭双模式」**。两者互斥，同一时刻只出现一个。
- 卡片标题行：**仅已开启双模式的订阅**显示两个反向箭头（`SwapHorizRounded`）切换按钮。鼠标悬停有 tooltip：当前是原配置时提示「切换到节点副本（默认规则）」，当前是副本时提示「切换到原配置（带规则）」。按钮在副本形态下高亮为 primary。
- 页内回调 `onDualModeChanged` 只做 `mutateProfiles()` 刷新订阅列表，**不主动碰内核**；内核刷新与否完全由上面的后端分流决定。
- 删除订阅时同时清理 `variant_file` 指向的副本；`get_all_active_files()` 把 `variant_file` 纳入保护集合，避免文件清理误删副本。

### 与"改类型 remote→local"的区别

改类型是单向的"断网固化"：切断更新源、规则原样保留、不能切回。双模式是两个配置并存：订阅类型与 URL 都不变，remote 照常更新，随时一键在"原规则体系"与"默认三态规则"之间来回切换。

### 相关文件

- `src-tauri/src/config/prfitem.rs`（`active_file` / `is_dual_mode` / `is_copy_active`）
- `src-tauri/src/config/profiles.rs`（`set_active_variant` / `clear_dual_mode` / `current_mapping` / `get_all_active_files`）
- `src-tauri/src/config/config.rs`（`read_profile_mapping`）
- `src-tauri/src/feat/profile.rs`（`profile_has_rules` / `build_nodes_snapshot` / `convert_to_dual_mode` / `switch_dual_mode` / `disable_dual_mode` / `refresh_variant_snapshot` / `update_profile` 形态保护）
- `src-tauri/src/cmd/profile.rs`（命令 + 刷新分流 + 通知）
- `src-tauri/src/cmd/save_profile.rs`（保存走 `active_file()`）
- `src/components/profile/profile-item.tsx`、`src/pages/profiles.tsx`（右键入口 + 卡片按钮）
- `src/pages/proxies.tsx`（节点页按形态解析代理组）
- `src/types/global.d.ts`、`src/locales/*/profiles.json`

## 23. 订阅 User-Agent 设置

### 背景：机场凭什么认出客户端

改 UA 之前先厘清"识别"这件事。机场侧（v2board / xboard 等面板，或其前置的 Cloudflare）主要靠三条独立通道判断客户端身份，UA 只是其中最容易改的一条：

| 阶段 | 暴露的信息 | 本项目位置 |
|---|---|---|
| 拉订阅 | `clash-ultra/vX` 明文 User-Agent | `utils/network.rs` |
| 拉订阅 | rustls 的 TLS 握手指纹（JA3/JA4）+ 固定 HTTP 头顺序 | `utils/network.rs build_client()` |
| 测速 / 延迟测试 | `Clash-Ultra-Speed-Test/1.0` / `Clash-Ultra-Delay-Test/1.0` | `feat/clash.rs` |
| 连节点 | Go `crypto/tls` 指纹（未设 `client-fingerprint` 时） | mihomo 内核 |

所以 UA 设置解决的是"明文自报家门"这一项；TLS/HTTP 指纹不是 UA 能覆盖的（见文末边界）。

### 核心机制：UA 优先级链

默认 UA 是 `"clash-ultra/v{}"`，版本号来自 `env!("CARGO_PKG_VERSION")`（`Cargo.toml`，编译期写死）。它会明文出现在每一次订阅请求里。

新增的 `subscription_user_agent` 让全局 UA 可配置，最终生效值按**三级优先级**决定（`utils/network.rs`，构造请求头处）：

```rust
let global_ua = Config::app_config().await.data_arc()
    .subscription_user_agent.clone()
    .filter(|ua| !ua.trim().is_empty());

let effective_ua = user_agent                       // ① 订阅级 UA（编辑订阅单独设置）
    .filter(|ua| !ua.trim().is_empty())
    .or(global_ua)                                  // ② 全局 UA（本次新增的设置项）
    .unwrap_or_else(|| default_ua);                  // ③ 默认 clash-ultra/vX
```

几个原理性要点：

- **订阅级优先于全局**：某个订阅在编辑页单独填过 UA，仍以它为准；全局设置只作为 fallback，不会覆盖订阅级配置。
- **空串 = 未设置**：`.filter(|ua| !ua.trim().is_empty())` 把空白当作未设置，因此"恢复默认"的实现就是把该项清空（写空串），而非写死默认字符串。
- **编译期默认值**：③ 级不落盘，始终用当前版本号的 `env!` 值，所以升级版本后默认 UA 自动跟着变。
- **该 UA 只用于拉订阅**：`build_headers()` 产物进入 `build_client()`，作用于订阅下载请求；内核连节点、测速请求各有自己的 UA，不在本设置范围内。

实现上有一处 Rust 细节：不能在 `or_else` 闭包里 `await`，所以全局配置是**先同步取出 `global_ua`，再用 `or(global_ua)` 组合**。

### 配置存取

- 后端字段：`IVerge.subscription_user_agent: Option<String>`，位于 `config/app_config.rs`；在 `patch_verge()` 里用 `patch!(subscription_user_agent)` 注册，因此前端 `patchVerge({ subscription_user_agent })` 即可保存并落盘。
- 前端类型：`IVergeConfig.subscription_user_agent?: string`（`src/types/global.d.ts`）。
- 保存链路与项目其他应用配置一致：`patchVerge` → 后端 `patch_verge` → `patch!` 写字段 → 配置持久化。

### 前端交互

入口在「设置 → Clash Ultra 高级设置 → 订阅 User-Agent」（「当前配置」下方）。对话框 `components/setting/mods/user-agent-viewer.tsx`：

- **分组下拉框**内置预设：
  - Clash Ultra（默认 / 清空）
  - Clash（Verge Rev、for Windows、for Android、Meta for Android、ClashX、Meta/mihomo）
  - V2Ray（v2rayNG、v2rayN、V2rayU）
  - sing-box（桌面、Android）
  - Browser（Chrome / Firefox / Safari / Edge 的 Win / macOS / Android / iOS）
  - Other（Shadowrocket、Stash）
  - 自定义
- **可编辑文本框**：选预设自动填入对应 UA；手动编辑则把下拉切到"自定义"；重新打开时若当前值匹配某预设会自动选中，否则显示"自定义"。
- **恢复默认**：清空文本框（写空串），回到 ③ 级默认值。
- 预设里的版本号是有代表性的固定值，需要别的版本直接在文本框改。
- 多语言：13 个语言的 `settings.json` 在 `modals.userAgent` 下新增 `defaultOption` / `customOption` / `customGroup` 等文案，并用 `scripts/generate-i18n-keys.mjs` 重新生成 i18n 类型。

### 边界与后续

UA 只是一层"弱指纹"，且是可伪造的字符串。如果把 UA 换成 Chrome，但握手仍是 rustls 的 JA3/JA4、HTTP/2 SETTINGS 仍是 reqwest 默认序列，Cloudflare 一类前置仍然能识别为"非浏览器客户端"。

若后续需要更彻底的伪装，方向是给订阅请求加浏览器式 TLS/HTTP2 指纹（如切换 TLS 后端或用 utls 类库控制 ClientHello），但这属于 HTTP 客户端层改造，与 UA 配置相互独立。

### 相关文件

- `src-tauri/src/config/app_config.rs`（`subscription_user_agent` 字段 + `patch_verge`）
- `src-tauri/src/utils/network.rs`（UA 优先级链 + `build_client`）
- `src/types/global.d.ts`
- `src/components/setting/mods/user-agent-viewer.tsx`
- `src/components/setting/setting-app-advanced.tsx`（入口）
- `src/locales/*/settings.json`

## 24. 默认规则模板内置 DNS 配置

导入的 `local` 配置和**不带规则的 `remote` 订阅**本身没有 `dns:` 段。为了让这类订阅在「DNS 覆写」开关未打开时也有一份完整、可控的 DNS 配置，内置默认规则模板自带了一份 DNS 配置，并与 DNS 覆写（`dns_config.yaml`）的 `dns` 段保持一致。

### 背景与问题

DNS 在本项目有两条来源：

| 来源 | 配置位置 | 生效条件 |
| --- | --- | --- |
| 订阅自带 DNS | 订阅 YAML 的 `dns:` 段 | 订阅文件本身带 dns |
| DNS 覆写 | `dns_config.yaml` 的 `dns` 段 | 「设置 → Clash」的 `enable_dns_settings` 开关打开 |

纯节点 local 配置和无规则 remote 订阅两条都没有：既不带 dns，覆写开关也可能没开，导致运行时配置完全没有 dns 段，DNS 解析全靠内核默认值兜底——不可控。修复方式是把 DNS 配置作为**模板的一部分**随默认规则模板一起注入。

### 机制与优先级

内置 DNS 配置（fake-ip 模式，含 `nameserver` / `proxy-server-nameserver` / `fallback-filter` 等）以共享常量的形式存在于前后端两份内置模板中：

- 前端：`src/utils/default-rule-template.ts` 的 `BUILTIN_DNS_CONFIG`，被 6 个导出模板通过 `${BUILTIN_DNS_CONFIG}` 插值引用（模板编辑器看到的预设即含 dns）。
- 后端：`src-tauri/src/utils/subscription.rs` 的 `DEFAULT_RULE_TEMPLATE` 与 `UNIVERSAL_RECOMMENDED_RULE_TEMPLATE` 两个常量内联同一份 dns 段。

注入发生在 `ensure_default_rule_template_with_template()`（无规则订阅套用默认模板的入口）。三层优先级从高到低：

1. **DNS 覆写开关**（最高）：`enhance/mod.rs` 的 `apply_dns_settings()` 在合成末期执行，开关打开时用 `dns_config.yaml` **强制 `insert` 覆盖** dns。
2. **订阅自带 dns**：模板合并走 `merge_default_rule_template()` 的 `config.entry(key).or_insert(value)`，已有 dns 则保留，不被模板覆盖。
3. **内置 dns 兜底**（最低）：`ensure_builtin_dns()` 从内置推荐模板解析出 dns 段，在套模板后若配置仍无 dns 则补入。

`ensure_builtin_dns()` 这一层专门解决**老用户升级**：已持久化的 `default_rule_template` 是一份旧模板快照（不带 dns），增强时优先用它而非代码里的新模板常量，光更新内置模板常量对老配置无效。兜底层不挑模板来源，内置常量、旧快照、自定义模板都能补齐 dns。

**作用范围**：只对无规则订阅（以及剪贴板导入的占位单组配置，见第 22 章）生效。自带 `rules` 的订阅在 `ensure_default_rule_template_with_template()` 里提前返回，不会被注入 dns，尊重其原有配置。

### 关键代码

| 文件 | 作用 |
| --- | --- |
| `src/utils/default-rule-template.ts` | 前端 6 个内置模板统一插值 `BUILTIN_DNS_CONFIG`，模板编辑器可见 |
| `src-tauri/src/utils/subscription.rs` | 后端两个模板常量内联 dns；`ensure_builtin_dns()` 兜底；4 个相关单元测试 |
| `src-tauri/src/enhance/mod.rs` | `apply_dns_settings()` 在末期强制覆盖，保证 DNS 覆写开关优先级最高 |

### 验证要点

- 剪贴板导入多节点 → 节点页 5 个默认代理组，且运行时配置 `clash-ultra.yaml` 含 `dns:` 段（fake-ip）。
- 老用户配置（保存的旧模板快照无 dns）重新合成后同样补上 dns。
- 订阅自带 dns 时，模板不覆盖其 dns。
- 打开 DNS 覆写开关后，dns 被 `dns_config.yaml` 内容覆盖。
- 单元测试：`cargo test --no-default-features --features ultra-dev subscription::tests`（含 `builtin_templates_contain_dns_config`、`pure_node_profile_gets_dns_with_default_template`、`placeholder_clipboard_profile_gets_dns_with_default_template`、`stale_template_snapshot_still_gets_dns`）。

## 25. 单独添加协议节点（待开发）

> **状态：待开发。** 本章先记录现状与拟议方案，功能实现后需补充实际入口、交互与机制说明。

### 目标

提供一个**手动添加单个节点**的入口：选择协议、填写参数、保存后把节点并入指定订阅配置，而不是只能靠剪贴板批量导入或手工改 YAML。

### 现状

目前**没有**手动表单式的"添加节点"功能，只有两条间接路径：

1. **剪贴板导入节点**（订阅页「从剪贴板导入节点」按钮）
   - 支持单行/多行节点 URI、Base64、完整 YAML、订阅链接。
   - 解析后是**新建一个独立的 local 配置**（`buildClipboardProfileYaml()` → `createProfile()`），自动加入启用池并切换到新配置；不是往已有订阅里追加节点。
   - 代码位置：`src/pages/profiles.tsx`、`src/utils/uri-parser/*`。
2. **编辑配置页直接改 YAML**：`src/components/profile/editor-viewer.tsx` 手工往 `proxies:` 写节点，无表单辅助。

### 可复用基础

- `src/utils/uri-parser/` 已实现 13 种协议的 URI 解析，可直接复用做"URI 粘贴即解析"或作为表单生成的 URI 反向校验：
  `ss`、`ssr`、`vmess`、`vless`、`trojan`、`anytls`、`hysteria`/`hy`、`hysteria2`/`hy2`、`tuic`、`wireguard`/`wg`、`http`/`https`、`socks5`/`socks`。
- `src/pages/profiles.tsx` 的 `buildClipboardProfileYaml()` / `parseClipboardProxyNodes()` 可复用为节点序列化逻辑。
- 配置保存走 `createProfile` / `patchProfile`，落盘由后端处理。

### 待定设计点

开发前需明确以下几点（当前尚未决策）：

- **入口位置**：节点页（按订阅 tab 添加）还是订阅页卡片右键菜单。
- **目标配置**：加入当前订阅、指定订阅，还是允许选择；双模式订阅下写入哪个形态文件（原配置 / `active_file()` 当前形态 / 两者同步）。
- **是否支持编辑/删除已有节点**：只做新增，还是做成完整的节点 CRUD。
- **参数表单范围**：每种协议需要哪些字段（地址、端口、密码、UUID、TLS、传输层、obfs、Reality 参数等），是否提供"高级参数"折叠区。
- **与运行时关系**：添加后是否需要重合成内核 + 刷新，是否沿用双模式章节的 `profile_affects_runtime` 分流规则。
- **多语言**：13 个语言的表单标签与提示文案。

### 开发后需补充

- 实际入口与交互流程。
- 数据写入路径（前端序列化 → 后端命令 → 落盘文件）。
- 刷新/通知机制。
- 相关文件清单与验收要点。


---

## 26. 未绑定订阅的节点预设

### 背景

端口代理模式下，节点页只为"被启用端口代理引用的订阅"显示端口视图，其余启用订阅显示普通订阅视图。这些普通订阅的配置没有加载进内核运行时，因此曾经被设为只读，无法选择节点。为了让用户能提前为这些订阅选好出口，新增"预设节点"能力：点击只记录到订阅自身，等该订阅被激活或绑定到端口代理时再生效。

### 存储与数据流

复用已有字段 **不做 schema 变更**：每个 `PrfItem.selected`（`{ name, now }[]`）本来就是"该订阅 select 组的选择"。前端 `patchProfile(uid, { selected })` 写入任意订阅，后端 `patch_item()` 的 `patch!(each, item, selected)` 落盘。

三种落地场景：

| 场景 | 数据来源 | 选择写入 | 生效路径 |
| --- | --- | --- | --- |
| 当前订阅 / 单个订阅 | 内核运行组 | `persistSelection()` → `current.selected` + 内核 API | 实时；重启由 `restore_current_profile_selected_now()` 静态注入 now |
| 端口代理视图 | 端口级运行组 | `port_proxies[].selected`（端口级组名） | `merge_port_scoped_proxy_groups()` 注入端口组 now |
| 未绑定端口代理的普通订阅 | 订阅文件静态解析 | `profile.selected`（原始组名） | 激活为当前订阅走上面的注入；被端口代理绑定时由订阅预设兜底注入 |

### 后端改动（`config/config.rs`）

- `apply_port_proxies()`：为每个端口代理分别计算两份 selected map：
  - `item_selected_map`：端口代理自己的 `selected`（端口级组名），优先级最高；
  - `subscription_selected_map`：绑定订阅的 `profile.selected`（原始组名/节点名），当端口代理没有独立选择时作为兜底；订阅自身也没有时再退回原 `fallback_selected_map`（当前订阅）。
- `merge_port_scoped_proxy_groups()` / `merge_port_scoped_proxy_group_sequence()` 增加 `subscription_selected_map` 参数。
- `restore_port_scoped_group_now()` 改为返回 `bool`，表示是否命中写入；未命中时用 `subscription_selected_map` 按**原始组名**查预设，并把节点名经 `name_map` 映射到订阅级名称后再校验写入。
- 端口组合并时保留 `raw_name`（从 borrow 改为 owned `String`），因为注入预设需要在改写组名之后继续用它查表。

注意：当前订阅激活路径的 `restore_current_profile_selected_now()` 无需改动——预设存的组名就是原始组名，运行时顶层组名也是原始名，直接匹配。

### 前端改动

- `src/pages/proxies.tsx`：
  - 新增 `presetModeActiveView`：非当前订阅、未绑定端口代理的 `profile` 视图判定。
  - `loadProfileGroups()` 返回前调用 `applySelectedToStaticGroups()`，把该订阅 `selected` 应用到静态组的 `now`，仅处理 select 组、且节点仍在组内。
  - 新增 `handlePresetProxySelected()`：`patchProfile(uid, { selected })` + `queryClient.setQueryData(['getProfiles'])` 同步缓存 + 本地即时更新 `profileGroupsMap`，不调用内核 API。
  - `ProxyGroups` 传 `presetMode` / `onProxySelected`，这类视图不再 `readOnly`。
- `src/components/proxy/proxy-groups.tsx`：
  - 新增 `presetMode` prop；`handleChangeProxy()` 在预设模式下跳过 `handleProxyGroupChange()`（内核 API），只触发 `onProxySelected`。
  - 预设模式放宽可选组类型：静态组 type 是 YAML 的小写 `select` / `url-test` / `fallback`，运行时组是大写 `Selector` / `URLTest` / `Fallback`。

### 验收要点

- 端口代理模式下，未被端口代理引用的订阅 Tab 可点选节点；选择后重新进入该 Tab 仍显示选中态。
- 该订阅激活为当前订阅后，select 组的节点为预设值。
- 该订阅被绑定到端口代理后，端口视图的对应组继承预设节点（端口代理自身若已有独立选择，仍以端口代理为准）。

---

## 27. Trojan 分享链接导入字段修复（TLS + 浏览器指纹）

### 问题

从 v2rayN 等客户端导出的 trojan 分享链接（`trojan://...?security=tls&type=ws&fp=chrome&...`）导入后，节点测速全部显示 Error（502 Bad Gateway），而同样的节点在 v2rayN 里可用。

### 根因（两个独立 bug）

均在 `src/utils/uri-parser/trojan.ts` 的 `URI_Trojan()`：

1. **缺 `tls`**：解析了 `type`/`host`/`path`/`sni`/`alpn`/`skip-cert-verify`，但忽略了 `security=tls` 与 `tls=1`，且 `IProxyTrojanConfig` 类型里根本没有 `tls` 字段。生成的 YAML 缺 `tls: true`，内核用明文 WS 连 443。
2. **fingerprint 字段用错（致命）**：把分享链接的 `fp=chrome` 写进了 `proxy.fingerprint`。新版 mihomo（v1.19.x）里 `fingerprint` 表示 **TLS 证书指纹锁定**，把 "chrome" 当证书指纹会导致连接直接失败，内核日志：
   ```
   `fingerprint` is used for TLS certificate pinning. If you need to specify the browser fingerprint, use `client-fingerprint`
   ```
   正确字段是 **`client-fingerprint`**（vless 解析器已用对）。因为同批节点配置相同，所以"全部 error"。

> 验证方式：用最小 mihomo 配置分别测 `fingerprint: chrome` 与 `client-fingerprint: chrome`。前者 delay 测试报 `An error occurred in the delay test`；后者两个节点均正常（delay 5042ms / 2314ms）。

### 修复

- `src/types/global.d.ts`：`IProxyTrojanConfig` 增加 `tls?: boolean`。
- `src/utils/uri-parser/trojan.ts`：
  - TLS 判定（对齐 vless）：`security` 非 `none` / `tls=1|true` / 出现 reality 参数（`pbk`/`sid`/`public-key`/`short-id`）→ `tls=true`；`insecure`/`allow-insecure` → `skip-cert-verify=true`。
  - 指纹：`fp` / `client-fingerprint` / 值为浏览器名的 `fingerprint` → 一律写 `client-fingerprint`；只有显式给出非浏览器名的 `fingerprint`（真正的证书 pinning）才写 `fingerprint`。

### 注意

该修复只影响**新导入**的节点。此前已导入的节点需要重新从分享链接导入，或手工把 YAML 里的 `fingerprint: chrome` 改为 `client-fingerprint: chrome` 并补 `tls: true`。


---

## 28. 远程订阅支持 HTML 软跳转（Meta / Facebook link shim）

### 问题

从 Meta AI 等聊天工具复制的订阅链接（`https://l.meta.ai/?u=<编码后的真实地址>&h=<hash>`）无法在应用中导入，报 `profile data is neither Clash/Mihomo YAML nor supported node subscription` 或下载超时；但把同一订阅的 YAML 下载下来用 local 导入正常，浏览器打开该链接也能下载。

### 根因（实测确认）

`l.meta.ai` 是 Meta 的 link shim（和 `l.facebook.com/l.php` 同类，`u=` 是目标地址、`h=` 是会话 hash）。它不返回标准 3xx，而是返回 `200 OK` + 216 字节 HTML：

```html
<html><head><meta charset="utf-8" /></head><body>
<script>document.location.replace("https:\/\/8083-....\/HKHC.yaml");</script>
</body></html>
```

响应头还带 `refresh: 1;URL=https://...`。浏览器执行 JS / meta refresh 完成跳转；reqwest 只跟随 3xx，把这段 HTML 当成订阅正文，解析失败。

注意：这与会话 Cookie 无关——实测无 Cookie 经内核代理也能拿到该 HTML。差别纯粹是「客户端是否执行 JS / 处理 refresh 头」。

### 修复

- `src-tauri/src/utils/subscription.rs` 新增：
  - `extract_html_soft_redirect()`：识别 `document/window.location.replace/assign`、`location.href=`、`document.location=`、`meta http-equiv=refresh` 中的目标地址，处理 `\/`、`&amp;` 等转义。
  - `extract_refresh_header_redirect()`：解析 `Refresh` 响应头的 `URL=`。
  - `resolve_soft_redirect()`：相对地址基于当前 URL 解析为绝对地址，只放行 http/https（防 `javascript:` 等危险 scheme）。
  - 配套 2 个单元测试。
- `src-tauri/src/config/prfitem.rs`：
  - 新增 `fetch_remote_with_soft_redirects()`：下载后若检测到软跳转，提取目标地址重新请求，保持同一代理类型 / UA / 证书设置；最多跟随 5 跳，检测自环，超限报错。
  - `from_url()` 改为调用该函数；Header 元数据（subscription-userinfo / Content-Disposition / update-interval 等）取最终响应的值。

### 验证

- `cargo test` 2 个新单测通过；`cargo check` / dev 启动通过。
- 端到端模拟：短链 HTML → 提取 `https://8083-..../HKHC.yaml` → 得到 768 字节含 `proxies` 的合法 YAML。

---

## 29. HTTP/HTTPS 代理节点 TLS 解析修复

### 问题

一个无认证的 HTTP 代理节点（实际是 HTTP over TLS，即 HTTPS 代理）在应用中测速全部 502/Error，但同样配置在 v2rayN 中可用。节点通过全局 proxies 覆盖层注入，配置为 `type: http` + server/port，缺 `tls: true`。

### 根因（实测确认）

对节点地址做原始协议探测：

- 纯 HTTP CONNECT → `HTTP/1.0 400 Bad Request: Client sent an HTTP request to an HTTPS server`
- TLS 包裹后再发 CONNECT → `HTTP/1.0 200 Connection established`

即服务端要求 TLS，但生成的配置里 `type: http` 没有 `tls: true`，mihomo 用明文连 TLS 端口 → 连接被 reset → 测速 502。这与 v2rayN 能用的差异在于 TLS 层处理，不是节点失效或缺认证。

### 修复（`src/utils/uri-parser/http.ts`）

- `URI_HTTP()` 用 `https://` scheme 推断 `tls: true`（`stripUriScheme` 会丢弃 scheme，之前没利用）。
- 默认端口按 scheme 区分：`https` → 443，`http` → 80（之前统一 443）。
- 显式 `?tls=false` 等参数仍可覆盖 scheme 推断。
- 类型 `IProxyHttpConfig` 早有 `tls?` / `sni?` 字段，无需改类型。

### 验证

- 真实解析器输出：`https://host:7137#N` → `{type:http, tls:true}`；`http://...` → 无 tls；`?tls=false` → `tls:false`。
- 端到端：最小 mihomo 配置给该节点加 `tls: true` 后 delay=2547ms、实际访问 Google http=200、无错误日志（加之前 delay 失败、http=000、connection reset）。
- `npx tsc --noEmit` 通过。

### 注意

该修复只影响**新导入**的节点。已存在、手写在 yaml/覆盖层里缺 `tls: true` 的 http(s) 节点，需在 Proxies Editor 中编辑该节点补一行 `tls: true`（保存后走 `profile_affects_runtime` 自动刷新运行时生效），或从 `https://` 分享链接重新导入。

---

## 30. 剪贴板导入订阅链接报"未支持的节点协议"

### 问题

把订阅链接（如 `l.meta.ai/?u=...&h=...`）复制到剪贴板，点"从剪贴板导入"时报"剪贴板中未识别到支持的节点协议"。

### 根因（复现确认）

`onImportNodesFromClipboard` 先识别订阅链接，再尝试完整 YAML，最后才按节点 URI 解析；三者都不中才报错。用真实 `js-yaml` 复现三条判定路径：

- 纯订阅链接 → 识别为订阅链接，走远程导入（正常）。
- `HKHC.yaml` 原文 → 识别为完整配置（`proxyNames=1`，正常）。
- **链接被文本框折行复制（中间插入 `\n`/空格）** → 旧代码 `getClipboardSubscriptionUrl()` 里 `if (/\s/.test(trimmed)) continue` 直接跳过订阅识别，YAML 与节点 URI 也都不中 → 报错。
- **复制到的是 HTML 软跳转页内容而非最终 yaml** → 同样三条都不中 → 报错。

即：yaml 文件本身和纯链接都没问题，报错只发生在剪贴板内容不是"干净的纯链接/纯 yaml"时。长链接（本例 213 字符）极易被折行。

### 修复（`src/pages/profiles.tsx`）

`getClipboardSubscriptionUrl()` 增强：

- 去掉 `if (/\s/.test(trimmed)) continue` 的硬跳过。
- 对每个候选内容，同时检查原文与"去掉全部空白后的 compact 版本"，任一匹配 `^https?://` 且无账号/密码/fragment 即认为是订阅链接。
- 新增 HTML 软跳转兜底：内容含 `<html`/`<meta`/`document.location`/`location.href` 时，提取其中第一个 http(s) 地址作为订阅链接，走远程导入（与后端软跳转处理形成前端补充）。

### 验证

- 从源码抽取改动后的真实函数编译运行：纯链接 / 中间换行 / 中间空格 / 末尾换行 / HTML 软跳转页 5 种输入全部识别为订阅链接。
- `npx tsc --noEmit` 通过；`npx vite build` 通过。

### 补充：URL 编码链接同样导致该报错（第二层根因）

用户重试时发现剪贴板里是**整段 URL 编码**的直链：`https%3A%2F%2F8083-...%2FHKHC.yaml`（从浏览器/聊天窗口复制时被编码）。按修复前的逻辑，`^https?://` 匹配不上编码串，且 http 分支没有 `decodeURIComponent`，于是"未支持的节点协议"再次出现。

`src/pages/profiles.tsx` 的 `getClipboardSubscriptionUrl()` 进一步加固：

- 候选集合在"原文 + 去空白版本"基础上，增加逐层 `decodeURIComponent` 后的各版本（最多 4 层，支持双重编码），每层去重。
- http(s) 分支匹配前先 `replace(/\s+/g, '')` 去掉残留折行空白，返回干净 URL。

验证 8 种输入全部正确：纯直链 / URL 编码 / 编码+换行 / 编码短链 / 双重编码 / `clash://install-config?url=` scheme 均识别为订阅链接；普通文本、带账号密码的 http(s) 节点 URI 不被误判。`tsc --noEmit`、`vite build` 通过。

### 排查要点

剪贴板导入报"未支持的节点协议"时，先看剪贴板**原始字节**（`pbpaste | xxd`）——内容可能是纯链接、折行链接、URL 编码链接、HTML 软跳转页或带前后文字，不同形态对应不同的规范化处理。别只看报错文案就认定是节点协议本身的问题。

---

## 31. 其他协议的同类 TLS / fingerprint 隐患排查

### 背景

HTTP 节点 `https://` scheme 缺 `tls:true`、Trojan `fp=chrome` 误写 `fingerprint` 修复后，逐一审查全部 12 个 URI 解析器，确认哪些协议还有同类隐患。用真实分享链接（esbuild 打包解析器后 node 实测）逐个跑一遍。

### 结论：两类问题的影响范围不同

**第一类「scheme 隐含 TLS 被丢弃」仅 HTTP 协议存在。** 只有 http/https 用 scheme 区分是否走 TLS，`stripUriScheme` 丢弃 scheme 后如果不特意记住就会漏。其他协议的分享链接从不用 scheme 表达 TLS（Trojan/VLESS/VMess 靠 `security=tls`/`tls=tls`，Hysteria/Hysteria2/TUIC/AnyTLS 协议本身强制 TLS），所以不存在这类问题。已在第 29 章修复。

**第二类「浏览器指纹写错字段」在部分协议残留。** 新版 mihomo 中 `client-fingerprint` 表示浏览器 UTLS 指纹（chrome/firefox...），`fingerprint` 表示证书 pinning（hash）。逐协议实测结果：

| 协议 | TLS 识别 | fingerprint 处理 | 状态 |
|---|---|---|---|
| HTTP | https scheme + `?tls=` ✓ | 仅 `fingerprint`（pin） | ✓ |
| SOCKS5 | `?tls=` ✓ | 仅 pin | ✓ |
| Trojan | security/tls/reality ✓ | 已修（第 27 章） | ✓ |
| VLESS | security/tls/reality ✓ | `fp`/`client-fingerprint` → 正确字段 | ✓ |
| **VMess** | `tls:'tls'` ✓ | **实测 `fp=chrome` 被完全丢弃** | ❌ 已修 |
| **AnyTLS** | 协议强制 TLS | **实测 `fingerprint=chrome` 被当证书 pin** | ❌ 已修 |
| Hysteria | 协议强制 QUIC/TLS | `fingerprint` 仅作 pin（无 fp 参数） | ✓ |
| Hysteria2 | 协议强制 QUIC/TLS | `pinSHA256` → fingerprint ✓ | ✓ |
| TUIC | 协议强制 QUIC/TLS | 无 fp 参数 | ✓ |
| SS / SSR / WireGuard | 不适用 | 不适用 | ✓ |

### 修复（src/utils/uri-parser/）

- `vmess.ts`：解析 `fp` / `client-fingerprint` → `client-fingerprint`；显式 `fingerprint` 若为浏览器名则同样映射，若是 hash 才写证书 pin；补 `allowInsecure` / `insecure` → `skip-cert-verify`（原先只认 `verify_cert`）。
- `anytls.ts`：`fingerprint` / `hpkp` 若填的是浏览器名（部分分享链接这么写），改走 `client-fingerprint`，不再误当证书 pin。

### 验证

- 实测修复前后 VMess `fp=chrome`：修复前输出无 `client-fingerprint`，修复后正确输出 `client-fingerprint: chrome`；AnyTLS `fingerprint=chrome` 同理。
- `npx tsc --noEmit`、`npx vite build` 通过。

### 通用结论

分享链接里凡是带 `fp=` 或 `fingerprint=chrome` 这类浏览器指纹的参数，只有 Trojan/VLESS/VMess/AnyTLS 这几种基于 TCP+TLS 的协议需要关心；Hysteria/Hysteria2/TUIC 是 QUIC 协议，`fingerprint` 语义本就是证书 pin，不受影响。

---

## 32. 为什么同一节点的延迟显示比 v2rayN 高

### 现象

同样的测速 URL（`https://www.google.com/generate_204`），节点页显示的延迟比 v2rayN 高很多。

### 根因：两套测速机制口径不同

应用存在两条测速路径（`src/services/delay.ts`）：

- **runtime 节点**（无 profileUid）：走 mihomo 原生 `delayProxyByName()`，即内核 `/proxies/{name}/delay` API。配置了 `unified-delay: true` 时，内核做两次测试消除建连/握手开销，取第二次结果——口径接近 v2rayN。
- **订阅/静态配置节点**（带 profileUid，节点页卡片测速走这条）：走自研 `test_proxy_delay` → 后端 `add_test_listeners()` 动态注入一个 mixed listener → `run_proxy_delay_request()` 用 `reqwest::Client` 经 `http://127.0.0.1:{port}` 发 **HEAD 请求**，计时从发起请求开始。

差异点：

1. **自研路径绕过 unified-delay**：每次测速都是全新 TCP + TLS/Reality 握手（实测 `time_appconnect` 高达 1~5 秒），握手耗时全部计入延迟；v2rayN 与内核原生 API 会先建连再测，规避这部分。
2. **多跳**：reqwest → 本地 listener → 内核 → 节点，比直连多一层本地代理转发。
3. **HEAD 失败 fallback 到 GET 时计时不重置**：`start` 在 HEAD 之前取，若 HEAD 返回 >=500 或失败，再发 GET，最终 `elapsed_ms` 是两次请求之和。
4. **瞬时波动大**：同一节点连续测 `time_total` 在 1.4s / 3.0s / 3.5s / 7.3s 之间跳，延迟显示自然忽高忽低。

### 实测对比（HKHC VLESS Reality 节点，同一 URL）

| 测法 | 结果 |
|---|---|
| curl HEAD 经 mixed listener（应用口径） | 7.36s / 5.49s / 一次 5s 超时 |
| curl GET 经 mixed listener | 1.41s / 3.04s / 3.49s |
| `curl -I -I -I`（复用同一连接三次 HEAD） | 合计 1.36s（约 0.45s/次） |
| mihomo 原生 delay API（unified-delay） | 358ms / 3774ms（波动大） |

结论：延迟高的主因是**自研 listener 路径把每次新建连接的握手时间算进了延迟**，加上该节点本身链路抖动。这不是配置错误，也不是节点速度真的慢那么多——用浏览器/内核原生 API 测会明显更低。

### 可能的改进方向（未实施）

- 让自研路径也做"预热 + 二次测量"：第一次请求建连丢弃，第二次计时，与 unified-delay 对齐。
- 或复用 reqwest Client（当前每个节点测速都新建 Client 和 listener），避免每次握手。
- 或统一走内核原生 delay API，但需要先解决静态配置节点不在 runtime 里的问题（这正是当初引入 listener 方案的原因）。

---

## 33. 修复：节点页延迟比 v2rayN 高（自研测速路径握手开销计入延迟）

### 承接第 32 章

第 32 章只分析原因未改代码。用户反馈"测试再多次也还是这样"，确认不是偶发抖动而是机制问题，遂实施修复。

### 修复（`src-tauri/src/feat/clash.rs` 的 `run_proxy_delay_request()`）

核心思路：让自研测速对齐 v2rayN / mihomo `unified-delay` 的口径——**建连握手不计入延迟，只计时已建立连接上的往返**。

1. **预热建连**：正式计时前，先用同一个 `reqwest::Client` 发一次 HEAD（同 method 最大化 keep-alive 复用），消费响应体使连接归还池。
2. **计时复用**：随后再发 HEAD 计时，命中预热连接，跳过 TCP + TLS/Reality 握手。
3. **预热失败不终止**：预热无论超时还是报错都只记 debug 日志，继续走正式计时（大不了重新握手），不再 `bail!` 直接判定"测速失败"——实测该节点链路抖动时预热约 50% 概率超时，若直接失败会误报。
4. **HEAD→GET fallback 重新计时**：原代码 `start` 在 HEAD 之前取，HEAD 失败后 fallback GET 最终 `elapsed` 是两次请求之和；现在 fallback 前重置 `start`。

### 为什么不用全局共享 Client

测速端口由 `get_free_local_port()` 动态分配，每次测速的 proxy 地址都不同，`reqwest` 连接池按 proxy 目标隔离，全局 Client 无法跨测速复用。因此"单次测速内预热+复用"是该架构下最优解。

### 实测验证（临时内核 + HKHC VLESS Reality 节点，真实 reqwest Client）

| 口径 | 结果 |
|---|---|
| 改动前：每次新建 Client 直接计时 | 5861ms / 2779ms / 超时 / 15193ms |
| 改动后：预热（不计）+ 计时复用 | 预热 6483ms → **计时 339ms**；预热 11145ms → **计时 369ms** |

计时从 3~15 秒降到约 0.3 秒，与 v2rayN 量级一致。预热成功率受节点链路抖动影响，但预热失败已改为降级而非失败。

### 验证

- `cargo check -p clash-ultra` 通过（全 workspace `cargo check` 会因 `service_integration_driver` 的 `standalone` feature gate 报无关错误，用 `-p` 规避）。
- 临时验证 example 用毕已删除。

---

## 34. 修复：编辑节点加的节点在非当前订阅节点页不显示

### 现象

用户在订阅卡片「编辑节点」里给某个**非当前订阅**（本例 Rkjc4YTCzzNb / HKHC.yaml，通过 proxies 增强层 `pcWeZ6hU96O7.yaml` 的 prepend）加了一个 HTTP bringyour 节点。编辑节点面板能看到，但节点页该订阅 Tab 里没有这个节点。用户确认是重新编译运行后发现的（既有配置触发）。

### 根因（真实逻辑复现确认）

- 编辑节点面板 `proxies-editor-viewer.tsx` 只取 `yaml.load(data)?.proxies` → 增强层的节点能看到。
- 节点页非当前订阅走静态解析 `loadProfileGroups()` → `parseProfileGroups()`，**只渲染 `proxy-groups` 里引用的节点**，用 `proxyMap` 把组里的节点名映射成节点项。
- 新加的节点只在 `proxies`（增强层）里，**没有被任何 proxy-group 引用** → 节点页解析结果里完全没有它。
- 正常纯节点/无规则订阅有 `applyDefaultRuleTemplateForDisplay` 生成默认"节点选择"组兜底，但该订阅**有 rules + 有 proxy-groups**，第 197 行 `if (hasRules && !placeholder) return parsed` 直接返回，不生成兜底组 → 孤儿节点漏掉。

复现输出：增强层后节点 = [bringyour, HKHC-VLESS-1000G]，proxy-groups 引用 = [HKHC-VLESS-1000G, DIRECT]，bringyour 未被引用的组 → 节点页不显示。

### 修复（`src/pages/proxies.tsx` 的 `parseProfileGroups()`）

解析出 groups 后，统计所有组引用的节点名；把在 `proxies` 里但未被任何组引用的「孤儿节点」补进第一个 `select`/`Selector` 组；若没有 select 组则新建一个「节点选择」组收纳。

- 只影响节点页静态展示，不改订阅文件、不改内核配置。
- 该订阅将来被激活/绑端口代理时，后端仍按自身逻辑注入节点——本次修复只解决"节点页可见可选"。

### 验证

- 真实逻辑复现：修复前 bringyour 不在任何组；修复后出现在 `HKHC-Proxy` 组（3 个节点）。
- `npx tsc --noEmit`、`npx vite build` 通过。

### 补充：双模式 / 默认规则 / local / 带不带规则的全场景验证

第 34 章修复只针对"带 rules + 自带组 + 增强层孤儿节点"一种情况。为确认不遗漏、不回归，用源码原样函数 + 真实默认规则模板跑遍 12 种组合：

| 场景 | 关键路径 | 结果 |
|---|---|---|
| 带 rules + 自带组 + 增强层孤儿 | 直接返回自带组 → 孤儿补正 | ✔ 孤儿进组 |
| 无 rules（默认规则模式）+ 增强层节点 | 模板 `__ALL_PROXIES__` 展开 → 无孤儿 | ✔ 不误触发 |
| 双模式边车（仅 proxies，无组无 rules） | 模板兜底生成组 | ✔ 全部节点可见 |
| 双模式边车 + 增强层节点 | 模板展开含增强层 | ✔ 不误触发 |
| 带 rules + 自带组无孤儿 | 直接返回 | ✔ 不重复添加（回归） |
| local 带 rules 单组占位（MATCH,节点选择） | 识破占位 → 模板展开 | ✔ |
| 带 rules + url-test 组 + 孤儿 | 补进 select 组而非 url-test | ✔ |
| 空配置 | proxyMap 空 | ✔ 不崩溃 |
| 增强层 delete 组引用的节点 | 幽灵节点保留占位 | ✔ |
| 仅 url-test 组 + 孤儿 | 无 select 组 → 新建"节点选择" | ✔ |
| 自定义 default_rule_template | 模板展开 | ✔ |
| 增强层节点重名 | proxyMap 去重 | ✔ 不重复 |

**12/12 通过。** 关键结论：

1. 孤儿补正只在"带 rules + 自带 proxy-groups"路径下真正生效——其他情况要么模板 `__ALL_PROXIES__` 已覆盖全部节点（无孤儿），要么 `hasRules=false` 走模板兜底。
2. 默认规则模板的多个组（节点选择/自动选择/故障转移）都引用 `__ALL_PROXIES__`，节点出现在多个组是**正常 UI 结构**，不是 bug；断言应按"每节点至少在一组且组内无重复"检验，不能全局去重。
3. 组引用但 proxies 里不存在的节点（proxy-providers / 脚本生成 / 被 delete）由 `toProxyItem({name})` 保留占位，是既有设计，孤儿补正的 `referenced` 集合已包含这些名字，不会误追加。

### 验证方法

从源码原样抽取 `applySequenceLayer` / `expandStringList` / `applyDefaultRuleTemplateForDisplay` / `parseProfileGroups` 等纯函数，配合真实 `UNIVERSAL_RECOMMENDED_RULE_TEMPLATE` 和 js-yaml，esbuild 打包后 node 运行，构造 12 种配置组合断言。`tsc --noEmit`、`vite build` 均通过。本次为验证，未改代码。

---

## 第 35 章：延迟测试路径统一到内核原生 API + "延迟高/超时"根因定位（测速 URL 与节点链路）

### 背景
用户反馈"之前测延迟的问题还是没有解决"，要求换 HKHC-Proxy 下的 http 节点测试。

### 代码改动：Rust 后端测速改用内核原生 delay API
- 文件：`src-tauri/src/feat/clash.rs`
- 原状：`test_proxy_delay_batch`（profileUid 分支，即节点页静态/非激活订阅节点测速）走自研路径——临时 mixed listener + reqwest HEAD/GET。每次新建 TCP+TLS 握手，绕过内核 `unified-delay`，且 listener 频繁 reload 运行时配置会和测速入口互相干扰（前端 `delay.ts` 注释里已记录该历史教训）。
- 改动：新增 `run_core_delay_request(target_name, url, timeout)`，直接调用 `handle::Handle::mihomo().delay_proxy_by_name(target_name, url, timeout_ms)`：
  - 与 runtime 节点、v2rayN 同口径（内核 `unified-delay` 连测两次取第二次，握手不计入延迟）
  - 静态/非激活订阅节点已由 `add_test_listeners` 以临时名 `__ultra_test_proxy_*` 注入内核，可直接被测
  - `delay == 0` 视为超时并 bail；`cargo check -p clash-ultra` 通过，无残留 `run_proxy_delay_request` 引用。
- 效果：Rust 后端与前端无 profileUid 分支（本就走内核 API）口径统一。

### 决定性排查：真正让"延迟高/Error"的是测速 URL + 节点链路，不是测速实现
用独立 mihomo 实例（sidecar 二进制 `target/debug/ultra-mihomo`）+ 真实节点配置，通过内核 delay API 实测：

| 节点 | `http://cp.cloudflare.com/generate_204` | `https://www.google.com/generate_204` |
|---|---|---|
| BY-HTTP（bringyour，tls:true） | 447ms / 849ms（通） | Timeout |
| HKHC-VLESS（Reality，server 162.141.137.164:24443） | Timeout | Timeout |

证据链：
1. 用户 `ultra.yaml` 配置 `default_latency_test: https://www.google.com/generate_204`，前端 `proxy-head.tsx` 用它作为节点页测速 URL 并 `delayManager.setUrl`。
2. sidecar 日志：`dial tcp 162.141.137.164:24443: i/o timeout`；Python socket 直连该 IP 的 24443 和 443 均超时——VLESS 节点服务器本身不可达，任何 URL/实现都救不了。
3. bringyour http 节点：DNS→65.49.70.70，TCP 时通时断、TLS 握手超时；但用 cloudflare URL 经内核 delay API 能测出 447ms/849ms，用 google URL 必 Timeout。
4. 应用日志历史：`delay test success ... delay=2824ms, url=http://cp.cloudflare.com/generate_204`（旧默认值能出结果）；改用 google URL 后全是 `failed to request delay test url: https://www.google.com/generate_204`。

### 结论修正（同日，推翻上面的"URL 不对"结论）
用户指出：bringyour 是挂在 HKHC.yaml 订阅下的节点（`proxies: pcWeZ6hU96O7` 增强层），在 v2rayN 用**同一个** `https://www.google.com/generate_204` 反复测都通，且在应用里实际使用该节点能正常上网——所以 URL 不是原因。重新排查：

- 配置核对：v2rayN 数据库该节点 = protocol http + TLS + fingerprint chrome + allowInsecure false；我们的 YAML = `type: http` + `tls: true`（增强层），早前已修 tls。两边配置实质一致，DNS 稳定（65.49.70.70），排除配置/DNS/URL 差异。
- 内核 delay API 交叉实测（连续 10 次，同一节点同一 google URL）：成功 4 次（252/280/701/277ms）、超时 6 次；失败与成功交替出现。
- 对照组：
  - 关闭 `unified-delay`：8 次里 7 次通（2018/3394/5401/6889/1390/2161/3602ms）——说明 unified-delay 的"连测取第二次"会放大失败率。
  - 带/不带 `client-fingerprint: chrome`：同窗口交替测试成功率均约 50%，指纹不是决定因素。
  - 原始 socket 全新 TCP+TLS：8 次仅 3 次成功——P2P 入口本身时通时断。
  - **v2rayN 自己的 xray 内核 + 它自己生成的配置**：10 次里成功 7 次，失败 3 次且同样 12s 超时；成功耗时 1.8~7.2s。

### 最终定性
- bringyour 是 P2P 动态入口节点，服务端本身 ~50-70% 成功率，v2rayN 也会失败，不是本应用 bug，也不是测速 URL/实现的问题。
- 口径差异：mihomo 内核 delay API 成功时返回 240~280ms（仅连接/握手口径），但经该节点端到端 GET google generate_204 实际要 2~7 秒；用户感知的"延迟高/超时"来自 P2P 链路波动 + 请求真的慢。
- 应用侧代码改动仅保留"测速统一走内核原生 delay API"（口径与 runtime 节点一致，去掉 listener reload 干扰），`cargo check -p clash-ultra` 通过。
- 未改测速 URL（用户显式配置）、未加历史值保留（v2rayN 失败也覆盖，用户已纠正）。

---

## 第 36 章：搬入 v2rayN 内置延迟/测速链接，统一为下拉框选择

### 需求
把 v2rayN 自带的延迟测试链接和测速链接搬过来，两者做成一样的下拉框可选；去掉中文标签前的"默认"二字；选择哪个链接，保存后就用哪个测试。

### v2rayN 内置链接来源
从 v2rayN 7.16.6 程序集（UTF-16LE 字符串）提取：
- 延迟测试（SpeedPingTestUrl 选项）：`https://www.google.com/generate_204`、`https://www.gstatic.com/generate_204`、`https://www.youtube.com/generate_204`、`https://www.googlevideo.com/generate_204`
- 测速（SpeedTestUrl 选项）：cloudflare `__down?bytes=` 10000000 / 50000000 / 99999999；cachefly `1mb/10mb/50mb/100mb.test`

### 实现
- `src/components/setting/mods/misc-viewer.tsx`：
  - 新增 `LATENCY_TEST_PRESETS`（4 项）与 `SPEED_TEST_PRESETS`（7 项，替换原 recommended/cloudflare/cachefly/ovh）。
  - 延迟测试从纯文本框改为「下拉框（Select）+ 文本框」结构，与测速预设下拉框使用完全相同的 Select 样式和宽度（250px）。
  - 下拉选中预设 → URL 写入 `values.defaultLatencyTest` / `values.defaultSpeedTest`；选 `custom` 不改动值，可在下方文本框手填。
  - 新增 `getLatencyTestPresetValue()`，使当前值匹配预设时下拉框正确回显，否则回显 `custom`。
  - onSave 仍写 `default_latency_test` / `default_speed_test`，链路不变：延迟由 `proxy-head.tsx` 读取后 `delayManager.setUrl`；测速由 Rust `resolve_speed_test_urls()` 读取。保存即用所选链接。
- i18n：13 个语言文件 `defaultLatencyTest`/`defaultSpeedTest` 标签去掉"默认"含义（中文→"测试链接"/"测速链接"）；新增 `defaultLatencyTestUrl`；`options.latencyTestPreset`（custom/google/gstatic/youtube/googlevideo）与 `options.speedTestPreset`（custom/cloudflare10/50/99/cachefly1/10/50/100）。运行 `npm run i18n:types` 重新生成 `src/types/generated/i18n-keys.ts`、`i18n-resources.ts`。
- 因 i18n 使用强类型 key，下拉框 MenuItem 用字面量 key 显式列出，不用动态模板字符串。

### 验证
- `npx tsc --noEmit` 通过；`npx vite build --outDir /tmp/clash-ultra-build-check` 通过。
- 保存链路复核：下拉→values→onSave→verge config→`default_latency_test`/`default_speed_test`→前端测速 URL / 后端测速 URL，贯通。

---

## 第 37 章：四个测速设置项标题定稿 + 默认预设链接

### 需求
标题定为「测试链接预设」「测试链接地址」「测速链接预设」「测速链接地址」；默认预设测试链接 `https://www.google.com/generate_204`，默认预设测速链接 `https://cachefly.cachefly.net/10mb.test`。

### 实现
- i18n（13 个语言）：`defaultLatencyTest`→测试链接预设 / Latency Test Preset；`defaultLatencyTestUrl`→测试链接地址 / Latency Test URL；`defaultSpeedTestPreset`→测速链接预设 / Speed Test Preset；`defaultSpeedTest`→测速链接地址 / Speed Test URL。重跑 `npm run i18n:types`（853 keys）。
- `src/components/setting/mods/misc-viewer.tsx`：state 初始值与 `open()` 中的空值回退分别改为 `LATENCY_TEST_PRESETS.google` / `SPEED_TEST_PRESETS.cachefly10`（初始值用 `as string` 避免 as const 字面量类型收窄 state）；测速地址文本框 placeholder 改为 `https://cachefly.cachefly.net/10mb.test`。
- 兜底 URL 统一：
  - `src/components/proxy/proxy-head.tsx`、`src/services/cmds.ts`、`src/services/delay.ts`、`src/components/profile/groups-editor-viewer.tsx`：延迟测试兜底从 `http://cp.cloudflare.com/generate_204` 改为 `https://www.google.com/generate_204`。
  - `src-tauri/src/feat/clash.rs`：`test_proxy_delay_batch` 的 URL 兜底同步改为 google；`DEFAULT_SPEED_TEST_URLS` 由 cloudflare50/cachefly20/ovh 三项改为单项 `https://cachefly.cachefly.net/10mb.test`。
- 保存链路不变：下拉选中写 `values` → onSave 写 `default_latency_test` / `default_speed_test` → 前端 `proxy-head.tsx` / 后端 `resolve_speed_test_urls()` 读取。配置为空时上述兜底生效。

### 验证
- `npx tsc --noEmit` 通过；`npx vite build` 通过；`cargo check -p clash-ultra` 通过。

---

## 第 38 章：节点页多选高亮对齐单选样式（去掉左侧指示条）

### 需求
节点页多选节点的选中反馈不明显；要求背景色与单选节点完全一致，但不显示单选特有的左侧竖条效果。多选主要用于右键批量菜单操作。

### 实现
- `src/components/proxy/proxy-item.tsx`、`src/components/proxy/proxy-item-mini.tsx`：
  - 删除 multiSelected 分支注入的 `width: calc(100% + 3px)` / `marginLeft: -3px` / `borderLeft: 3px solid` / `boxShadow: inset 0 0 0 1px`。
  - `backgroundColor` 由多选的 0.16 / 0.36 改为与单选 `&.Mui-selected` 相同的 0.15 / 0.35（light / dark）。
- `src/pages/_layout/hooks/use-custom-theme.ts`：
  - 默认主题 light / dark 的选中规则组仍包含 `[data-multi-selected="true"]` 以保证背景色一致；在其后追加高优先级覆盖规则，把多选的 `box-shadow` 去掉 `inset 4px 0 0 #12afa0` / `#5ce3d2` 左侧竖条，保留其余阴影。
  - 删除 4 处 `data-multi-selected="true"]::before` 选择器（通用 preset / cyberpunk / manga / glass），使预设主题左侧竖条伪元素不再作用于多选节点；`::after`（ACTIVE 文字/扫光）保留。
- 用户当前配置为 `theme_preset: default` + `theme_mode: dark`，对应新增的 dark 覆盖规则。

### 验证
`npx tsc --noEmit` 与 `npx vite build` 均通过。

---

## 第 39 章：Shift/Ctrl 多选高亮不显示的真正根因（CSS 特异性）

### 现象
第 38 章改完背景色与左侧条后，用户仍反馈"还是不行"。明确场景是用 Shift/Ctrl 多选节点时高亮看不出来。

### 根因
链路本身正确：`proxy-item onClick` 检测 ctrl/meta/shift → `onToggleMultiSelect` → `proxy-render` → `proxy-groups.toggleNodeSelection` → `selectedNodeNames` → `isNodeMultiSelected` → `multiSelected` prop → `data-multi-selected` 属性 + sx 背景。

问题出在 CSS 特异性：
- MUI `ListItemButton` 内置 `&:hover { backgroundColor: palette.action.hover }`（特异性 0,2,0）。
- 单选节点带 `.Mui-selected` class，sx 里用 `&.Mui-selected { bgcolor }`（0,2,0），与 hover 同权重且写在后面，稳定显示。
- 多选节点无 `.Mui-selected` class，之前只靠顶层 `backgroundColor: alpha(0.15/0.35)`（0,1,0）。Shift/Ctrl 点击时鼠标正停在节点上，命中 hover 态，0,1,0 的背景被 0,2,0 的 hover 灰色覆盖 → 高亮消失 → 视觉上"不明显"。
- 所以之前调颜色小数（0.16→0.15）、删 borderLeft、改主题 CSS 常量都无效：要么权重不够，要么 default 主题（isDefaultDesign=true）根本不注入那些常量。

### 实现
`src/components/proxy/proxy-item.tsx`、`src/components/proxy/proxy-item-mini.tsx`：多选分支从顶层 `backgroundColor` 改为高特异性规则：

```ts
...(multiSelected
  ? {
      '&&, &&:hover, &&.Mui-focusVisible': {
        backgroundColor: `${mode === 'light'
          ? alpha(primary.main, 0.15)
          : alpha(primary.main, 0.35)} !important`,
      },
    }
  : { backgroundColor: bgcolor }),
```

`&&`（0,2,0）+ `!important` 压过 MUI 的 hover；同时覆盖 hover 与 focusVisible，保证鼠标停留、键盘聚焦时高亮都在。左侧条仅保留在单选 `&.Mui-selected`，多选依旧没有。

### 验证
- `npx tsc --noEmit` 通过；`pnpm run web:build` 通过。
- 构建产物中确认规则已打包：`"&&, &&:hover, &&.Mui-focusVisible":{backgroundColor:\`... !important\`}`。
- dev server 干净重启（旧 3300 残留进程清理后），Vite HMR 已加载最新代码。

### 教训
MUI 组件（ListItemButton / ButtonBase 等）自带 `:hover` / `.Mui-selected` 背景，特异性 0,2,0。用 sx 顶层单 class 背景（0,1,0）表达"自定义选中态"会被 hover 冲掉。表达选中/高亮态要用高特异性并加 `!important`，且要同时覆盖 `:hover`。调颜色值、改未注入的主题 CSS 常量都解决不了特异性问题。

## 第 40 章：多选高亮仍不显示——真正的压制者是全局 `--ultra-surface` 规则（CDP 实测定案）

### 现象
第 39 章把多选背景提到 `&&`（0,2,0）+ `!important` 后，用户第三次反馈"还是不行"。

### 决定性验证（Chrome DevTools Protocol）
前几次都靠读代码推理，方向反复出错。这次用 CDP 无头 Chrome 打开 dev 页面，动态 import 页面里 Vite 已加载的真实 React / MUI 模块，按源码原样挂载 `ListItemButton`（default + dark 主题），读 `getComputedStyle`：
- `&&` 方案：MULTI 卡片 background = `rgba(21, 28, 26, 0.82)`，与 NORMAL **完全相同**——高亮根本没生效。
- 列出匹配该元素的全部背景规则，找到压制者：
  ```css
  html:not([data-ultra-theme-preset]) .proxy-node-card {
    border-color: var(--ultra-border) !important;
    background: var(--ultra-surface) !important;
    box-shadow: none !important;
  }
  ```
- 特异性计算：这条 = (0,2,1)（`:not` 内属性选择器 + `.proxy-node-card` 两个类 + `html` 一个元素）；我之前用的 `&&` = (0,2,0)。**少一个元素选择器，`!important` 同上时 (0,2,1) 胜出**，所以全局 `var(--ultra-surface)` 覆盖了多选背景。这也解释了为什么 hover 灰色、调颜色值、改主题 CSS 常量都无效——真正的压制者是这条运行时注入的全局规则（不在源码字符串里，来自主题运行时样式）。

### 实现
`src/components/proxy/proxy-item.tsx`、`src/components/proxy/proxy-item-mini.tsx`：把选择器从 `&&` 提到 `&&&`（0,3,0），超过 (0,2,1)：
```ts
'&&&, &&&:hover, &&&.Mui-focusVisible': {
  backgroundColor: `${alpha(primary.main, mode === 'light' ? 0.15 : 0.35)} !important`,
},
```
左侧条仍只保留在单选 `&.Mui-selected`，多选没有。

### 验证（同一 CDP 实验台复测）
- `&&&` 方案：MULTI 卡片 background = `rgba(18, 175, 160, 0.35)`（高亮生效），`borderLeft: 0px none`、`boxShadow: none`（无左侧条）；NORMAL 保持 `rgba(21, 28, 26, 0.82)`。
- `npx tsc --noEmit`、`pnpm run web:build` 通过。

### 教训
1. 特异性必须数准：`html:not([x]) .cls` 是 (0,2,1)，不是 (0,2,0)；`&&` 只有 (0,2,0)，盖不住它，`&&&`（0,3,0）才可以。
2. `background` 简写会连带设 `background-color`；覆盖时要用同级或更高特异性 + `!important`。
3. 样式反复改不好时，别再靠读代码猜——用 CDP 实测 `getComputedStyle` + 列出匹配规则（`CSSStyleDeclaration`/`document.styleSheets`），一条命令就能定位真正压制者。运行时注入的全局 CSS 可能不在源码字符串里，光 grep 源码找不到。

---

## 第 41 章：多选高亮有颜色但与单选颜色不一致（颜色源未统一）

### 现象
第 40 章用 `&&&` 让多选高亮生效后，用户反馈"有颜色了，但是和选择的第一个节点的颜色不一样"。

### 实测定位（CDP）
用 CDP 挂载真实 MUI `ListItemButton`（default+dark），对比单选（`.Mui-selected`）与多选（`data-multi-selected`）节点计算样式：
- 单选背景：`rgba(127, 166, 242, 0.14)`，来源规则 `.proxy-node-card.Mui-selected, [data-selected='true'] { background: var(--ultra-primary-soft) !important }`
- 多选背景：`rgba(18, 175, 160, 0.35)`，来源是 sx 里硬编码的 `alpha(primary.main, 0.35)`

根因：单选走的是设计系统颜色变量 `--ultra-primary-soft`，多选走的是硬编码 alpha——两者根本不是同一个颜色源。而且真正压制节点卡片样式的全局 CSS 在 `src/assets/styles/design-system.scss`（第 432-451 行），不是之前一直在改的 `use-custom-theme.ts`。

### 实现
`src/components/proxy/proxy-item.tsx`、`proxy-item-mini.tsx`：多选背景改用与单选同源的设计系统变量，保留 `&&&` 高特异性与 fallback：
```ts
'&&&, &&&:hover, &&&.Mui-focusVisible': {
  backgroundColor:
    'var(--ultra-primary-soft, ' +
    (mode === 'light' ? alpha(primary.main, 0.15) : alpha(primary.main, 0.35)) +
    ') !important',
},
```
- default 主题：`--ultra-primary-soft` 由 `applyDefaultDesignTokens` 按 light/dark 注入（design-system.ts:104），多选与单选天然同色。
- 其他 preset 主题：use-custom-theme.ts 里 `html[data-ultra-theme-preset] .proxy-node-card[data-multi-selected]` 已把多选/单选合并设成同色，特异性更高会覆盖 sx，不受影响。
- fallback 保证变量缺失时仍有合理高亮。

### 验证（CDP 复测）
- 单选：`rgba(127, 166, 242, 0.14)` + 左侧条（`inset 3px` + `border-left 3px`）——保持原样。
- 多选：`rgba(127, 166, 242, 0.14)` + 无左侧条（`boxShadow:none`、`borderLeft:0px none`）——颜色与单选一致，无左侧条。
- `npx tsc --noEmit`、`pnpm run web:build` 通过。

### 教训
"自定义选中态"要和用户已有的选中态视觉一致时，不要自己硬编码颜色值，要找到并**复用同一个颜色源**（此处是 CSS 变量 `--ultra-primary-soft`）。全局样式压制可能来自多个文件（这里真正的压制者是 `design-system.scss`，而非 `use-custom-theme.ts`），定位时先用 CDP 列出匹配元素的全部 CSS 规则及其来源，别在错误的文件里反复改。

---

## 第 42 章：节点排序新增"按速度排序"

### 需求
节点页顶部的排序按钮（原本 默认→延迟→名称 三态循环）增加"按速度排序"，测速后可按下载速度排列节点。

### 实现
排序类型 `ProxySortType` 从 `0|1|2` 扩展为 `0|1|2|3`（3=speed），保持 1=延迟、2=名称 不变以兼容已持久化状态。

`src/components/proxy/use-filter-sort.ts`：
- 导入 `speedManager`；`sortProxies` 增加 `sortType === 3` 分支，按 `speedManager.getSpeedUpdate(name, group)?.speedBps` 降序。
- 分类：`[0,-speed]` 有效速度降序 → `[1,0]` 测试中(-2) → `[2,0]` 未测/-1/缓存过期 → `[3,0]` 失败(-3)；同类内按名称稳定排序。

`src/components/proxy/proxy-head.tsx`：
- 排序按钮循环 `%3` → `%4`，图标 0=Sort/1=AccessTime/2=SortByAlpha/3=Speed(SpeedRounded)。
- title 数组增加 `sortSpeed`。

响应式重排（速度数据不在 React state，测完需主动触发）：
- 主页面 `proxy-groups.tsx`：批量测速 `handleCheckSpeed` 完成后，若 `sortType===3` 则重设 sortType 触发 renderList 重算（照搬延迟测速的 `finally` 重排模式）。
- 端口页 `src/pages/ports.tsx`：该页复用 ProxyHead 但有独立排序。`PortProxySortType` 删除、改用 `ProxySortType`；排序函数加 speed 分支；`checkPortProxyGroupSpeed` 加 `onDone` 回调，两处调用（portProxy/chainGroup）分别重设各自 headState 触发重排。

i18n：13 语言 `proxies.json` 增加 `sortSpeed` 键（默认/延迟/名称/速度四个提示），重跑 `npm run i18n:types`（854 keys）。

### 验证
- `npx tsc --noEmit`、`pnpm run web:build` 通过。
- 排序算法单元验证：有效速度降序(A 5MB>B 1MB) → 测试中 → 未测 → 失败，结果符合预期。
- dev server HMR 已加载最新代码。

### 说明
单节点测速（`proxy-item` 的 onSpeed）完成后不主动触发整表重排，仅"测速"按钮的批量测速完成后重排；如需单节点测速也即时重排，可后续加 group listener（speedManager 目前无此机制）。

---

## 第 43 章：补齐单节点测速后速度排序自动重排

### 背景
第 42 章速度排序仅在"测速"按钮的批量测速完成后重排（`handleCheckSpeed` 里重设 sortType）。单节点测速（`proxy-item` 的 onSpeed）走 `speedManager.checkSpeed`，不经过该链路，速度更新后列表不重排。

### 实现
`src/services/speed.ts` 照搬 delayManager 的分组通知机制：
- 新增 `groupListenerMap` / `globalListeners` / `pendingGroupUpdates` / `groupFlushScheduled`。
- `scheduleOnNextFrame` + `scheduleGroupFlush` 用下一帧合并同一批 setSpeed 通知（单节点测速、批量测速都收敛为一次）。
- `setSpeed` 末尾调用 `queueGroupNotification(group)`。
- 提供 `setGroupListener/removeGroupListener`（按 group）与 `addGlobalListener/removeGlobalListener`（全局，供复合 key 场景）。

订阅方：
- 主页面 `proxy-groups.tsx`：从 renderList 提取 group name 列表（稳定 key），为每个 group 订阅 speed listener，回调里 `getGroupHeadState(group)?.sortType === 3` 时重设 sortType 触发重排。effect 依赖稳定的 group key、getGroupHeadState、onHeadState（setHeadState 为 useCallback([])）。
- 端口页 `ports.tsx`：headState key 是复合 key（`${portProxyKey}:${name}`），不便按 group 订阅，改用全局 listener；用 ref 追踪最新 portProxy/chainGroup 两套 headStates，回调里遍历所有 `sortType === 3` 的 key 重设。

### 验证
- `npx tsc --noEmit`、`pnpm run web:build` 通过。
- 通知节流机制与 delayManager 完全同构，批量测速多节点 setSpeed 合并为一次重排。

### 说明
延迟排序仍未接入实时 group 通知（useFilterSort hook 未使用，延迟只在批量测速完成后重排），速度排序目前比延迟排序多了"单节点测速即时重排"能力，属增强，不影响既有行为。

---

## 第 44 章：编辑节点弹窗增加"单节点编辑"操作

### 需求
编辑节点弹窗（proxies-editor-viewer）里每个节点原本只有删除/恢复按钮，增加编辑按钮；点击后用**单节点 YAML 可视化编辑**（Monaco），保存后**直接改原节点**（按所在序列替换，不做增量替换，原节点改动仅当前会话有效）。

### 数据流背景
该弹窗管理两份数据：
- `proxyList`：订阅原始节点（`readProfileFile(profileUid)` 读取，不写入增量配置，仅内存）。
- `prependSeq`/`appendSeq`/`deleteSeq`：增量配置，经序列化 effect dump 成 `currData`，保存时写回 `property` 文件；另有重载 effect 在 `currData`/`visualization` 变化时从 currData load 回三个序列。

### 实现
新建 `src/components/profile/proxy-yaml-editor.tsx`：Dialog + Monaco（language=yaml），`open` 时 `yaml.dump(proxy,{forceQuotes:true})` 初始化，`handleSave` 用 `yaml.load` 解析并校验 `name`/`type` 非空，回调 `onSave(proxy)`。校验失败提示 `profiles.modals.proxiesEditor.invalidNode`。

`src/components/profile/proxy-item.tsx`：Props 增加可选 `onEdit`，传入时渲染 `EditRounded` 图标按钮（在删除按钮左侧）。三处复用该组件，只有主编辑器传 `onEdit`。

`src/components/profile/proxies-editor-viewer.tsx`：
- 新增 `EditingProxy { source: 'prepend'|'original'|'append'; oldName: string; proxy }` state；用 `oldName` 而非 index 定位（因列表经过搜索过滤，filtered 索引与原数组索引不一致）。
- `renderItem` 三处（prepend/original/append）传 `onEdit` 记录 source + oldName + proxy。
- `handleEditSave(updated)`：按 `oldName` 在对应序列 `map` 替换；若编辑的是已删除(original)节点且改名，同步 `deleteSeq` 里的名字。返回 Fragment 包裹主 Dialog 与 `ProxyYamlEditor`。
- 编辑 original 节点只改 `proxyList`（内存），不落增量配置；编辑 prepend/append 节点经既有序列化 effect 自动写回 currData。

i18n：13 语言 `profiles.json` 增加 `profiles.modals.proxiesEditor.invalidNode`，重跑 `npm run i18n:types`（855 keys）。

### 验证
- `tsc --noEmit`、`web:build` 通过；dev server HMR 已加载新模块（HTTP 200）。
- Node 验证核心逻辑：YAML dump/load 往返保真（含 tls/skip-cert-verify/client-fingerprint 等字段）PASS；按名替换（含改名）PASS；delete 列表改名同步 PASS；缺 name/type 校验拒绝 PASS。
- 纯浏览器 CDP 无法覆盖编辑弹窗（依赖 Tauri IPC 读取配置文件，且 Vite 对未加载源码模块返回 SPA fallback），故核心逻辑用 Node 验证。

### 说明
编辑改名后 prepend/append 的拖拽 id 与 React key 变化会重新挂载，可接受。若编辑时改成与已有节点重名，现有逻辑未做重名校验（与添加节点去重策略不同），属边界情况。

---

## 第 45 章：延迟测试 Timeout / Error 显示判定统一

### 问题
同一节点测速失败，订阅静态节点走后端 `bail!("delay test timed out ...")`，运行时节点走前端 `Promise.race` 超时写 0，两条路径写入的 delay 值不同，导致有时显示 Timeout、有时显示 Error，用户看到的结果不一致。

### 实现
`src/services/delay.ts`：
- 新增 `isTimeoutError(error)`，识别字符串、`Error` 与 `{ message }` 对象里的 `timeout` / `timed out`。
- 单节点测速、批量整体失败、批量单节点异常、订阅静态节点批量结果中带 `error` 的项：命中超时错误一律写 `delay = 0`（显示 `Timeout`），其余写 `1e6`（显示 `Error`）。
- 显示判定集中在一处：
  ```ts
  if (delay === -1) return '-'
  if (delay === -2) return 'testing'
  if (delay === 0 || (delay >= timeout && delay <= 1e5)) return 'Timeout'
  if (delay > 1e5) return 'Error'
  return `${delay}`
  ```
- 后端 `src-tauri/src/feat/clash.rs` 不改：`delay_proxy_by_name` 返回 `delay == 0` 时 `bail!("delay test timed out after {}ms: {url}")`，文案可被前端识别。

### 验证
`npx tsc --noEmit` 通过。订阅静态节点与运行时节点的超时现在统一显示 Timeout。

---

## 第 46 章：剪贴板导入全链路加固（裸节点 / 订阅 / 协议边界）

### 问题
剪贴板里的裸 HTTP 代理端点 `https://host:7137`（无账号密码、无 `#名称`）被当成远程订阅链接下载，日志出现 `failed to fetch remote profile`，节点导不进来。同时发现若干协议解析边界问题。

### 实现
`src/pages/profiles.tsx`：
- 订阅识别统一为：
  - 带 `#名称` 的 http(s) URI → 节点
  - 显式非 80/443 端口、无路径/查询的 `http(s)://host:port` → 节点（新增 `isBareProxyEndpointUrl`）
  - 带账号密码但无路径/查询 → 节点
  - 有路径/查询的普通订阅链接 → 订阅
- 订阅两次下载都失败后新增兜底：剪贴板若夹带节点分享链接，按本地节点导入；兜底解析带 `isSafeNodeCandidate` 过滤，避免把订阅链接解析成伪 HTTP 节点。
- `parseClipboardProxyNodes` 统一处理 URI / Clash YAML / sing-box JSON / Base64 / URL 编码 / 软跳转。

`src/utils/uri-parser/`：
- `helpers.ts`：端口统一做 1–65535 校验，非法端口回退协议默认值；`[IPv6]` 去方括号。
- `ss.ts` / `ssr.ts`：手动切分 host:port 时也去掉 IPv6 方括号。
- `socks.ts`：无端口默认 1080（原来是 443）。
- `vmess.ts`：`transportHost` 只在看起来像 JSON 时才 `JSON.parse`，消除无意义告警。

### 验证
- 18/18 协议裸节点样例通过（ss/ssr/vmess/vless/trojan/anytls/hy2/hy/tuic/wireguard/http/https/socks，含 IPv6、非法端口、无端口）。
- 9/9 订阅/节点分类通过（裸节点、认证节点、普通订阅、根路径订阅、带认证订阅、Base64 订阅、URL 编码订阅、clash 软跳转）。
- 多协议混合剪贴板 4 种协议全部识别；Clash YAML、sing-box JSON、完整配置 rules 补全通过。

---

## 第 47 章：节点页“导出到剪贴板”改为分享链接

### 问题
节点页右键“导出到剪贴板”导出的是 YAML 完整配置（`proxies` + `proxy-groups` + `rules`），无法直接贴给别的客户端；期望导出为分享链接，每行一个节点。

### 实现
- 新增 `src/utils/uri-serializer.ts`：把 Clash 节点配置序列化为 ss / ssr / vmess / vless / trojan / anytls / hysteria2 / hysteria / tuic / wireguard / http / socks5 分享链接；WS/gRPC 参数、TLS/ALPN/指纹、认证信息均做 URL 编码。
- `src/components/proxy/proxy-groups.tsx`：移除 `buildExportProfileYaml`，右键导出改为按当前目标（多选导出所选、单选导出该节点）拼接分享链接，换行分隔；提示“已导出 N 个节点链接到剪贴板”。
- 没有通用分享链接格式的协议（direct / ssh / snell / sudoku / mieru / masque 等）跳过，并在提示里显示未导出数量。

### 验证
13 个协议样例导出后再由 `parseUri` 反向解析，类型/名称/server/端口全部通过；`tsc --noEmit` 与 Vite 构建通过。

---

## 第 48 章：无规则订阅的 rules 增强层与默认模板合并

### 问题
无规则订阅的默认规则是运行时注入、不写回订阅文件。给这类订阅“编辑规则”时，rules 增强层会在默认模板之前应用，随后被模板整体覆盖，用户规则不生效；同时 `profile_has_rules` 把增强层算作“自带规则”，加规则后会误出现双模式入口。

### 实现
`src-tauri/src/enhance/seq.rs`：
- 新增 `use_rule_seq`，实现 prepend / append / delete 与默认规则合并：
  - `prepend` / 置顶添加：放默认规则最前面（优先级最高）
  - `append` / 尾部添加：插到第一条 `MATCH` 之前，没有 `MATCH` 则放末尾
  - `delete`：删除默认规则中完全相同的项
- 加 2 个单测。

`src-tauri/src/enhance/mod.rs`：
- `process_profile_items` 先按**原始订阅文件**判断 `original_has_rules`。
- 有原始 rules：保持原有顺序，rules 增强层在增强链前半段应用（脚本可见）。
- 无原始 rules：增强层暂存为 `pending_rules_seq`，先 `ensure_default_rule_template_with_template` 注入默认模板，再 `use_rule_seq` 合并。

`src-tauri/src/feat/profile.rs`：
- `profile_has_rules()` 改为只读原始文件，不再 `apply_seq_override` 合并 rules seq。

### 边界说明
- 默认模板（`default_rule_template` / `default_rule_template_extra_rules`）**不会被修改**；`delete` 只作用于本次运行时配置。
- 添加规则后仍然注入默认模板，用户规则按上述语义合并进去。
- 实测“有效节点”订阅：`prepend` 两条 linux.do 规则位于最终配置最前，默认 26 条规则紧随其后，目标代理组 `linuxdo` 存在，`clash-ultra-check.yaml` 与运行配置一致。

### 验证
`cargo test -p clash-ultra enhance::seq` 5/5 通过；`cargo check -p clash-ultra` 通过。

---

## 第 49 章：新增代理组抽屉支持从剪贴板导入裸节点

### 需求
节点页“新增代理组”抽屉增加“从剪贴板导入”，与订阅页类似，但**只能导入裸节点，不能导入订阅链接**。

### 实现
- 新增 `src/utils/clipboard-bare-nodes.ts`：`parseClipboardBareNodes(text, usedNames)` 只接受裸节点分享链接（含 Base64 裸节点列表、裸 http(s) 端点），拒绝普通订阅 URL、URL 编码订阅、Base64 订阅、`clash://install-config` 软跳转、HTML 软跳转；按配置指纹去重、重名自动加序号。
- `src/components/proxy/proxy-group-builder-drawer.tsx`：
  - 新增 `proxiesUid` prop，抽屉左侧增加“从剪贴板导入”按钮。
  - 导入的节点先加入待保存的新代理组，并暂存为 `importedProxies`。
  - 保存时把仍留在组里的节点写入当前订阅的 proxies 增强层（append），新代理组写入 groups 增强层；导入后又从组中移除的节点不再写入。
  - 不修改原订阅文件。
- `src/components/proxy/proxy-groups.tsx`：透传 `proxiesUid={groupBuilderProfile?.option?.proxies}`。
- 增强层读写统一走 `readProxiesSeqConfig` / `readGroupsSeqConfig` / `buildSeqYaml`。

### 验证
- `npx tsc --noEmit`、Vite 构建通过。
- 裸节点 / 多协议 / Base64 节点列表解析通过；5 类订阅链接全部拒绝。

### 说明
端口代理模式下节点页 Tab 是 `port` 类型，多个端口代理选同一订阅时会显示多个带端口名的 Tab，但它们共用同一个 `profile.uid` 增强层。使用中的订阅现在也能新增代理组，详见第 50 章。

---

## 第 50 章：应用图标视觉尺寸标准化 + 使用中的订阅支持新增代理组

### 需求
1. 应用图标（Dock / 任务栏）比系统其他软件大一点，确认 macOS / Windows 常规图标尺寸后调整为正常视觉大小。
2. 端口代理或系统/TUN 代理正在应用的订阅，节点页该订阅下**要能**点击“新增代理组”（原实现在端口视图下因取不到 profile 而禁用）。

### 常规图标尺寸（确认结果）
- macOS：`.icns` 包含 16/32/64/128/256/512/1024 px，主图 1024×1024；系统会对画布加圆角遮罩，图形内容需留白。
- Windows：`.ico` 包含 16/24/32/48/64/128/256 px；各 DPI 档位对应相同视觉尺寸。
- 本项目保持各文件像素尺寸不变，仅把图形内容缩至原尺寸的 **93%** 并居中，四周增加透明留白，使 Dock / 任务栏中的视觉大小与系统其他应用一致。（先试 100% 偏大、86% 偏小，最终取中间值 93%。）

### 实现
- `src-tauri/icons/`：重新生成 `icon.png`、`128x128.png`、`128x128@2x.png`、`32x32.png`、`StoreLogo.png`、所有 `Square*Logo.png`，以及 `icon.icns` / `icon.ico`；各 PNG 统一 RGBA（color type 6），容器条目完整（ICNS 10 项、ICO 7 项），图形占比一致（例：512×512 图形边界 476×467+18+27）。
- `src/pages/proxies.tsx`：
  - `activeProfileForGroupBuilder` 改为从 `activeView.profile` 取得；`port` 视图同样持有 profile，因此端口代理/系统代理使用中的订阅也能打开“新增代理组”。两种视图指向同一订阅 UID，共用同一份 groups/proxies 增强层。
  - 新增 `groupBuilderAvailableGroups`：端口视图展示的节点名带运行时前缀（`订阅名(端口) - `），传给抽屉前先去掉前缀，避免把带前缀的名字写入增强层造成无效引用。
  - `handleGroupBuilderSaved`：保存后若该订阅正被系统/TUN 代理（`uid === currentProfileUid`）或端口代理（`usedProfileUidSet`）应用，调用 `enhanceProfiles()` 重建运行时配置；非当前订阅仍刷新静态组缓存。
- `src/components/proxy/proxy-groups.tsx`：新增 `groupBuilderAvailableGroups` prop，抽屉优先用它作为可选节点来源。

### 验证
- `pnpm exec tsc --noEmit` 通过。
- 所有图标文件像素尺寸与容器条目数量保持不变，图形留白比例一致。

### 说明
多个端口代理选同一订阅时显示多个带端口名的 Tab，但写入的是同一份增强层；在任一 Tab 新增代理组，其它 Tab 重建运行时后都会看到该组。

---

## 第 51 章：实时链路传输点改为数据包图标

### 需求
首页“实时链路”光束上沿路径运动的传输点由纯圆点改为数据包小图标，使“本机 → 内核 → 节点 → 互联网”的数据流向更直观。

### 实现
- `src/components/home/flux/flux-stage.tsx` 的 `PacketIcon`：保留外圈柔光圆与沿路径运动的 `offsetPath` 动画，把原实心圆点（`circle r=2.6`）替换为等距立方体数据包。
- 尺寸坑：SVG 用 `preserveAspectRatio="none"` 拉伸填充，容器高约 272px / viewBox 高 320（缩放 ≈0.85），首版立方体仅 8×9 单位，渲染后约 6×8 px，看不出形状。改为约 20×20 单位（渲染约 17px），并给三个面加 `strokeWidth=0.8` 的描边勾勒轮廓：
  - 顶面 `M0,-10 L10,-5 L0,0 L-10,-5 Z`，fillOpacity 1；
  - 正面 `M-10,-5 L0,0 L0,10 L-10,5 Z`，fillOpacity 0.72；
  - 侧面 `M0,0 L10,-5 L10,5 L0,10 Z`，fillOpacity 0.46；
  - 柔光圆半径同步放大到 `r=15`。
- 三个面使用不同透明度形成立体感；颜色仍沿光束渐变末端的 `accent`，与节点配色一致。运动时长、延迟、暂停/减弱动画逻辑不变。

### 迭代
- 首版等距立方体被用户评价“太丑”，改为信封图标。
- 第二版填充信封“一点都不清晰”：信体 / 翻盖三角 / 折线全用同一 `accent`，0.9 填充上叠 0.5 同色三角再描同色线，叠完是纯色块，内部细节糊掉。
- 最终改为**线框信封**：淡填充信体（`-12,-8` 起 24×16，rx 2.5，fillOpacity 0.2）+ 加粗描边 `strokeWidth=1.8` + V 形翻盖线（`M-12,-7 L0,2.5 L12,-7`），整体 `fill="none"` 仅信体重填淡色。明暗主题下线条与填充对比清晰。柔光圆 `r=15` 保留。

### 验证
- `pnpm exec tsc --noEmit`、`pnpm run web:build` 通过。

---

## 第 52 章：MCP Server：只读查询与有限控制

> **状态：P0 查询、P1 有限控制已在功能分支实现，尚未发布；P2 仍是设计。** Clash Ultra 作为 MCP Server，让本机 AI 客户端查询代理状态；不做 MCP Client。第一版的验收目标是：用户主动开启后，客户端可以列出订阅、辨认当前订阅，默认不能改动网络出口。

### 从哪里接入

| 现有代码（相对仓库根目录） | 对设计的约束 |
|---|---|
| `src-tauri/src/utils/resolve/mod.rs`、`src-tauri/src/utils/server.rs` | `resolve_setup_sync → init_embed_server → embed_server` 已经启动 loopback warp 服务。把精确匹配的 `/mcp` 路由与现有 routes 并列；每次请求读取生效配置。不要在设置开关变化时重启监听器，否则会影响单例唤窗、scheme 和 PAC。配置尚未就绪时不放行。 |
| `src-tauri/src/config/app_config.rs`、`src-tauri/src/constants.rs` | 地址取 `http://127.0.0.1:<IVerge::get_singleton_port()>/mcp`。普通构建端口为 33331，启用 `ultra-dev` feature 时为 11233；不能用 mixed-port 或 mihomo 控制器端口。 |
| `src-tauri/src/config/app_config.rs`、`src/types/global.d.ts`、`src/pages/settings.tsx` | `ultra.yaml` 的模型是 `IVerge`，新增非敏感字段要覆盖模板默认值、旧文件缺字段和 `patch_config`；同步前端 `IVergeConfig`。设置页展示后端给出的实际端点、开关和凭据操作，不另建一份前端权限状态。 |

建议在 `src-tauri/src/mcp/` 单独放传输适配、工具注册表、权限检查、结果投影和审计。warp 路由不直接分发任意 Tauri 命令。优先验证 Rust SDK `rmcp` 与现有 warp 服务的请求/响应适配，锁定 SDK 和协议版本后再写业务工具；不为接 SDK 新开监听端口。

### P0 工具契约：五个被动读取工具

工具注册表同时生成 `tools/list` 的 JSON Schema 并校验 `tools/call`。下表均为建议的 **MCP 名称**，不是把同名内部返回值原样序列化。输入一律为对象，拒绝未知属性。两个列表支持可选整数 `offset ≥ 0`（默认 0）、`limit = 1..100`（默认 50），返回 `items` 和可空的 `nextOffset`；其他查询工具只接受空对象。

| 工具 | 读取来源 | 返回字段及语义 |
|---|---|---|
| `get_profiles` | `Config::profiles()`，参考 `IProfiles::profiles_preview` | 按配置顺序列出 remote/local 主配置，只返回 `uid, name, isCurrent`。不含 URL、文件路径、扩展配置和请求头。无订阅是空列表。 |
| `get_clash_info` | `cmd::get_clash_info` | 只返回配置中的 `mixed_port, socks_port, port`，不代表端口可达。`ClashInfo` 还含 `server, secret`，两者都不返回。 |
| `get_proxy_mode` | mihomo `get_base_config()` 生效状态（热切换不一定更新生成的 YAML） | 只取 `mode`（rule/global/direct），不返回整份 YAML；没有可用值时返回不可用，不猜默认值。 |
| `get_running_mode` | `cmd::get_running_mode` | 返回内核启动方式 `Service / Sidecar / NotRunning`，不同于上行的流量路由模式。 |
| `list_nodes` | Rust 端 `Handle::mihomo().await.get_proxies()` | 过滤策略组和内置策略，按名称排序后分页，只返回节点名称。不触发测速；内核离线报工具错误，不能伪装成零个节点。 |

暂不暴露 `get_runtime_yaml`、通用系统信息或任意 URL 探测。`cmd::test_delay(url)` 测的是 URL，失败还可能返回 10000，并非指定节点的实测延迟。`test_proxy_delay` 才接收节点名称；它会发起网络请求，应单独评审探测目的地、超时、并发与副作用，不能算被动读取。

### 传输与握手

建议 P0 对齐 [MCP 2025-06-18 Streamable HTTP](https://modelcontextprotocol.io/specification/2025-06-18/basic/transports)，先做无会话、JSON 响应，不提供 SSE 流。旧的 HTTP+SSE 传输不是本期目标。以下流程应以真实客户端验证，而不是只用 HTTP 200 判定兼容：

1. 客户端向 `/mcp` POST JSON-RPC 2.0，带 Bearer、`Content-Type: application/json`，并在 `Accept` 中声明 `application/json` 和 `text/event-stream`。`initialize` 协商版本，返回 `protocolVersion`、`serverInfo` 和仅含 `tools` 的能力声明。
2. 客户端发送无 id 的 `notifications/initialized`，服务端返回 HTTP 202 空体；后续请求携带协商的 `MCP-Protocol-Version`。不支持的版本头返回 400；已认证的 GET 在不提供流时返回 405。
3. `tools/list` 只列当前档位允许的工具；`tools/call` 即便收到客户端缓存的工具名，也必须重新检查权限。成功返回相同 id 和 MCP `result.content`；未知方法用 JSON-RPC `-32601`，无效参数用 `-32602`，内核离线等执行错误用工具结果 `isError: true`，不透传底层错误文本。

### 权限、凭据与审计

- **开关优先。** 建议 `ultra.yaml` 使用 `mcp_enabled: false`、`mcp_permission: read-only`、`mcp_allow_dangerous: false`。旧配置没有这些字段等同关闭，关闭时 `/mcp` 返回 404。单独打开「允许控制」才使用 `control`；主开关关闭再开启会恢复只读。`full` 或危险开关为真均不放行。不再用权限值 `off` 重复表达总开关，任何无法识别的配置都不授权。
- **凭据不进通用配置。** 首次启用时用系统随机源生成 32 字节 token，编码后交付客户端。建议使用系统凭据存储，经专用设置命令复制或轮换；存取失败则保持关闭。不要写入 `ultra.yaml`、通用配置响应、备份、URL 或日志。轮换后旧 token 的下一次请求即失败。
- **HTTP 边界。** 仅绑定 IPv4 loopback；校验 Host 与实际端点一致，P0 面向原生客户端，拒绝非受信的 Origin（403），不配通配 CORS。仅 MCP 路由要求 Bearer，缺失或错误返回 401；限制请求体（建议 64 KiB）并在调用内核前校验参数。
- **最小化输出。** 用独立返回结构按白名单投影，而非序列化内部对象再删除几个键。订阅或节点显示名是外部输入，只作文本；限制长度、处理控制字符及疑似凭据链接。审计限量轮转，只记时间、已知工具名、授权决定、结果类别和耗时，不记录原始参数、请求头、返回体或异常堆栈。

### 写入工具与权限

| 阶段 | 候选工具 | 放行前条件 |
|---|---|---|
| P1：有限写入 | `switch_profile`、`set_mode`、`select_node` | 仅 `control`。切换订阅走 `cmd::patch_profiles_config_by_profile_index(uid)` 并处理 `ValidationOutcome`（含 Busy）；`view_profile` 是打开文件，不是切换。模式限制为枚举，调用 `patch_clash_mode` 后回读；选节点须校验组成员并同步托盘/UI。 |
| P2：单独评审 | 导入订阅、编辑规则或组、重启、删除、还原备份、TUN | 按工具评审网络请求、持久化、系统权限及回滚；破坏性操作需用户在本机确认。先实现有明确 Schema 的窄工具，不提供任意 `patch_clash_config` 转发。Resources 和客户端配置生成不阻塞 P0。 |

在设置 → MCP 打开「允许控制」后，所有持令牌的客户端重新执行 `tools/list` 可看到 21 个工具（不另开节点测试；缓存列表的客户端可重连）。撤销后恢复 12 个；直接调用缓存的写工具也会被拒绝。控制工具不接收 URL、文件路径或任意配置补丁。

| 工具 | `arguments` 示例 | 成功条件 |
|---|---|---|
| `select_node` | `{"group":"手动选择","node":"节点 A"}` | 使用代理页中的实际组名与成员名；回读当前选中项一致。 |
| `switch_profile` | `{"uid":"R1"}` | UID 来自 `get_profiles`；验证通过且当前订阅一致。 |
| `set_mode` | `{"mode":"rule"}` | 仅接受 `rule/global/direct`，按内核实际模式确认，无法生效时报错。 |

### 验收清单

| 场景 | 通过条件 |
|---|---|
| 升级与热开关 | 旧配置启动默认 404；开启后可握手，再关闭后已连接客户端的下一次调用失败。全程单例唤窗、scheme、PAC 行为不变。 |
| 客户端互通 | 用 MCP Inspector 和至少一个支持本地 Streamable HTTP + 自定义 Authorization 的目标客户端走通 `initialize → notifications/initialized → tools/list → tools/call(get_profiles)`；记录客户端版本、协商版本及是否需要桥接，不预设所有桌面客户端原生支持。 |
| 请求与权限 | 缺 token、旧 token、非法 Origin、超大请求体、未知参数分别被拒；只读时直接构造写工具调用也无副作用。两种构建的设置页均显示正确端口。 |
| 数据与故障 | 用带测试凭据的订阅 URL、请求头、控制器 secret 和显示名作样本；响应、错误、审计和备份中不出现 MCP token，响应及审计不泄露样本凭据。覆盖空订阅、跨页、内核离线与正常查询。 |
| 写入阶段回归 | 从 UI 和 MCP 分别切换同一订阅并比对生效状态；忙碌或验证失败不报告成功，切换失败不破坏原有配置。 |

实施顺序：先用固定测试数据打通鉴权和握手，再用真实订阅列表替换桩，最后补齐其余四个读取工具和设置页。P0 的脱敏、权限检查和审计均为发布条件，不能留到写入阶段。通过验收后，再在本章登记实际 SDK 版本、实现文件、客户端配置示例（仅占位符）和测试结果。

### P0 实现与复验

- **入口**：设置页的 **MCP** 区域显示后端实际端点。开启后，点「复制令牌」；客户端选 Streamable HTTP，URL 使用设置页地址，请求头使用 `Authorization: Bearer <复制的令牌>`。不要把令牌放在 URL 中。更换令牌后须更新客户端；关闭开关不影响 PAC 和单例服务。
- **代码**：`src-tauri/src/mcp/mod.rs` 将限长的 warp 请求交给 `rmcp 1.3.0` 的无会话 HTTP 服务；`tools.rs` 定义工具及投影；`auth.rs` 管理开关和系统凭据；设置卡片为 `src/components/setting/setting-mcp.tsx`。Token 只通过原生剪贴板命令交付，不通过配置或 WebView IPC 返回。Linux 需要可用的 Secret Service，不可用时不回退到明文文件。
- **协议验证**：运行 `cargo test --locked -p clash-ultra --lib mcp::`。测试在随机 loopback 端口启动同一条 warp 路由，用真实 rmcp 客户端握手、列出十二个只读工具、分两页读测试订阅，并检查 Host、Origin、Bearer、64 KiB 限制、权限收回与敏感字段。测试还热切换控制权限（12 → 21 → 12），用内存后端调用三个写工具，验证无效参数、执行失败和撤权后缓存调用被拒。测试不操作真实代理、个人订阅或系统凭据。
- **已验证**：macOS 回环环境通过 rmcp 1.3.0 客户端和 MCP Inspector CLI 2.13.0 的只读订阅查询；设置环境变量 `MCP_INSPECTOR_CLI` 指向 Inspector 可执行文件后运行上述测试，即可复验两个客户端。前端类型检查及生产构建通过。
- **尚需手工验收**：在目标桌面客户端记录版本，验证首次配对的系统提示、通过设置页复制令牌、桌面应用重启后重连，以及轮换后旧客户端被拒绝；在 MCP 开关前后验证唤窗和 PAC。SDK 回环与原生存储测试不替代这些发布检查。

### 节点页与端口作用域：实施计划

首批闭环：发现端口与组 → 枚举成员 → 显式测试 → 按结果排序 → 显式切换 → 回读。测试、排序都不隐式切换节点。作用域用订阅 UID 和可选端口 ID 标识，不能用显示名前缀猜测归属。端口级操作不改顶层 mode 或其他端口的 selected。未加载的订阅只允许明确标注的静态操作，不能把预设写入报告为当前已生效。

| 阶段 | 契约及验收 |
|---|---|
| 首批运行视图 | 提供端口发现、组及成员发现；读出已配置选择与内核选择的区别。按组测试仅接受组内成员、固定测试目的地、有并发和超时上限；主动探测须独立授权。结果绑定组、成员及配置版本；过期不切换。返回排序与界面持久化排序分开。 |
| 两端口隔离 | A/B 共用订阅时，选 A 的成员不得改变 B；A 重载后仍保留选中项。写操作重查作用域、成员及权限，失败不得报告成功。 |
| 后续任务 | 下载吞吐测速及其结果排序、运行中端口换绑/链式出口、更多规则类型、应用换绑、启停监听。规则编辑区分共享订阅增强层和端口覆盖层。启停必须核对实际监听；规则解释默认不发请求。 |

### 已实现：按端口和订阅操作节点

MCP 默认关闭。开启后只读有 12 个工具；另开「允许节点延迟测试」为 15 个，另开「允许控制」为 21 个，两者都开为 25 个。客户端在权限变化后重新执行 `tools/list`。

| 权限 | 调用顺序及返回值 |
|---|---|
| 只读 | `list_port_proxies` 返回已配置端口与绑定订阅，不代表实际监听。用返回的 `{profileUid,portId}` 作 `scope` 调用 `list_proxy_groups`；未绑定端口的当前订阅只传 `profileUid`。 |
| 只读 | `list_group_nodes(scope,groupId)` 返回成员、`nodeId`、`revision`、内核选择与保存的选择。可按 `default/name/latency` 排序；延迟为最近已知值，不触发测试，也不更改 UI 排序。 |
| 测试 | `test_group_nodes(scope,groupId,revision,nodeIds?)` 返回 `jobId`。每次最多 64 个成员，并发 4，固定目的地，单项最多等待 5 秒。 |
| 测试 | `get_node_test_job(jobId)` 可分页；成功项按延迟升序，失败项无延迟值。可用 `cancel_node_test(jobId)` 取消。同一时间仅运行一批，只保留最新任务，启动后 10 分钟内可查询。 |
| 控制 | 选定成功结果后，显式调用 `select_group_node(scope,groupId,nodeId,revision)`，仅接受该手动选择组的成员。再用 `list_group_nodes` 核对 `liveSelection` 和 `savedSelection`。 |

所有 ID 取自接口返回，不使用显示名拼接。配置变更导致版本过期时，重新列出成员并按需重测。内核切换与磁盘保存不是一个事务；报告保存失败时应重新读取两种选择。未激活订阅使用独立的离线预设接口（见下）；延迟测试不测下载吞吐。

### 端口规则解释与换绑预览

- `explain_port_route(scope,domain)`：从已生成配置中的端口入口解释规则，可选传入 destinationIp、destinationPort、network（也可只给 destinationIp 而不给域名），不做 DNS、不访问目的地。要求同时传订阅和端口；直连、固定出口、链式出口读取 listener 的 proxy，规则入口按顺序检查 DOMAIN、DOMAIN-SUFFIX、DOMAIN-KEYWORD、单一 DST-PORT、NETWORK、目标 IP-CIDR / IP-CIDR6 和 MATCH。遇到不能静态判断的前置规则即报告 indeterminate，不跳过它猜测后面的 MATCH。响应不包含原始规则、域名或订阅地址，不代表真实流量观测。
- `preview_port_rebind(scope,targetProfileUid)`：只读比较当前绑定和目标订阅，列出换绑前需复核的节点选择、固定出口及链式配置，区分目标订阅是否启用。预览不激活订阅、不修改配置、不重载内核。

### 未激活订阅：离线节点预设

1. 用 `list_profile_presets(profileUid)` 找手动选择组，再传 `groupId` 分页读取显式成员、当前预设和 `revision`。读取使用与端口配置生成相同的本地订阅副本、模板与增强层，不下载 provider，也不把 provider 名当节点。
2. 打开「允许控制」后调用 `set_profile_preset(profileUid,groupId,nodeId,revision)`。只写目标订阅自己的 selected，不启动内核、不改当前订阅或端口。结果 `appliedToCore:false` 表示这是下次使用时的预设；重复列举可回读。
3. 当前订阅和已有启用端口绑定的订阅拒绝离线写入，请改用运行视图。配置成员或原选择变化后须刷新；同名组歧义时拒绝操作。写入失败时不宣称保存成功。

### 内核启动与完整配置重载后的选择恢复

生成文件里的 `now` 不等于实际选中项：关闭内核选择缓存后，冷启动可能仍选组内第一项。恢复依据应是应用自己保存的选择，而非订阅 YAML 的 `now`。启动或完整重载成功后，按生成时的组归属和当前绑定解析选择；同一订阅的端口优先使用各自选择，否则使用生成时映射且仍有效的订阅预设。只向内核实际存在的手动 Selector 写入其成员，最后回读；控制器不可用或回读不符时记录警告，不因节点失效循环重启。测速临时配置修改不主动重放预设。

验收使用独立 mihomo、临时配置和控制套接字，不操作用户正在使用的端口或节点。禁用 store-selected，建立两个成员相同的组，分别设为 REJECT 和 DIRECT；分别验证冷启动与完整重载后的内核实际选择，而不只断言生成的 YAML。macOS ARM64 在仓库根目录可复验（其他 Unix 平台替换内核路径）：

```sh
ULTRA_TEST_MIHOMO="$PWD/src-tauri/sidecar/ultra-mihomo-aarch64-apple-darwin" \
  cargo test --locked -p clash-ultra --lib mcp_restore_two_live_selectors -- --ignored
```

### 节点结果排序

`list_group_nodes` 默认保持内核成员顺序。按名称或延迟排序时可传 `sortOrder: "asc" | "desc"`，默认升序；降序时无有效延迟的节点也始终排最后。排序先于分页，不触发测试、不写节点页偏好、不切换节点。未指定排序字段或使用 `sortBy: "default"` 时不接受 `sortOrder`。

### 将停用端口换绑到另一个订阅

先运行 `preview_port_rebind(scope,targetProfileUid)`，查看目标订阅启用状态、原端口选择与出口引用，并取得本次预览的 `revision`。打开控制权限后，调用 `rebind_disabled_port(scope,targetProfileUid,revision,resetPortOverrides)`。若存在旧组、节点、链式配置或旧版订阅列表，必须显式传 `resetPortOverrides:true` 才会清除这些端口级引用；不清理源订阅本身。仅支持明确停用、且已生成配置中无对应 listener 的端口。端口、目标或预览状态变化需要重新预览。返回 `saved:true,appliedToCore:false` 表示只保存配置；不启用目标订阅、不启动监听、不改系统代理/TUN、不重载。启用中的端口只可预览，不隐式中断连接。

### 节点页排序偏好（控制权限）

`set_group_sort_preference(scope,groupId,revision,sortBy)` 保存节点页排序；取值为 `default`（内核顺序）、`latency`、`name`、`speed`（按已有下载测速结果）。从 `list_group_nodes` 取得版本并回读 `savedUiSort`；null 表示没有共享偏好，界面可回退到本机旧设置。偏好键是订阅 UID、可选端口 ID 和原始运行组名，不使用标签或显示名前缀。节点页切换排序也写同一设置。更改是展示操作，不测速、不切换节点、不重载配置；接口列表自身的 `sortBy/sortOrder` 仍然只影响该次响应。组被重命名视为新组。

隔离验证：`node --experimental-strip-types --test scripts/node-sort-preference.test.mjs`。覆盖同一订阅的两个端口、订阅自身、同名组，以及旧过滤条件保留；后端持久化和工具权限运行 `cargo test --locked -p clash-ultra --lib mcp`。节点页端口标签支持共享偏好，端口管理页的独立卡片不在此范围。

### 端口自己的覆盖规则（配置层）

先用 `get_port_rule_overrides(scope)` 读取端口的有序覆盖列表和 `revision`。开启「允许控制」后用 `set_port_rule_overrides(scope,revision,rules)` 替换整张列表，传空数组清除。规则形如 `{"kind":"DOMAIN-SUFFIX","domain":"example.test","target":"REJECT"}`；支持 DOMAIN / DOMAIN-SUFFIX / DOMAIN-KEYWORD；另外可按目标端口及传输协议分流（见下）。出口可选 DIRECT、REJECT、PORT-DEFAULT（生成时使用该端口首选出口）。每个端口最多 64 条，按顺序首次命中，拒绝重复条件。订阅或端口变化须重新读取。

只保存当前绑定的端口，不改共享订阅文件、顶层规则或同订阅的其他端口；规则模式下下次正常生成并加载配置时，覆盖规则排在订阅规则之前。global/direct 和链式出口不使用这些规则。写入返回 `saved:true,appliedToCore:false`，不会重启内核或更改系统代理/TUN。`explain_port_route` 解释已生成的规则，不把刚保存的列表冒充为实时状态。MCP 换绑时，覆盖列表也计入需要显式确认清理的端口设置。

数据面复验（macOS ARM64，其他平台替换内核路径）：

```sh
ULTRA_TEST_MIHOMO="$PWD/src-tauri/sidecar/ultra-mihomo-aarch64-apple-darwin" cargo test --locked -p clash-ultra --lib mcp_rule_overrides_live_listeners -- --ignored
```

测试通过四个临时 loopback HTTP 代理访问本地 IPv4 和 IPv6 HTTP 服务：同一域名在 A 被拒、在 B 可达；C 按域名关键词、目标端口、TCP 依次判定。D 拒绝规则覆盖的 IPv4 和 IPv6 字面地址；同一请求经 B 不受 C、D 的规则影响。测试不读写真实端口配置。

### 切换单个端口的路由模式

从 `list_port_proxies` 获取 `portRevision`，再调用控制工具 `set_port_route_mode(scope,revision,mode,applyNow)`。mode 只接受 rule/global/direct；与切换内核顶层 mode、系统代理、TUN 无关。链式出口启用时拒绝操作。applyNow:false 只保存；applyNow:true 需要启用中的绑定和已生成的 listener，会让 mihomo **重读完整配置**，可能打断连接。不自动重启内核。仅当新旧配置除目标端口路由及其子规则外一致时允许加载；有其他待生效改动时请在桌面审查配置。保存成功但加载失败时必须分别报告，客户端不得把保存当作流量已切换。

调用示例（标识和版本均取自同一次端口列表）：

```json
{"scope":{"profileUid":"R1","portId":"A"},"revision":"<portRevision>","mode":"direct","applyNow":false}
```

- 只保存成功时返回 `saved:true, appliedToCore:false` 和新的 `portRevision`。之后可用新版本、相同模式和 `applyNow:true` 显式加载。
- 立即加载前会校验候选配置，并比对已生成配置和内核报告的顶层模式、基础监听端口、LAN 与 TUN 开关。若无法证明改动只属于目标端口（例如涉及其他子规则），拒绝加载；不丢弃桌面草稿。内核接受重载时返回 `coreReloadAcknowledged:true, trafficVerified:false`，不会替用户访问任何测试站点。
- 上述 `mcp_rule_overrides_live_listeners` 隔离测试也验证同一个 mihomo 进程中 A 按 rule → direct → global → rule 改变请求结果，B 仍可访问，顶层始终为 rule。这是内核数据面验证；MCP 权限、版本和配置差异检查由 Rust 测试单独覆盖。

### 端口覆盖规则：目标端口、传输协议及域名关键词

同一张有序列表可混用以下条件；首条命中生效，不按规则类型重新分组：
```json
[
  {"kind":"DST-PORT","port":443,"target":"PORT-DEFAULT"},
  {"kind":"NETWORK","network":"udp","target":"REJECT"},
  {"kind":"DOMAIN-KEYWORD","domain":"media","target":"DIRECT"}
]
```
`port` 是目标服务端口（整数 1–65535），不是本地代理监听端口；`network` 为 tcp 或 udp。关键词为 1–253 字节的 ASCII 字母、数字、点或连字符，不区分大小写。不同类型的条件字段不能混用。
`explain_port_route(scope,domain,destinationPort?,network?)` 可传相同连接信息，不发送流量。遇到可能先行命中但缺少必要信息或无法解析的条件时返回 indeterminate，不越过该条件报告后面的 MATCH。端口范围等更复杂的订阅规则不尝试推断。

### 显式切换到一批测速结果中延迟最低的节点

`select_fastest_tested_node(scope,groupId,revision,jobId)` 同时要求「允许节点延迟测试」和「允许控制」。先用 `test_group_nodes` 启动测试，再用 `get_node_test_job` 等到 complete。只有显式调用切换工具才会改变手动选择组；不重复测速，不使用旧的内核延迟历史。测试只包含部分成员时，仅从这批成员中选择。并列时按组内原顺序。
任务被替换、取消、过期、尚未完成、无成功项，或当前组版本不匹配时均不切换。成功返回 jobId、nodeId、latencyMs 及 saved；可用 `list_group_nodes` 回读。此处“最快”只指此次延迟最低，不代表下载速度最高。

### 开发版启动验收（macOS）

Vite 返回 200 只证明前端资源可读。桌面窗口初始化后还应直接检查开发版 loopback 服务（默认端口 11233，不使用系统代理）：`GET /commands/pac` 返回 PAC，未授权的 `POST /mcp` 在 MCP 关闭时返回 404、开启时返回 401，未知路径返回 404。各请求设 5 秒超时，启动稳定后重复一次。不要为了验收开启系统代理或改动真实订阅。

实时端口组操作要求端口已启用、绑定唯一且订阅仍在启用列表。关闭订阅后，即使内核尚未重载、仍报告旧组，也不能用旧端口作用域列组、测速或切换。离线预设和仅保存的端口配置不受此限制。设置页应说明控制授权也允许修改端口绑定、规则与排序；显式热加载可能中断连接。

### 按目标 IP 网段设置端口规则

`set_port_rule_overrides` 接受 `{"kind":"IP-CIDR","cidr":"192.0.2.0/24","target":"REJECT"}`（IPv4）和 `{"kind":"IP-CIDR6","cidr":"2001:db8::/32","target":"DIRECT"}`（IPv6）。必须显式给出前缀长度并使用网络地址；拒绝地址族不符、主机位非零或同一列表内语义重复的网段。生成规则带 `no-resolve`，不会仅为了匹配覆盖规则而发起 DNS；顺序及端口隔离与域名规则一致。

`explain_port_route` 可传 `destinationIp`（单个 IP 字面量，无端口和前缀），不要求同时提供域名；也可以同时提供已知域名和 IP。缺少信息而无法判断前置条件时返回 `indeterminate`，不能用后面的 MATCH 冒充解释。返回值不回显目标地址。本工具只解释已生成的配置，不代表已观测到流量。

### 原生凭据存储：跨进程验收

在已解锁系统凭据库的桌面会话运行 `cargo test --locked -p clash-ultra --test mcp_native_credentials -- --ignored --exact native_rotation_across_processes`。此测试使用生产凭据读写代码，但使用独立服务名和随机账户：父进程创建令牌，子进程冷启动读回并轮换，父进程用空缓存验证旧令牌失效和新令牌可读，最后删除测试条目。测试不读写正式版或开发版账户，不写系统剪贴板，不把令牌放在命令行、环境变量或日志中。若系统弹出授权对话框，须由本机用户决定是否允许。本机 macOS 已通过该跨进程测试并确认条目删除。它验证的是原生存储，不替代桌面客户端配对或 UI 复制验收。

授权开关只接受设置卡片使用的专用命令。普通配置补丁会忽略四个 MCP 授权字段：即使旧页面回写含有旧权限的整份设置，也不能恢复已撤销的控制或测速权限。复制及轮换与开关共用设置锁，操作执行时必须仍为开启状态。

### 用隔离工作区做桌面配对与节点页交叉验收（VS Code 示例）

仓库提供[客户端配置模板](examples/mcp/vscode.mcp.json)与[本地测试订阅](examples/mcp/desktop-acceptance.yaml)。模板不是自动生效的项目配置，不含令牌。请使用独立测试数据，不要在正在承载流量的配置上导入或切换测试订阅。首次配对和信任提示由操作者确认。

1. 新建空工作区，把模板复制为该工作区的 `.vscode/mcp.json`。在 VS Code 命令面板用 `MCP: List Servers` 找到 `clash-ultra-dev`。在 Clash Ultra 设置页确认地址与模板一致（开发版默认 11233）；只开启 MCP，不开启控制或测速。启动服务器时将设置页复制的令牌输入密码框，**不要填进 JSON、聊天消息或验收记录**。
2. 在桌面导入上述本地 YAML，启用该订阅，为它绑定两个不同的空闲 loopback 测试端口 A、B。用 `get_profiles` 确认能看到测试订阅，在节点页确认两个视图均出现。分别通过 `list_port_proxies → list_proxy_groups → list_group_nodes` 记录 A/B 的选中项和 UI 排序；参数使用实际返回的 ID，不从显示名推导。
3. 单独允许测速，刷新工具列表。在 A 的手动组执行 `test_group_nodes`，轮询任务直到完成。它会访问固定外部测试站点；两个 Direct 节点不代表两个不同的公网出口。测试成功或超时均不得改变 A/B 的选中项。只测试 REJECT 时，不应得到可供“切换最快”使用的成功结果。
4. 打开控制权限后，在 A 用 `select_group_node` 切到另一成员，用 `set_group_sort_preference` 改排序；对照节点页与 MCP 回读，B 均不应改变。反向在节点页切换 A，再用 MCP 回读 A/B。重启开发版后重新发现 ID，核对保存的选择、排序和客户端重连。
5. 轮换令牌，不更新客户端保存的输入，发起新的只读工具调用：应被拒绝（不能以缓存的工具列表作为成功证据）。在独立测试客户端清除该输入或使用新的隔离用户数据目录，输入新令牌后重连。关闭 MCP 后新请求应返回 404，PAC 仍可用。完成后关闭客户端、清理测试配置；记录两个应用版本、操作结果及失败位置，不附凭据。

模板与测试订阅的语法检查不代表已用 VS Code 完成以上交互。

**桌面实测（macOS，VS Code 1.125.1）**：上述隔离工作区完成配对后，客户端日志依次出现 `Connection state: Running` 和 `Discovered 12 tools`，无需协议桥接。同一开发版端点不带令牌的 POST 返回 401。此项验证只读工具发现，不代表已通过该客户端执行 `get_profiles` 或节点控制验收。

## 第 53 章：组合订阅（把多个订阅合并为一个大订阅）

### 需求与定位

用户在订阅页新建配置时可选 `combo` 类型，选择多个已有订阅（remote/local/combo）作为成员。组合订阅在创建时把成员订阅的节点合并成一份独立配置，之后可像普通订阅一样被设为当前、启用、绑定端口代理、测速和切换节点。

### 关键设计

- 数据模型：`PrfItem` / `IProfileItem` 新增 `combo_uids: Option<Vec<String>>`，类型枚举新增 `combo`。
- 合成逻辑集中在 `src-tauri/src/utils/combo.rs` 的 `build_combo_mapping()`：
  - 逐个读取成员订阅原始配置的 `proxies` 与 `proxy-providers`；
  - 节点名统一改为「订阅名 - 原节点名」，provider 键同样加前缀，用去重集合避免重名互相覆盖；
  - 不复制 `rules` / `proxy-groups`，交给 enhance 阶段的默认规则模板补齐，`__ALL_PROXIES__` / `__ALL_PROXY_PROVIDERS__` 会展开成合并后的全部节点与 provider。
- 缺失的成员订阅直接跳过；成员全缺失或合成结果为空则报错。
- 创建：`PrfItem::from_combo()` 建立标准的 merge/script/rules/proxies/groups 增强层项，写入合成后的 YAML。
- 更新：`feat/profile.rs::update_profile()` 对 combo 走 `refresh_combo_profile()` 重新合成，不经过网络下载；成员远程订阅更新成功后，通过 `find_combos_referencing()` 级联刷新引用它的组合订阅。
- 编辑成员：编辑 combo 信息时若 `combo_uids` 变化，`patch_profile()` 会重新合成并强制刷新运行时配置。
- 前端：`profile-viewer.tsx` 的 Combo 类型展示成员订阅多选；无 URL 的 combo 在卡片右键菜单提供「更新」；「全部更新」包含 combo。

### 已知边界

- 组合订阅是成员节点的快照，只有主动更新 combo 或成员订阅更新时才会重新合成；成员订阅或节点改名会反映为新的带前缀名称。
- 只合并节点与 provider，不合并成员的规则/代理组，规则统一使用默认规则模板。
