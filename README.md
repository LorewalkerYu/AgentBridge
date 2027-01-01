# AgentBridge

让 **Codex 指挥本机的 WorkBuddy Code IDE 助手**。你在 Codex 里交代目标，Codex 可以创建助手、分派任务、追问结果。你在一个 Windows 窗口里就能看清每个助手在哪个项目工作、收到了什么、回复了什么。

**[下载 Windows x64 便携版](https://github.com/LorewalkerYu/AgentBridge/releases/latest)** · [快速上手](#快速上手) · [MCP 和 HTTP 接口](docs/guide.md) · [构建源码](#构建源码)

![AgentBridge 工作台，两个助手分别排查搜索请求和设计回归测试，下方按时间显示任务与回复](docs/images/workspace.png)

*截图使用示例数据。前端助手在查搜索结果为什么会被旧请求覆盖，测试助手在补回归测试。两个会话各有队列，可以同时工作。*

## 快速上手

**运行环境**　Windows x64、[Microsoft Edge WebView2](https://developer.microsoft.com/microsoft-edge/webview2/) 和已登录、支持 ACP 的 **WorkBuddy Code IDE 桌面版**。AgentBridge 调用桌面版自带的 `buddycn.cmd --acp`。只装 VS Code 插件或 npm 包 `@tencent-ai/codebuddy-code` 无法连接 IDE 会话。

1. 从 [Releases](https://github.com/LorewalkerYu/AgentBridge/releases/latest) 下载文件名以 `windows-x64.zip` 结尾的便携包，解压后运行 `AgentBridge.exe`。
2. 点击 **启动服务**。左侧「控制端」选择 **Codex**，点击 **配置 Codex**。已显示「已配置」时可以跳过这一步。配置写入当前用户的 Codex，对所有项目生效。
3. 选一种方式提供助手。

   | 你想做什么 | 在 AgentBridge 中操作 |
   | --- | --- |
   | 接着用 WBC 里的已有对话 | 点击「添加会话」，粘贴会话 ID，建议填入项目根目录。保存后点击「连接」 |
   | 让 Codex 按需新建助手 | 在左侧 Codex 面板打开「允许 AI 新建 WorkBuddy 助手」。服务停止后开关会关闭，已建会话保留 |

4. 在 **Codex 新对话**里试一条只读任务。下方例子需要开启新建权限。

   > 用 AgentBridge 在当前项目创建两个 WorkBuddy 助手，传入当前项目根目录的绝对路径。等目录核对一致后，让一个助手梳理程序入口，另一个找出已有测试和运行方法。只读检查，不改文件。你核对两份回复，给我一份上手指南。

如果选择了已有会话，把第一句换成「用 AgentBridge 列出已连接的助手，使用我指定的会话」。单击会话行可以直接对话，点击「排队」列可以暂停、恢复队列或请求取消任务。

## 看懂接入和目录状态

| Codex 接入 | 会话配置 |
| --- | --- |
| ![Codex 接入面板显示注册状态、服务状态和两个独立开关](docs/images/codex.png) | ![会话配置中显示指定路径和助手报告的路径](docs/images/directory.png) |
| 「已配置」表示 Codex 已保存接入地址。自动更新地址和允许新建助手分别控制。 | 点击工作目录可查看指定路径和助手报告。断开后可修改路径，重连时会重新核对。 |

**Codex 打开项目 A，WBC 正在看项目 B，任务会发到哪里？** 新建助手时，控制端须用 `cwd` 传入目标项目的绝对路径。AgentBridge 按路径选择 WBC 窗口，再请求助手执行一次只读目录查询。收到对应命令的完成事件，且助手报告的路径与指定路径一致，才会派发任务。首次打开目录时，WBC 可能要求你确认是否信任该项目。

手动添加时若留空，WBC 会使用最近的窗口。此时可点击「核对目录」查看助手报告。多项目工作时建议显式填写目录。**目录核对不能限制助手访问项目外的文件。**

## 其他 AI 和脚本

- **支持 MCP 的客户端**　点击「其他 AI」复制服务地址，选择 Streamable HTTP。默认地址为 `http://127.0.0.1:12821/mcp`。
- **能运行本机终端的 AI**　点击已连接会话右侧的「AI 接入」，把复制的提示词和任务目标发给它。提示词含该会话的 ID 和本机地址，只交给可信的 AI。
- **脚本**　用 HTTP 提交任务并按消息 ID 查询结果。完整示例、8 个 MCP 工具和审批流程见[使用与接口指南](docs/guide.md)。

## 使用边界

> [!WARNING]
> 服务只监听 `127.0.0.1`，没有调用方身份验证。本机其他程序也能查看已连接的会话及项目路径、派发任务和提交审批决定。新建助手权限对所有本机控制端生效。请只在可信环境中启动服务。

- AgentBridge 在本机保存会话绑定和设置。通信记录只保留在内存中，停止服务会清空队列与未取回的回复。WBC 和控制端各自管理自己的历史记录。
- 遇到审批时，由你决定该次操作是否允许。停止通信或请求超时后，请先在 WBC 中确认执行结果，避免重复操作。

## 构建源码

在安装了 VS 2022 C++ 工具、Windows SDK 和 WebView2 的 Windows 电脑上，使用 x64 开发者命令行。首版构建使用 Node.js 24、npm 和 Rust 1.94.1 MSVC。

```powershell
npm.cmd ci
node --test tests/access.test.mjs tests/bindings.test.mjs
.\dev.cmd check
.\dev.cmd
```

开发窗口关闭后，运行下列命令生成 `target/release/agentbridge.exe`。

```powershell
npm.cmd run tauri -- build --no-bundle -- --locked
```

[架构与边界](docs/architecture.md) · [需求基线](docs/requirements.md) · [验证记录](docs/validation-matrix.md)
