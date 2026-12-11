# Factorio 服务器启动器

一个小巧的桌面工具（Rust + Slint），用来保存多个 Factorio 多人服务器的「地址 + 密码」，并一键启动游戏、自动加入选中的服务器。

**本项目完全由 claude 生成，除了这句。纯许愿式自用项目，本人不做任何安全性、可靠性、稳定性保证。**

## 使用说明

1. **首次启动**：程序会在常见位置自动查找 Steam 客户端和 `factorio.exe`，并据此选择启动方式：
   - Steam：`C:\Program Files (x86)\Steam\steam.exe`、`C:\Program Files\Steam\steam.exe`（Linux 下查找 `PATH` 中的 `steam`）
   - Factorio：
     - `C:\Program Files (x86)\Steam\steamapps\common\Factorio\bin\x64\factorio.exe`
     - `C:\Program Files\Steam\steamapps\common\Factorio\bin\x64\factorio.exe`
     - `C:\Program Files\Factorio\bin\x64\factorio.exe`

   可在「⚙ 设置」中切换启动方式，并通过「浏览…」手动选择或直接输入路径：
   - **通过 Steam 启动**（Steam 版，推荐）：只需设置 `steam.exe` 路径。
   - **直接运行 Factorio**（独立版 / 非 Steam 版）：只需设置 `factorio.exe` 路径。
2. **添加服务器**：点「新增」，填写名称、地址（`host`、`host:port` 或 `[IPv6]:port`）、密码（可留空）和备注。
3. **启动并加入**：选中服务器后点「▶ 启动并加入」，或直接**双击**列表项。
4. **仅启动游戏**：不带任何参数启动 Factorio。

无论哪种方式，游戏成功启动后启动器都会自动关闭；启动失败时则保持打开并显示错误。

所有修改都会立即保存，下次打开时会自动选中上次的服务器。

### 启动参数

根据启动方式，启动器等价于执行：

```
# 通过 Steam 启动（427520 是 Factorio 的 Steam AppID）
steam.exe -applaunch 427520 --mp-connect <地址> [--password <密码>]

# 直接运行 Factorio
factorio.exe --mp-connect <地址> [--password <密码>]
```

「仅启动游戏」则不带 `--mp-connect` / `--password`（Steam 方式下仍带 `-applaunch 427520`）。

- 密码为空时不传 `--password`。
- 参数逐个传给程序，不经过 shell，所以密码中的空格、引号等字符都能正确传递。
- 工作目录为所运行程序（`steam.exe` 或 `factorio.exe`）所在目录；启动后启动器不会等待游戏退出。
- Steam 方式下，Steam 可能会弹窗询问是否允许以这些参数启动游戏，确认即可。

## 配置文件

配置分为两层：

| 文件 | 位置 | 内容 |
|---|---|---|
| 引导文件 `launcher.toml` | 固定：`%APPDATA%\factorio-launcher\config\`（Linux：`~/.config/factorio-launcher/`） | 只记录数据文件的路径 |
| 数据文件 `servers.toml` | 默认与引导文件同目录，可自定义 | 启动方式、Steam / Factorio 路径、服务器列表、上次选中项 |

引导文件示例：

```toml
data_file = "D:/sync/factorio-servers.toml"
```

数据文件示例：

```toml
version = 1
launch_mode = "steam"            # "steam" 或 "direct"
steam_exe = "C:/Program Files (x86)/Steam/steam.exe"
factorio_exe = "C:/Program Files (x86)/Steam/steamapps/common/Factorio/bin/x64/factorio.exe"
last_selected = "6f1c...uuid"

[[servers]]
id = "6f1c...uuid"
name = "朋友的 SE 服"
address = "example.com:34197"
password = "hunter2"
note = ""
```

旧版数据文件没有 `launch_mode` 时，启动器会自动推断：`factorio_exe` 位于 `steamapps` 目录下则用 Steam 方式，设置了其他路径则保持直接运行；都没设置时，找到 Steam 就用 Steam 方式。

在设置页中：

- **另存到新位置…**：把当前数据写到新文件，并让引导文件指向它。
- **打开已有文件…**：切换到另一个已有的数据文件，例如放在网盘里、多台电脑共用的文件。

保存时先写入 `xxx.toml.tmp`，再重命名覆盖原文件，避免写到一半时损坏数据。

如果数据文件不存在或格式错误，启动器会显示错误信息，并提供「重新选择…」和「新建空文件…」两个选项。**它不会修改或覆盖出错的文件。**

## ⚠ 安全提示

- **密码以明文保存**在数据文件中。如果把数据文件放在网盘里同步，请确认网盘本身是安全的，也不要把这个文件分享给别人。
- **Factorio 日志可能记录密码**：在某些情况下（例如加入服务器时因模组同步而让游戏重启），Factorio 会把带 `--password` 的完整命令行写入 `factorio-current.log`。这是游戏本身的行为。分享日志前请先检查并删掉密码。

## 已知限制

- Steam 版直接运行 `factorio.exe` 时，游戏可能会经由 Steam 重新启动自己而丢失参数，所以 Steam 版请使用「通过 Steam 启动」。
- Steam 自动检测只查找默认安装位置，不读取注册表；装在其他位置时请手动选择 `steam.exe`。
- 游戏已经在运行时再次启动，具体行为由 Factorio 决定，启动器不检测进程。

## 安装

### cargo 从 github 下载

```sh
cargo install --git https://github.com/EricW123/faclauncher
```

### 从源码构建

需要 Rust stable 工具链。

```sh
cargo build --release      # 产物：target/release/factorio-launcher(.exe)
cargo test
cargo clippy --all-targets
```

Windows 发布版不会弹出控制台窗口。设置环境变量 `RUST_LOG=info` 后可在调试版中查看日志（日志不会输出密码）。

Linux 下通过 dlopen 加载 fontconfig，因此只需安装运行库，不需要 `fontconfig-devel`。

## 项目结构

```
ui/            Slint 界面（app / server_list / server_form / settings / dialogs）
src/model.rs     数据结构
src/config.rs    引导文件 / 数据文件读写、原子保存
src/launcher.rs  启动参数（Steam / 直接运行）、进程启动、Steam 与 exe 探测
src/validate.rs  地址校验
src/main.rs      UI 装配与回调
```
