# AgentBridge

让 **Codex、Antigravity 等 AI 指挥本机的 WorkBuddy Code IDE 助手**。你在常用的 AI 客户端里交代目标，它可以创建助手、分派任务、追问结果。你在一个 Windows 窗口里就能看清每个助手在哪个项目工作、收到了什么、回复了什么。

**[下载 Windows x64 便携版](https://github.com/LorewalkerYu/AgentBridge/releases/latest)** · [快速上手](#快速上手) · [MCP 和 HTTP 接口](docs/guide.md) · [构建源码](#构建源码)

![AgentBridge 工作台，两个助手分别排查搜索请求和设计回归测试，下方按时间显示任务与回复](docs/images/workspace.png)

*截图使用示例数据。前端助手在查搜索结果为什么会被旧请求覆盖，测试助手在补回归测试。两个会话各有队列，可以同时工作。*

## 快速上手

**运行环境**　Windows x64、[Microsoft Edge WebView2](https://developer.microsoft.com/microsoft-edge/webview2/) 和已登录、支持 ACP 的 **WorkBuddy Code IDE 桌面版**。AgentBridge 调用桌面版自带的 `buddycn.cmd --acp`。只装 VS Code 插件或 npm 包 `@tencent-ai/codebuddy-code` 无法连接 IDE 会话。

1. 从 [Releases](https://github.com/LorewalkerYu/AgentBridge/releases/latest) 下载文件名以 `windows-x64.zip` 结尾的便携包，解压后运行 `AgentBridge.exe`。
2. 点击 **启动服务**。打开 **MCP 服务器 → 快速接入**，在 Codex 或 Antigravity 旁点击 **接入**。显示「已配置」时可跳过。配置对当前用户的所有项目生效。以下以 Codex 为例。
3. 选一种方式提供助手。

   | 你想做什么 | 在 AgentBridge 中操作 |
   | --- | --- |
   | 接着用 WBC 里的已有对话 | 点击「添加会话」，粘贴会话 ID，建议填入项目根目录。保存后点击「连接」 |
   | 让 Codex 按需新建助手 | 在 **MCP 服务器** 中开启 `create_session`（新建 WorkBuddy 助手）。服务停止后开关会关闭，已建会话保留 |

4. 在 **Codex 新对话**里试一条只读任务。下方例子需要开启新建权限。

   > 用 AgentBridge 在当前项目创建两个 WorkBuddy 助手，传入当前项目根目录的绝对路径。等目录核对一致后，让一个助手梳理程序入口，另一个找出已有测试和运行方法。只读检查，不改文件。你核对两份回复，给我一份上手指南。

如果选择了已有会话，把第一句换成「用 AgentBridge 列出已连接的助手，使用我指定的会话」。单击会话行可以直接对话，点击「排队」列可以暂停、恢复队列或请求取消任务。

**关闭方式**　点主窗口的 ×，默认会询问要最小化到托盘还是退出程序。勾选「记住我的选择」后，下次直接执行所选操作。可在主窗口底部的「关闭方式」中修改。最小化到托盘时，服务和会话继续运行。左键单击图标恢复窗口，右键选择「退出 AgentBridge」结束程序。图标上的橙点表示有待审批请求。

## 管理 MCP 工具

打开 **接入管理 → MCP 服务器** 查看全部 10 个工具。默认启用 9 个，只有 `create_session` 需要在每次启动服务后单独授权。其他开关会自动保存。把鼠标悬停在工具上可以查看详细用途。

![MCP 服务器页面显示工具名称、中文说明和独立开关](docs/images/tools.png)

工具开关对所有 MCP 客户端生效。关闭工具后，服务器会拒绝新的对应调用。客户端如果缓存了旧列表，请刷新 MCP 或新开对话。普通 HTTP 接口不受这些开关限制。

## 看懂接入和目录状态

| 快速接入 | 会话配置 |
| --- | --- |
| ![分别查看 Codex 和 Antigravity 的配置，管理接入、移除和自动更新](docs/images/codex.png) | ![会话配置中显示指定路径和助手报告的路径](docs/images/directory.png) |
| 展开软件旁的「设置」可查看地址、开启自动接入。移除只影响所选软件，并关闭它的自动接入。 | 点击工作目录可查看指定路径和助手报告。断开后可修改路径，重连时会重新核对。 |

**Codex 打开项目 A，WBC 正在看项目 B，任务会发到哪里？** 新建助手时，控制端须用 `cwd` 传入目标项目的绝对路径。AgentBridge 按路径选择 WBC 窗口，再请求助手执行一次只读目录查询。收到对应命令的完成事件，且助手报告的路径与指定路径一致，才会派发任务。首次打开目录时，WBC 可能要求你确认是否信任该项目。

手动添加时若留空，WBC 会使用最近的窗口。此时可点击「核对目录」查看助手报告。多项目工作时建议显式填写目录。**目录核对不能限制助手访问项目外的文件。**

## 其他 AI 和脚本

- **其他支持 MCP 的 AI**　在「MCP 服务器 → 快速接入」的「其他 AI」一行复制地址，在 AI 软件中选择 Streamable HTTP。默认地址为 `http://127.0.0.1:12821/mcp`。
- **能运行本机终端的 AI**　打开「手动接入」选择会话，或点击已连接会话右侧的「AI 接入」，把复制的提示词和任务目标发给它。提示词含该会话的 ID 和本机地址，只交给可信的 AI。
- **脚本**　用 HTTP 提交任务并按消息 ID 查询结果。完整示例、10 个 MCP 工具和审批流程见[使用与接口指南](docs/guide.md)。

## 使用边界

> [!WARNING]
> 服务只监听 `127.0.0.1`，没有调用方身份验证。本机其他程序也能查看已连接的会话及项目路径、派发任务和提交审批决定。新建助手权限对所有本机控制端生效。请只在可信环境中启动服务。

- AgentBridge 在本机保存会话绑定和设置。通信记录只保留在内存中，停止服务会清空队列与未取回的回复。WBC 和控制端各自管理自己的历史记录。
- 在会话的 **配置 → 可用模型** 中限制控制端可选的模型。初始允许 `hy4.1-flash` 和 `hy4.1-flash-paid`，默认使用前者，后者可能产生费用。用 `list_models` 查询可用项，用 `set_model` 切换本次连接的 MCP 默认模型，或用 `send_task` 的 `model` 仅指定一轮。
- 点击顶部 **等待审批** 查看请求，在控制端明确选择。超过 60 秒没有进度时请检查 WBC 窗口。停止通信或请求超时后，请先在 WBC 中确认执行结果，避免重复操作。

## 构建源码

在安装了 VS 2022 C++ 工具、Windows SDK 和 WebView2 的 Windows 电脑上，使用 x64 开发者命令行。本版构建使用 Node.js 24、npm 和 Rust 1.94.1 MSVC。

```powershell
npm.cmd ci
node --test tests/*.test.mjs
.\dev.cmd check
.\dev.cmd
```

开发窗口关闭后，运行下列命令生成 `target/release/agentbridge.exe`。

```powershell
npm.cmd run tauri -- build --no-bundle -- --locked
```

[架构与边界](docs/architecture.md) · [需求基线](docs/requirements.md) · [验证记录](docs/validation-matrix.md)
