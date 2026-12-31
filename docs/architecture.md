# 02 · 系统架构

[开发手册](../README.md) / 系统架构

**采用模块化单体，交付一个 Windows 桌面应用。** 业务逻辑与连接在本机运行，界面资源随包发布。无需另开浏览器、部署 Web 站点或启动常驻后台服务。首版面向单用户、单主窗口和多个并发会话。

## 依赖方向

```mermaid
flowchart TD
    UI["Vue 工作区与表单"] --> Bridge["Tauri 桌面入口"]
    Term["xterm.js 终端视图"] --> Bridge
    Bridge --> API["Rust 会话接口"]
    UI --> Assistant["助手 · 本地预览与逐台审核"]
    Assistant -->|读取快照或确认后发送| Term
    Assistant -->|提交问题与预览内容| Agent["Tauri 模型请求"]
    Agent --> Store
    Agent --> Provider["用户配置的 Chat Completions 接口"]
    API --> Catalog["会话目录 · 查找、创建、去重"]
    Catalog --> Driver["单会话任务 · 独占状态和写入"]
    Driver --> IO["ConPTY / SSH / Telnet / Serial"]
    API --> Store["配置与信任记录"]
    Driver --> Store
    Bridge --> RDP["Windows 内嵌远程桌面控件"]
```

箭头表示调用或依赖。桌面入口向核心提供输出通道，事件和字节可沿相反方向返回。助手通过文本会话的视图接口读取 xterm.js 已解析的内容。Rust 核心不引用 Tauri 或 Vue。

### 选型与代价

| 决策 | 理由 | 代价和验证 |
| --- | --- | --- |
| Tauri 2、Windows WebView2、Vue 3、TypeScript、Vite | Rust 直接持有系统资源，前端用本地资源还原图纸 | 跨进程传输需限流。先验证高输出时的交互延迟及安装包的运行时依赖 |
| xterm.js 作为唯一终端模拟器 | 所见、复制与工具提取用同一份解析结果 | 精确屏幕和选区依赖视图。窗口故障不保证恢复画面。无界面运行如有需求再评估独立模拟器 |
| Tokio 调度，每个文本会话一个状态所有者 | 同一连接串行决定写入和关闭，不同设备并行 | 阻塞的 ConPTY 和 SQLite 操作移出异步工作线程。每个任务必须有退出路径 |
| SQLite / rusqlite，本地按用户保存 | 文件夹、配置和信任记录需要事务与唯一性 | 迁移、写入失败及竞争更新必须测试。终端字节不经数据库 |
| 进程内提供业务接口 | 首版验证多设备能力无需额外守护程序或公共端口 | 暂无第三方插件隔离，不能加载不受信代码。外部 SDK 和独立任务引擎留到有实际调用方时 |

桌面选型依据见 [Tauri 架构](https://v2.tauri.app/concept/architecture/) 与 [Windows WebView2](https://v2.tauri.app/reference/webview-versions/)。技术栈作为起点，实际资源指标由 [M0](delivery.md#m0) 确认。

## 计划目录

以下目录在相应里程碑创建。首版用一个 Cargo 工作区、两个 Rust 包和一个前端项目。模块先在包内组织，出现独立发布或复用需求后再拆包。

```text
ShellMind/
├── README.md
├── docs/
├── ShellMind-MVP/              原始交付稿，仅作设计输入
├── Cargo.toml
├── crates/shellmind-core/
│   ├── src/
│   │   ├── api/                命令、返回值、能力、错误与事件
│   │   ├── session/            目录、状态机、队列和取消
│   │   ├── workspace/          跨会话读取、证据来源与权限检查
│   │   ├── protocols/          local、ssh、telnet、serial
│   │   └── storage/            配置、信任、迁移与事务
│   └── tests/                  模拟传输、竞态与存储测试
├── src-tauri/                  shellmind-app，装配运行时与 Windows 能力
│   ├── src/                    IPC、视图桥接、文件选择、RDP 与退出
│   └── capabilities/           限定窗口可用命令
└── frontend/
    └── src/
        ├── bridge/             对应 Rust 契约的唯一 IPC 客户端
        ├── workspace/          目录、标签、搜索、表单、焦点
        ├── terminal/           xterm 实例、输入、输出确认、快照
        └── ui/                 主题、图标、控件和弹层
```

## 状态归谁管理

| 对象 | 唯一权威 | 避免的错误 |
| --- | --- | --- |
| 保存的配置、目录、主机密钥 | SQLite，由 Rust 存储模块访问 | 关闭标签误删配置，重新保存绕开信任检查 |
| 正在运行的会话、尝试、目标、可用能力 | Rust 会话目录与单会话任务 | 把前端的“在线”标记当成写入许可 |
| 标签顺序、当前焦点、表单、菜单 | Vue 工作区 | 切换标签触发重连或让异步操作换目标 |
| 可见字符、回滚历史、选区与滚动位置 | 绑定具体连接尝试的 xterm 实例 | 将字节流复制进响应式状态，或二次解析导致结果不同 |
| 助手引用、草稿、核对状态和本批结果 | 当前窗口的 Vue 组件，按会话号和连接尝试号关联 | 将旧回复交给重连后的设备，或随焦点切换目标 |
| 模型地址、可用模型和 API 密钥 | Rust 仓库模块 | 加载时返回已保存的密钥明文，或把旧密钥交给新地址 |

**组件不得持有协议句柄。** Rust 运行时校验输入目标和序号。助手的人工审核由受信任的桌面前端执行，模型服务没有会话输入接口。视图失效时禁止切换到其他活动标签补数据。

## 协议能力

| 适配器 | 就绪条件 | 专有行为与验证点 |
| --- | --- | --- |
| Local · Windows ConPTY | 子进程已启动，输入输出管道可用 | 支持调整字符尺寸，进程退出需读取尾帧并释放句柄 |
| SSH · 候选 russh | 主机可信、身份验证成功、远端 PTY 与交互 shell 均成功 | 校验、认证、保活、窗口变化分别测试。不能把 TCP 连通视为已登录 |
| Telnet · Tokio TCP | 传输已建立，协议处理可用 | 处理跨块 IAC、转义、选项协商与换行，协商支持后再发尺寸。登录结果由用户判断 |
| Serial · 候选 tokio-serial | 端口打开且参数已应用 | 无远端窗口调整。验证忙、热拔插、流控制和超量输入 |
| RDP · mstscax.dll | 根据控件连接状态更新图形标签 | 原生控件与 WebView2 同属 Wry 容器。切换标签时隐藏，普通菜单只裁切重叠区域。模态弹窗打开时先取帧并释放输入，保持控件可见，待 WebView2 绘制预览与遮罩后再隐藏原生窗口。关闭后按当前物理像素尺寸恢复控件，重绘完成后移除预览 |

协议实现只暴露支持的操作。普通读写、取消和关闭共用约定，SSH 信任挑战、串口枚举、RDP 控件管理各自有明确入口。Telnet 协商参考 [RFC 854](https://www.rfc-editor.org/rfc/rfc854)，SSH 接入先验证 [russh 客户端回调](https://docs.rs/russh/latest/russh/client/trait.Handler.html)。

## 助手与文本会话

### 真实任务

- [AgentStudio](../frontend/src/AgentStudio.vue) 区分真实任务与示例演示。[AgentScope](../frontend/src/AgentScope.vue) 收集接收方、目标、资料和授权，[liveAgent](../frontend/src/liveAgent.ts) 编排模型循环、审批、只读子任务和恢复。[AgentLive](../frontend/src/AgentLive.vue) 显示实际步骤和结果。关闭窗口会结束编排，重启后必须核对检查点。
- Rust [runtime](../src-tauri/src/runtime.rs) 管理任务标识、模型地址、权限模式、连接轮次、预算与取消信号。模型只能请求已定义的工具。模型参数检查、用户确认和资料范围由受信任的前端协调。控制权始终由宿主保留。
- [observe](../src-tauri/src/observe.rs) 在终端输出送到视图前按连接轮次采集，结合 xterm 解析进度判断命令边界。普通输入和自动化共用写入仲裁，底层队列在发送自动化字节前复核撤销令牌。历史写盘和检索在终端渲染路径之外进行。
- [extensions](../src-tauri/src/extensions.rs) 提供本机目录读取、Python 和 MCP 进程及 HTTP 通道。模型不直接持有协议句柄。脚本通过 [SDK](../src-tauri/src/sdk.py) 使用相同的历史和命令接口，执行时拥有当前用户的本机权限。

### 问答与手动审核

1. **本地取样**。[`AgentContext.vue`](../frontend/src/AgentContext.vue) 通过文本会话接口读取最多 8 个会话的最近输出，也可以从助手加号引用一个选区。[`agent.ts`](../frontend/src/agent.ts) 保留本轮编号与会话、连接尝试、输出版本和采集时间的对应关系。切换标签不会改写已添加的引用。
2. **模型请求**。[`AgentPanel.vue`](../frontend/src/AgentPanel.vue) 管理窗口内对话。用户发送问题时，[`src-tauri/src/agent.rs`](../src-tauri/src/agent.rs) 的 `ask_agent` 核对已保存的地址和模型，向兼容 Chat Completions 的接口发送问题、选定内容和有限历史。`load_agent`、`save_agent` 读写模型配置，`stop_agent` 按请求 ID 取消等待。四个入口均不持有协议句柄或订阅设备输出。
3. **审核和下发**。[`AgentReview.vue`](../frontend/src/AgentReview.vue) 将最新回复中标明目标的配置块对应到本轮引用。用户逐台编辑、核对和勾选后，点击确认才会启动 [`agentDeploy.ts`](../frontend/src/agentDeploy.ts)。各目标并行，每台设备通过 [`Session.input`](../frontend/src/terminal.ts) 原有队列逐行发送，结果按设备记录。用户可再读取原目标的最新输出，预览后自行决定是否提交给模型。详见[多会话协作](session-api.md#多会话协作)与[数据边界](data-security.md#助手与模型服务)。

## 演进边界

本期不引入 Workspace 产品层和协议保活。独立后台服务、跨设备事务和自动回滚仍不在当前实现中。不同协议适配器之间始终不互相调用。
