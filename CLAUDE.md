# Factorio Server Launcher — 开发说明（给 Claude Code）

## 1. 项目概述

一个用 **Rust + Slint** 编写的桌面小工具，用于管理多个 Factorio 多人服务器的「地址 + 密码」组合，并能一键启动游戏、自动加入选中的服务器。

- 纯本地桌面应用，无后端、无网络请求（启动游戏除外）。
- 所有数据保存在本地配置文件中。
- 主要目标平台：**Windows**（用户提到 exe）。代码应保持跨平台可编译（Linux/macOS 下可执行文件不带 `.exe`），但只需在 Windows 上完整测试。

## 2. 功能需求

### 2.1 服务器条目管理（CRUD）
每个条目包含：
| 字段 | 类型 | 必填 | 说明 |
|---|---|---|---|
| `id` | String (UUID v4) | 是 | 内部唯一标识，自动生成 |
| `name` | String | 是 | 显示名称，例如「朋友的 SE 服」 |
| `address` | String | 是 | `host` 或 `host:port`，支持 IPv4 / 域名 / `[IPv6]:port` |
| `password` | String | 否 | 服务器密码，可为空 |
| `note` | String | 否 | 备注 |

- 列表展示所有条目，可单选。
- 新增 / 编辑 / 删除（删除需二次确认）。
- 编辑表单中密码框默认隐藏，可切换显示。
- 地址格式校验：非空；若带端口，端口必须是 1–65535 的整数。校验失败时在表单内提示，不允许保存。

### 2.2 启动游戏并自动加入
- 「启动并加入」按钮：用选中条目启动 Factorio。
- 实现方式：Factorio 官方命令行参数
  ```
  factorio.exe --mp-connect <ADDRESS> [--password <PASSWORD>]
  ```
  - 密码为空时**不要**传 `--password`。
  - 使用 `std::process::Command` 逐个 `.arg()` 传参（不要拼接字符串、不要经过 shell），以正确处理密码中的空格和特殊字符。
  - 工作目录设为 exe 所在目录。
  - 启动后不等待子进程（detach），启动器保持可用。
- 启动前检查：exe 路径已设置且文件存在；否则弹出错误提示并引导用户去设置。
- 可选：列表项双击 = 启动并加入。
- 另提供「仅启动游戏」按钮（不带任何参数）。

### 2.3 自定义 Factorio 可执行文件位置
- 设置页中可通过文件选择对话框选择 `factorio.exe`，也可手动输入路径。
- 首次启动时尝试自动探测常见路径（找到则预填，但仍允许修改）：
  - `C:\Program Files (x86)\Steam\steamapps\common\Factorio\bin\x64\factorio.exe`
  - `C:\Program Files\Steam\steamapps\common\Factorio\bin\x64\factorio.exe`
  - `C:\Program Files\Factorio\bin\x64\factorio.exe`
  - （可选增强）解析 Steam 的 `libraryfolders.vdf` 查找其他库目录——放到后期再做。

### 2.4 自定义配置文件位置
- 采用「引导文件 + 数据文件」两层结构：
  - **引导文件**（位置固定，不可改）：`<系统配置目录>/factorio-launcher/launcher.toml`，用 `directories` crate 获取（Windows 下即 `%APPDATA%\factorio-launcher\config\`）。只保存：
    ```toml
    data_file = "D:/sync/factorio-servers.toml"   # 用户自定义的数据文件路径
    ```
  - **数据文件**（位置可由用户自定义，默认与引导文件同目录的 `servers.toml`）：保存 exe 路径、服务器列表和上次选中项。
- 设置页中可以：
  - 「另存到新位置」：把当前数据写到用户选择的新路径，并更新引导文件指向它。
  - 「打开已有文件」：切换到另一个已存在的数据文件并加载（便于多设备通过网盘同步）。
- 若引导文件指向的数据文件不存在或解析失败：显示明确错误，提供「重新选择」「新建空文件」两个选项；**绝不静默覆盖**用户的已有文件。

### 2.5 持久化规则
- 任何增删改、修改设置、切换选中项后立即保存。
- 写入采用原子方式：先写临时文件 `xxx.toml.tmp`，再 rename 覆盖。
- 数据文件格式（TOML，带版本号以便未来迁移）：
  ```toml
  version = 1
  factorio_exe = "C:/Program Files (x86)/Steam/steamapps/common/Factorio/bin/x64/factorio.exe"
  last_selected = "6f1c...uuid"

  [[servers]]
  id = "6f1c...uuid"
  name = "朋友的 SE 服"
  address = "example.com:34197"
  password = "hunter2"
  note = ""
  ```

## 3. 技术栈

- Rust stable，edition 2021
- `slint = "1"`（UI，`.slint` 文件放在 `ui/`，通过 `slint-build` 在 `build.rs` 中编译）
- `serde` + `toml`：配置序列化
- `directories`：系统配置目录
- `uuid`（features = `v4`）：条目 ID
- `rfd`：原生文件选择对话框
- `anyhow` / `thiserror`：错误处理
- 可选：`log` + `env_logger`
- Windows 发布版在 `main.rs` 顶部加 `#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]`，避免弹出控制台窗口。

## 4. 建议的项目结构

```
factorio-launcher/
├── Cargo.toml
├── build.rs                 # slint_build::compile("ui/app.slint")
├── ui/
│   ├── app.slint            # 主窗口
│   ├── server_list.slint    # 列表组件
│   ├── server_form.slint    # 新增/编辑对话框
│   └── settings.slint       # 设置页
└── src/
    ├── main.rs              # 入口，装配 UI 与回调
    ├── model.rs             # ServerEntry, AppData 等数据结构
    ├── config.rs            # 引导文件 / 数据文件读写、原子保存、默认路径
    ├── launcher.rs          # 构建并启动 factorio 进程、exe 探测
    └── validate.rs          # 地址校验
```

逻辑层（`model` / `config` / `launcher` / `validate`）不依赖 Slint，便于单元测试；`main.rs` 负责把 Rust 状态同步到 Slint 的 `VecModel`，并处理回调。

## 5. UI 布局（建议）

主窗口（约 720×480，可缩放）：
- 左侧：服务器列表（显示名称 + 地址；有密码的条目显示一个小锁图标或文字标记）。
- 右侧：选中条目详情（名称、地址、密码以 `••••` 显示 + 显示按钮、备注）。
- 底部操作栏：`新增` `编辑` `删除` ｜ `仅启动游戏` `启动并加入`（主按钮，未选中条目时禁用）。
- 顶部或角落：`设置` 按钮。

设置页：
- Factorio 可执行文件：路径输入框 + `浏览…` + `自动检测`，路径无效时显示红色提示。
- 数据文件位置：只读显示当前路径 + `另存到新位置…` + `打开已有文件…`。

界面文字使用**简体中文**。

## 6. 注意事项 / 已知坑

1. **密码明文存储**：数据文件中密码为明文。在设置页或 README 中提示用户这一点。（后续可选增强：Windows 下用 DPAPI 或 `keyring` crate 加密，但 v1 不做，因为会破坏跨设备同步。）
2. **Factorio 日志会记录密码**：在某些情况下（例如加入时触发模组同步导致游戏重启），Factorio 会把带 `--password` 的完整命令行写进 `factorio-current.log`。这是游戏自身行为，在 README 中说明即可。
3. **Steam 版**：直接运行 Steam 目录下的 `factorio.exe` 时，游戏可能通过 Steam 重新拉起自身而丢失参数。因此已实现两种启动方式（数据文件字段 `launch_mode = "steam" | "direct"`，另有 `steam_exe` 字段）：
   - `steam`：`steam.exe -applaunch 427520 --mp-connect ... [--password ...]`（427520 是 Factorio 的 Steam AppID）；
   - `direct`：直接运行 `factorio.exe`，兼容独立版 / 非 Steam 版。
   旧数据文件缺少 `launch_mode` 时由 `AppData::infer_launch_mode` 推断。
4. 游戏已在运行时再次启动的行为由 Factorio 决定，v1 不做进程检测。
5. 错误不能 panic：配置读写、启动失败都要以对话框/提示条形式呈现给用户。

## 7. 开发里程碑

请按顺序实现，每一步完成后确保 `cargo build` 和 `cargo test` 通过：

1. **脚手架**：`cargo new`，添加依赖、`build.rs`、最小 Slint 窗口能跑起来。
2. **数据层**：`model.rs` + `config.rs`，实现引导文件/数据文件的读写、默认值、原子保存；编写单元测试（读写往返、文件不存在、解析失败）。
3. **校验**：`validate.rs` 地址校验 + 单元测试（`1.2.3.4`、`a.com:34197`、`[::1]:34197`、`a.com:0`、`a.com:99999`、空串等）。
4. **启动器**：`launcher.rs` 中拆出纯函数 `build_args(entry) -> Vec<String>` 并测试（有/无密码、密码含空格和引号）；实现 spawn 与 exe 自动探测。
5. **主界面**：服务器列表、详情、增删改对话框，接通数据层。
6. **设置页**：exe 路径选择/检测，数据文件另存/切换。
7. **打磨**：错误提示、空状态（列表为空时引导「添加第一个服务器」）、记住上次选中项、双击启动、窗口图标。
8. **README.md**：使用说明、配置文件格式、安全提示、构建方式。

## 8. 验收标准

- 能添加 ≥3 个服务器，重启应用后数据仍在。
- 选中带密码的服务器点「启动并加入」，Factorio 启动后无需手动输入即自动连接服务器。
- 选中无密码的服务器同样能自动连接，且命令行中没有 `--password`。
- 修改 exe 路径和数据文件位置后重启应用，设置依然生效。
- 将数据文件路径指向一个损坏的 TOML 文件时，应用不崩溃、不覆盖该文件，并给出可操作的提示。
- `cargo clippy` 无警告，`cargo test` 全部通过。
