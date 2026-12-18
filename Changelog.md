## v2.4.0

### 🚀 功能更新

- 连接页新增「代理」「代理端口」列，源地址/源端口与目的地址/目的端口拆分，列表和详情按统一顺序排列。
- 每个端口代理新增独立「绕过代理」设置，默认填入系统代理的绕过地址。
- 新增代理组与编辑代理组时显示节点上一波测试延迟。
- 右键删除拆分为「从代理组移除」与「从订阅中删除」，编辑、导出、导入全流程保持裸名。

### 🐞 修复问题

- 修复全局模式下端口代理无法打开的问题。
- 修复 anytls / linuxdo 等节点因运行时前缀与裸名不一致导致的测速 error / Unknown。
- 测速支持增强层节点、无 profileUid 时按节点名反查订阅，并兼容去前缀匹配。
- 修复删除增强层节点后界面卡死。
- 恢复开发版端口 8880 / 8881 / 8882 配置。

---

## v1.5.3

### 🐞 修复问题

- 修复 release 构建在未配置 Apple 签名证书时 macOS 打包失败的问题。
- 修复 Linux ARM release 构建本地 service 时缺少交叉编译 linker 的问题。
- 移除 Winget 自动提交步骤，避免未配置 `WINGET_TOKEN` 时导致 release 流程误报失败。
- 修复新 Rust/Clippy 工具链下的 lint 阻塞，确保发布前检查可正常通过。

<details>
<summary><strong> 🚀 优化改进 </strong></summary>

- 优化 Clash Ultra 自有 updater 发布流程，保持 `update.json` 与 `update-proxy.json` 自动生成和上传。
- 确认默认主题为深色模式，并保持应用品牌显示为 Clash Ultra。

</details>
