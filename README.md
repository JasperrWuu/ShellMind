# ShellMind · 开发手册

ShellMind 是面向网络运维的 Windows 桌面终端。用户可以在多个设备之间切换、保留断线现场，并让工具在指定的会话之间对照信息。连接由本机 Rust 核心管理。

**连接版 MVP · Windows 开发预览**

[项目进度与接续记录](docs/progress.md) · [开发与验收](docs/delivery.md)

从左栏选择连接方式，或用「新建连接」和标签栏加号选择协议。文本连接各自保留终端画面，右击标签可复制地址、断开或关闭。重连不回放上一条命令。

| 入口 | 当前行为 |
| --- | --- |
| Terminal | Windows PowerShell 或 cmd。Ctrl+Shift+T 打开表单，留空起始目录使用用户主目录 |
| SSH | 密码或本地私钥与可选口令。首次连接须通过可信渠道核对完整指纹，主机密钥变更时阻断 |
| Telnet | 可填用户名、密码，按提示各发送一次，也可在终端手动登录。明文传输，仅在可信环境使用 |
| Serial | 可选 COM1–COM10 和系统检测到的其他串口，默认 9600 波特，可调整数据位、校验、停止位和流控制 |
| RDP | 在应用标签中嵌入 Windows 原生远程桌面控件，可切换标签、全屏、断开和重连 |

勾选「保存为会话」后选择目录。名称留空时，网络会话使用「主机:端口」，本地终端使用程序名，串口使用 COM 端口名。侧栏只显示名称，悬停可查看地址。点击左下角可筛选文件夹，选择「全部会话」恢复完整目录树。

双击保存项或按 Enter 打开，Ctrl+P 按名称或地址搜索所有目录。右键菜单可编辑、重命名、移动、复制地址或删除，删除不会断开正在运行的连接。

配置和 SSH 信任记录存放在当前用户的应用本地数据目录下（默认 `%LOCALAPPDATA%\com.shellmind.desktop\shellmind.db`）。首次启动会将旧库升级到第 2 版，旧程序无法再打开升级后的数据库。需要回退时请在升级前退出程序并备份数据库。

保存会话时，SSH、Telnet、RDP 的密码和 SSH 私钥口令随配置一起保存，由当前 Windows 用户的 DPAPI 加密。私钥只保存路径。旧会话首次重新输入密码后即可复用。编辑时留空保留原凭据，也可输入新值或勾选清除。更改登录目标或认证方式后，原凭据不再沿用。临时连接不保存密码。输入中的密码明文可见，请留意屏幕共享。当前版本未提供主机密钥轮换界面。

## 本地运行

需要 Windows x64、WebView2、MSVC C++ 生成工具与 Windows SDK、Rust stable MSVC 和 Node.js。以下命令分别在仓库根目录执行。

```powershell
npm.cmd --prefix frontend ci
npm.cmd --prefix frontend run desktop
```

**一键构建 Windows 发布版**。先退出正在运行的 ShellMind，再双击仓库根目录的 [Build.cmd](Build.cmd)。它会检查工具和前端依赖，必要时运行 `npm ci`，随后构建前端并编译桌面应用。窗口会保留构建结果，失败时请查看上方报错。命令行可用 `.\Build.cmd --no-pause` 跳过最后的按键等待。

构建成功后，可以只复制 `target/release/ShellMind.exe` 到其他目录运行。发布版已嵌入前端资源，无需复制项目、`dist` 或 `.pdb` 文件，也无需安装 Node.js 和 Rust。运行环境为 Windows x64，需有 WebView2 Runtime。使用 RDP 还需要系统远程桌面控件。

在同一台电脑上使用同一个 Windows 账户，移动 EXE 后仍可读取原来的会话和外观设置。只复制 EXE 到其他电脑或账户不会带走这些数据。SSH 私钥和自定义起始目录需在原路径可用，建议使用绝对路径。

已安装构建依赖时也可手动执行以下命令。

```powershell
npm.cmd --prefix frontend run build
cargo build --release --locked --features custom-protocol
```

退格键在本地终端、SSH 下默认发送 DEL，在 Telnet、串口下发送 BS。设备使用另一种约定时按 Shift+Backspace。

### 外观设置

点击左下角齿轮或按 `Ctrl+,`。更改会立即预览并自动保存在本机。配色方案菜单可切换「亮色」「暗色」，也可点击「新建配色方案」复制当前方案。点击色块选色，或直接修改十六进制色值。恢复默认会保留自定义方案。

在「字体与间距」搜索本机字体，调整字重、字号、行距、字距和终端留白。「游标」支持块、竖线和下划线，闪烁周期越短，闪烁越快。文字高亮作用于本地终端、SSH、Telnet 和串口的显示，不改动复制内容或 RDP 画面。

Windows 构建使用 MSVC C++17 和 Windows SDK。内嵌桌面使用系统 mstscax.dll 和 atl.dll。在交互式 Windows 桌面运行 `cargo test -p shellmind-app create_and_release_control -- --ignored` 可离线验证控件。

运行 `cargo test --workspace --locked` 测试本地终端、回环 SSH/Telnet、串口枚举、RDP 参数与 SQLite。运行 `npm.cmd --prefix frontend test` 检查连接表单。验证范围见[开发与验收](docs/delivery.md)。开发依据包括[外观规范](DESIGN.md)、[离线图册](ShellMind-MVP/index.html)及以下六份专题文档。

## 从哪里开始

| 要解决的问题 | 以哪份文档为准 |
| --- | --- |
| 用户能做什么，哪些页面需要实现 | [01 产品范围与交互](docs/product.md) |
| 窗口如何对齐，颜色、字体、组件状态如何验收 | [ShellMind 连接版 · 外观规范](DESIGN.md) |
| 代码放在哪里，各层可以依赖谁 | [02 系统架构](docs/architecture.md) |
| 连接如何建立、取消、重试，输出如何流动 | [03 会话运行时](docs/runtime.md) |
| 终端、工具和 AI 如何调用单台或多台设备 | [04 会话接口](docs/session-api.md) |
| 保存什么，如何处理 SSH 信任和敏感数据 | [05 数据与安全](docs/data-security.md) |
| 开发顺序、测试用例、性能和发布条件 | [06 开发与验收](docs/delivery.md) |

## 本版做出的取舍

| 关键问题 | 决定 | 如何验证 |
| --- | --- | --- |
| 连接稳定性如何独立于界面 | Rust 持有连接和写入权，xterm.js 持有终端画面。切标签不重连 | 运行两个真实终端，在其中一个持续输出时操作另一个 |
| 用户能否事后分析断线现场 | 保存当前窗口内的旧画面，重连失败仍可复制，旧画面不能向新连接发送输入 | 断线后重试失败，再成功，注入旧回调 |
| 怎样支持未来多设备 Agent | 单会话接口先行，工作区按任务固定一组目标。首版用模拟工具做跨标签只读验证 | 选两台，切到第三台，检查来源与访问范围 |
| 是否提前建设插件平台 | 保留进程内接口，暂缓第三方插件、模型接入和自动化执行 | 不接入外部服务也能完成连接版验收 |

## 文档约定

- **产品约束**包括 Windows 独立应用、Rust 核心、连接稳定、贴合设计稿和多会话扩展能力。已明确的交互按[连接版说明](ShellMind-MVP/05-Spec/MVP.md)执行。视觉以连接版 PNG 和 [tokens.json](ShellMind-MVP/05-Spec/tokens.json) 为准。V4.3 用于了解演进方向。
- **工程默认**是本手册为未明确事项选定的起点，可以据此开工。文中标为“待验证”的技术选择或预算，需要用对应里程碑的结果确认。**后续**内容不纳入连接版发布条件。
- 同一条规则只在所属专题定义。变更时同步修改受影响的接口、验收用例和图稿映射。实现与文档不一致时，记录差异及依据，避免两套行为长期并存。
