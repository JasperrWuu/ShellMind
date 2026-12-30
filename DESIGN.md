---
name: "ShellMind"
description: "Windows 连接版 MVP · 终端与多会话工作区"
colors:
  paper: "#FAF9F5"
  side: "#F5F4EF"
  ink: "#292824"
  muted: "#6B6860"
  line: "#E5E2DA"
  brand: "#C96442"
  accent: "#A54726"
  selected: "#F7E7DF"
  green: "#287A59"
  red: "#B73D3D"
  warn: "#8B5E16"
  white: "#FFFEFA"
  border: "#C7C3B9"
  pressed: "#80351E"
  hover: "#ECEAE3"
  errorBg: "#FBEDE9"
  warnBg: "#FBF2DF"
  goodBg: "#E6F3EB"
  disabled: "#EAE8E1"
  disabledInk: "#8D8A81"
  thumb: "#AAA69B"
  accent-hover: "#963B1F"
  search-border: "#D8D6CC"
  overlay-border: "#DCD8CE"
typography:
  body:
    fontFamily: "Segoe UI Variable, Inter, Microsoft YaHei UI, Noto Sans CJK SC, sans-serif"
    fontSize: "14px"
    fontWeight: 400
  label:
    fontFamily: "Segoe UI Variable, Inter, Microsoft YaHei UI, Noto Sans CJK SC, sans-serif"
    fontSize: "14px"
    fontWeight: 500
  heading:
    fontFamily: "Segoe UI Variable, Inter, Microsoft YaHei UI, Noto Sans CJK SC, sans-serif"
    fontSize: "17px"
    fontWeight: 500
  status:
    fontFamily: "Segoe UI Variable, Inter, Microsoft YaHei UI, Noto Sans CJK SC, sans-serif"
    fontSize: "12px"
    fontWeight: 400
  terminal:
    fontFamily: "Cascadia Mono, Consolas, Liberation Mono, monospace"
    fontSize: "14px"
    fontWeight: 400
    lineHeight: 1.5
rounded:
  selected: "5px"
  control: "6px"
  menu: "9px"
  dialog: "12px"
spacing:
  space-4: "4px"
  space-8: "8px"
  space-12: "12px"
  space-16: "16px"
  space-24: "24px"
  space-32: "32px"
components:
  button-primary:
    backgroundColor: "{colors.accent}"
    textColor: "{colors.white}"
    rounded: "{rounded.control}"
    height: "34px"
  button-secondary:
    backgroundColor: "{colors.white}"
    textColor: "{colors.ink}"
    rounded: "{rounded.control}"
    height: "34px"
  button-danger:
    backgroundColor: "{colors.red}"
    textColor: "{colors.white}"
    rounded: "{rounded.control}"
    height: "34px"
  input:
    backgroundColor: "{colors.white}"
    textColor: "{colors.ink}"
    rounded: "{rounded.control}"
    height: "34px"
  session-selected:
    backgroundColor: "{colors.selected}"
    textColor: "{colors.accent}"
    rounded: "{rounded.selected}"
    height: "32px"
  tab-active:
    backgroundColor: "{colors.paper}"
    textColor: "{colors.ink}"
    width: "136px"
    height: "32px"
---

# Design System: ShellMind 连接版

## Overview

**Creative North Star: "ShellMind 连接版"**

用户切换设备时，第一眼要认出正在操作的设备，第二眼能找到光标和最近的输出。保留紧凑的桌面编辑器布局，用暖白底色、细分隔线和少量陶土色标明操作位置。终端占据连续、安静的阅读区。

这是 Windows 桌面操作界面（Operate）。以 [W05 已连接](ShellMind-MVP/02-Screens/W05-Connected.png) 为日常工作的基准，用 W08 检查多标签密度。后续功能只改变所属区域，避免挤动标题栏、目录栏和终端的基准线。

**Key Characteristics:**

- 猫形标志保留原稿，标题搜索沿全窗居中。
- 左栏先连接方式，后已保存会话，底部单独显示目录。
- 等宽标签、常规字重、紧凑行距。活动、悬停、键盘焦点和设备状态各有独立标识。

![W05 已连接，左侧为保存的设备，右侧为唯一终端画面](ShellMind-MVP/02-Screens/W05-Connected.png)

### 依据与适用范围

- 在《设计ShellMind效果图》对话中最终确认 V4.3 后，首版收敛到连接功能。沿用当时选定的布局密度和暖色调。早期方案中的传统菜单、第二个搜索框、重复说明和多余侧栏开关不再出现。
- **实现顺序**。行为与安全看[产品约束](docs/product.md)和[运行时](docs/runtime.md)。外观看[连接版图册](ShellMind-MVP/index.html)的 PNG，量尺寸查同名 SVG 的 viewBox。通用数值以 [tokens.json](ShellMind-MVP/05-Spec/tokens.json) 为源，文首是开发用映射。缺失的局部值从相应 SVG 补齐。改动时同步更新映射与组件样例。
- [V4.3 原稿](ShellMind-MVP/04-Reference-v4.3/DESIGN.md)用于追溯，不把旧版 AI 面板、活动栏和模型选择器放进连接版。下文标记“建议”的内容用于补足图稿未展示的情况，需实机确认。

## Colors

| 角色 | 画面用途 | 边界 |
| --- | --- | --- |
| 暖白 paper、暖灰 side、浮层白 white | 终端与活动标签同底，标题栏、侧栏、非活动标签和底栏同底。表单与菜单更亮 | 靠区域明度和 line 细线划分结构 |
| 墨色 ink、辅助灰 muted | 命令、名称和正文用墨色，地址、编码、次要说明用辅助灰 | disabledInk 只给不可操作项 |
| 陶土 brand、深陶土 accent | 前者标记活动标签顶线，后者用于主要动作、选中名称、输入焦点 | 主按钮悬停用 C01 的 accent-hover，按下用 pressed |
| 淡桃 selected、暖灰 hover | 选中行与悬停行 | 菜单内的当前选项保留勾选，悬停其他项不改变选择 |
| green、warn、red | 在线、待核验、异常或危险操作 | 搭配状态文字和图标。弱提示底分别用 goodBg、warnBg、errorBg |

**The Color Role Rule.** 标志原色、活动线、实心按钮分属三个用途。保留 SVG 的原始填色，不全局替换为同一橙色。打开 W08，在线的标签都有连接指示，只有活动标签有陶土顶线。

## Typography

界面沿用文首 body 的 Windows 字体顺序，中文缺字时回退到 Microsoft YaHei UI 或 Noto Sans CJK SC。终端从 Cascadia Mono 开始。图稿制图机使用的替代字体不改变产品的字体优先级。

| 层级 | 用法 |
| --- | --- |
| 空工作区连接入口 | 整组居中，标题 22 px、600，操作名 15 px，快捷键 13 px。图标与名称分别左对齐，快捷键右对齐 |
| 弹窗标题与品牌 | 标题用 heading，标题栏 ShellMind 按 W05 用 16 px、500 |
| 正文与栏目 | 会话、标签、菜单以 body 为主，栏目或按钮用 label。Sessions 栏目按 C03 用 13 px、500 |
| 辅助信息 | 侧栏地址用 13 px 等宽，状态栏用 status。主机、IP、指纹和终端命令保留可分辨的字符 |
| 终端 | 14 px 字号对应 21 px 目标行高。实测一个字符单元的宽高，中文双宽、表格列和光标必须对齐 |

禁止全局加粗。**等宽标签指标签占用相同宽度**，设备名称用界面字体。命令输出保留原始空格、缩进、换行和设备提供的样式，不为复刻示例而给所有 up、down 字符强制染色。

## Layout

在 1440 × 840 逻辑像素下量取。PNG 为 2×，截图先换算为逻辑像素。以下坐标原点在应用内容区左上角。

| 检查点 | W05 基准 | 缩放和拖动时保持 |
| --- | --- | --- |
| 标题栏 | 高 46，搜索框左上角 (490, 8)，460 × 30 | 搜索中心 x = 窗宽 ÷ 2。收起左栏不移动中心。建议窄窗先对称缩短搜索框，避开标志与窗口按钮 |
| 左栏 | 默认宽 258，右边线在 x = 257，栏头高 32 | 宽度 ≤ 218 隐藏地址，名称仍可识别。过长省略，悬停可读全文 |
| 标签区 | 从 (258, 46) 开始，高 32，与 Connections 栏头齐平 | 标签区横向滚动，加号固定右端，关闭按钮预留位置 |
| 终端 | 内容区从 y = 78 开始，默认首列 x = 270，左侧留 12，上下各留 8，右侧预留滚动条 | 剩余宽高交给终端。以实际字体和可用空间计算列、行，不固定图中 134 × 33 |
| 底部 | 两个区域从 y = 810 开始，各高 30 | 左侧目录栏和右侧状态栏顶线齐平，竖线连续。W01 保留左栏，右侧无连接状态信息 |

**The Alignment Rule.** 左下目录栏的线贯穿整个左面板，内容两端内缩 12。协议区与 Sessions 之间的短线才向内收。上下切换箭头与末级目录名在左，版本问号、设置固定在右。悬停目录名显示完整路径。

## Elevation & Depth

常驻工作区保持平面。浮层才使用暖色软阴影。W08 的菜单贴近右击目标，不遮暗窗口。W02 模态框在全窗中心，遮罩用图稿的 #24231F、17.5% 不透明度，保留背景设备位置感。菜单与对话框有 overlay-border 外沿。

W02、W08 用五层半透明矩形模拟阴影，基色 #40311D。开发建议用下列等效样式起步，按 PNG 复核，不把阴影外扩算到弹窗布局宽度。

```css
box-shadow: 0 2px 4px rgb(64 49 29 / 6%), 0 6px 16px rgb(64 49 29 / 8%);
```

## Shapes

- 常驻面板、标签保持直角。选中行、控件、菜单和弹窗按文首 rounded 分级。边框计入外形尺寸，SVG 的 33 px 矩形加描边后对应 34 px 控件。
- 直接使用[原始猫形 SVG](ShellMind-MVP/03-Assets/ShellMind-Cat.svg)。保留方形轮廓、窗口圆点、猫耳、提示符和透明边缘。按目标尺寸输出，检查 16、22、25、32 px 清晰度，禁止截图抠图或另绘猫脸。
- 使用[现有图标](ShellMind-MVP/03-Assets/Icons/)和 [Lucide 许可](ShellMind-MVP/03-Assets/Lucide-LICENSE.txt)。24 单位坐标、1.7 描边、通常显示 18 px、点击区 32 px。图标视觉居中，树的折角和文件夹各列对齐。悬停不放大图形。

## Components

### 导航与标签

[W08 多标签](ShellMind-MVP/02-Screens/W08-TabMenu.png) · [C03 导航](ShellMind-MVP/01-Components/C03-Navigation.png)

- 标题栏只留品牌、唯一搜索框、左栏开关与系统按钮。空搜索框只显示图标，保留 Ctrl+P 行为和可访问名称。拖动区域避开所有可点击元素。
- Connections 下依次显示 Terminal、SSH、Telnet、RDP、Serial，行中心间隔 34。使用 Terminal，保留 Telnet 的地球图标。Sessions 标题右侧只有新建文件夹图标。会话行高 32，只显示名称，悬停可查看地址。左下角菜单切换目录范围，选择「全部会话」恢复完整目录树。目录菜单底部以分隔线和「管理仓库」区分物理存储位置与会话筛选。问号打开版本信息，支持复制版本号。
- 活动标签顶部 2 px 线，在线圆点直径 8。鼠标移到其他标签时显示关闭按钮，文字不得跳动。右键菜单锁定被点击的标签，复制、断开和关闭前明确目标。

### 表单、菜单与反馈

[C01 控件](ShellMind-MVP/01-Components/C01-Controls.png) · [C02 菜单](ShellMind-MVP/01-Components/C02-Menus.png) · [C04 SSH 与串口](ShellMind-MVP/01-Components/C04-SSH-Serial.png) · [C05 其他协议](ShellMind-MVP/01-Components/C05-Terminal-Telnet-RDP.png)

| 对象 | 开发约束 |
| --- | --- |
| 按钮 | 同一操作区突出一个主要动作。取消在左，确认在右。次按钮白底细边，危险按钮红底。禁用时去除悬停反馈 |
| 输入与焦点 | 常态 border，焦点为深陶土边和 3 px 淡桃外围，不能撑开布局。错误紧邻字段，带图标、原因和修复动作。焦点不能只靠淡色背景表示 |
| 凭据 | 按最新交互要求，SSH、Telnet、RDP 的密码和私钥口令在输入时明文展示，不显示眼睛开关。Telnet 增加可选用户名及密码，保留明文警告。RDP 在应用内展示图形桌面 |
| 连接表单 | [W02](ShellMind-MVP/02-Screens/W02-SSH.png) 密码版外框 480 × 534，内边距 24、列距 16。主机与端口为 320 + 96，普通双列各 208。高度随认证、保存项和错误文字变化，不能锁死 |
| 下拉与菜单 | 表单选项、保存位置和左下角目录共用 C02 圆角菜单。选中项使用淡桃底色和勾选。选项优先向下，空间不足翻转。方向键移动，Enter 选择，Esc 回到触发控件。长列表内部滚动 |
| 滚动条 | 溢出才显示。默认宽 6，悬停或拖动宽 8，响应区 12，滑块最短 28。默认使用 thumb，悬停 #8B887E，拖动 #6B6860，不挤动终端字符列 |
| 动效与提示 | 悬停过渡 140 ms，提示等待 500 ms，复制反馈 2 秒消失，不抢焦点。建议减少动态效果时取消非必要转场，连接状态即时变化 |

### 设置与确认

- 设置侧栏只显示「外观」一级入口及底部的「恢复默认」。配色、字体、游标的分节标题只在右侧出现。删除配色先显示图标，再展开为「确认删除」，左右内距 10 px，图文间距 6 px，高 32 px，保持单行。失焦或按 Esc 取消确认。
- 分段选择统一使用 `SegmentedControl.vue`。选项等宽，轨道内缩 3 px。一个白色滑块在固定标签下方平移，按选项索引移动自身宽度的整数倍。点击、方向键、Home 和 End 同步更新选中状态。开关、分段选择与侧栏共用 `--selection-motion`，时长取 `timingMs.selection`（180 ms），缓动为 `cubic-bezier(0.2, 0.8, 0.2, 1)`。连续操作从当前位置转向，首次显示和系统减少动态效果时直接定位。数值滑杆直接跟随指针。
- 关闭单个或多个标签直接生效。退出应用使用 312 px 宽的确认框，内距 22 px。只显示一句问题，下面留 24 px，右对齐取消和确认按钮，间隔 8 px。打开时不预选按钮，回车确认退出。用 Tab 移动焦点后回车执行所选按钮。删除记录和主动断开仍显示操作对象和后果。
- Windows 11 窗口圆角交由系统合成，最大化、全屏及不支持原生圆角时使用直角。RDP 前方的弹窗和下拉菜单各自裁切圆角区域，弹窗期间禁用远程输入，保留其余画面。

### 终端与异常状态

[C06 确认](ShellMind-MVP/01-Components/C06-Confirmations.png) · [C07 恢复](ShellMind-MVP/01-Components/C07-Recovery.png)

| 对照图 | 用户应立即看清的内容 |
| --- | --- |
| [W01](ShellMind-MVP/02-Screens/W01-Start.png) | 「新建会话」下按左栏顺序纵排五种连接。列表最大宽度 330 px，行高 46 px，图标 24 px，图文间距 14 px。终端窗口、盾牌、网络提示符、远程显示器和九针串口分别使用陶土、青绿、蓝、紫和赭色。亮暗主题分别调色。整行悬停高亮，无快捷键时显示右箭头。仓库中有已保存会话时在分隔线下显示带书签的文件夹入口 |
| [W03](ShellMind-MVP/02-Screens/W03-Connecting.png) | 正在连接哪台设备，怎样取消。反馈留在对应标签 |
| [W04](ShellMind-MVP/02-Screens/W04-Trust.png) | 主机、端口、算法、完整可复制指纹。长指纹可换行不可省略。焦点默认在取消 |
| [W05](ShellMind-MVP/02-Screens/W05-Connected.png) | 状态栏左侧显示状态、协议、目标，右侧显示编码和尺寸。查看历史时保持滚动位置 |
| [W06](ShellMind-MVP/02-Screens/W06-Interrupted.png) | 旧输出可选可复制，输入关闭，给出重连入口。若重试改过地址，旧画面与新错误各标明来源 |
| [W07](ShellMind-MVP/02-Screens/W07-Timeout.png) | 保留原标签，显示原因、编辑与重试操作。不能把超时画成已连接后的中断 |

### 后续多会话工具

沿用[会话接口](docs/session-api.md)的来源边界。分析结果与设备回显分区，引用显示设备名和必要的地址，过期、超时、截断分别标识。切换标签不改变任务目标。插入草稿与实际发送必须可区分。恢复右侧面板时，左右开关镜像同形，模型菜单向上展开。连接版不预留空白列。

## Do's and Don'ts

### Do:

- **Do** 在 100%、125%、150%、200% Windows 缩放下检查图标、单像素分隔线、中文输入候选窗和光标。按 [T12](docs/delivery.md#回归清单) 留存实机截图。
- **Do** 在同一窗口测试折叠侧栏、218 px 临界宽度、长 IPv6 地址、同名设备、后台断线与标签溢出。
- **Do** 用键盘走完搜索、打开、信任、取消和关闭。每步能看到焦点，危险确认默认取消。

### Don't:

- **Don't** 在搜索框内加入说明或 Ctrl+P，不恢复重复导航、无功能卡片或多余提示。
- **Don't** 为每一栏添加独立阴影、圆角容器或大面积陶土色背景。
- **Don't** 将整张设计图当作界面背景，或把示例终端输出、设备名和状态数字写死。
