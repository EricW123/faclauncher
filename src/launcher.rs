//! 构建 Factorio 命令行参数、启动游戏进程、探测可执行文件位置。不依赖 UI。
//!
//! 支持两种启动方式（见 [`LaunchMode`]）：
//! - Steam：`steam -applaunch 427520 <游戏参数>`；
//! - 直接运行：`factorio <游戏参数>`（独立版 / 非 Steam 版）。

use std::fmt;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use thiserror::Error;

use crate::model::{LaunchMode, ServerEntry};

/// Factorio 在 Steam 上的 AppID。
pub const FACTORIO_STEAM_APPID: &str = "427520";

/// 要运行的程序：Factorio 本体或 Steam 客户端。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Program {
    Factorio,
    Steam,
}

impl Program {
    /// 某种启动方式实际运行的程序。
    pub fn for_mode(mode: LaunchMode) -> Self {
        match mode {
            LaunchMode::Steam => Self::Steam,
            LaunchMode::Direct => Self::Factorio,
        }
    }

    /// 可执行文件的文件名（用于提示和文件选择对话框）。
    pub fn file_name(self) -> &'static str {
        match (self, cfg!(windows)) {
            (Self::Factorio, true) => "factorio.exe",
            (Self::Factorio, false) => "factorio",
            (Self::Steam, true) => "steam.exe",
            (Self::Steam, false) => "steam",
        }
    }
}

impl fmt::Display for Program {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Factorio => "Factorio",
            Self::Steam => "Steam",
        })
    }
}

#[derive(Debug, Error)]
pub enum LaunchError {
    #[error("尚未设置 {0} 可执行文件路径")]
    NotConfigured(Program),
    #[error("找不到 {} 可执行文件：{}", .0, .1.display())]
    NotFound(Program, PathBuf),
    #[error("启动失败：{0}")]
    Spawn(#[from] std::io::Error),
}

impl LaunchError {
    /// 该错误是否应引导用户去设置页修正路径。
    pub fn needs_settings(&self) -> bool {
        matches!(self, Self::NotConfigured(_) | Self::NotFound(..))
    }
}

/// 「启动并加入」所需的游戏参数。密码为空时不传 `--password`。
pub fn build_args(entry: &ServerEntry) -> Vec<String> {
    let mut args = vec!["--mp-connect".to_string(), entry.address.trim().to_string()];
    if !entry.password.is_empty() {
        args.push("--password".to_string());
        args.push(entry.password.clone());
    }
    args
}

/// 按启动方式把游戏参数包装成实际传给程序的参数。
pub fn command_args(mode: LaunchMode, game_args: &[String]) -> Vec<String> {
    match mode {
        LaunchMode::Direct => game_args.to_vec(),
        LaunchMode::Steam => ["-applaunch", FACTORIO_STEAM_APPID]
            .into_iter()
            .map(String::from)
            .chain(game_args.iter().cloned())
            .collect(),
    }
}

/// 检查路径是否指向一个存在的文件。
pub fn check_exe(path: &str, program: Program) -> Result<PathBuf, LaunchError> {
    let path = path.trim();
    if path.is_empty() {
        return Err(LaunchError::NotConfigured(program));
    }
    let p = PathBuf::from(path);
    if p.is_file() {
        Ok(p)
    } else {
        Err(LaunchError::NotFound(program, p))
    }
}

/// 按启动方式启动游戏。`exe` 为该方式对应程序（Steam 或 Factorio）的路径。
pub fn launch_game(mode: LaunchMode, exe: &str, game_args: &[String]) -> Result<(), LaunchError> {
    let args = command_args(mode, game_args);
    log::info!("启动（{mode:?}）：{}", redacted(&args));
    launch(exe, Program::for_mode(mode), &args)
}

/// 启动程序并立即返回（不等待子进程结束）。
///
/// 参数逐个通过 `.arg()` 传递，不经过 shell，密码中的空格、引号等特殊字符可原样传入。
/// 工作目录设为程序所在目录。
pub fn launch(exe: &str, program: Program, args: &[String]) -> Result<(), LaunchError> {
    let exe = check_exe(exe, program)?;
    let mut cmd = Command::new(&exe);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    if let Some(dir) = exe.parent().filter(|d| !d.as_os_str().is_empty()) {
        cmd.current_dir(dir);
    }
    let mut child = cmd.spawn()?;
    log::info!("已启动 {program}（pid {}）", child.id());
    // 在后台回收子进程，避免在类 Unix 系统上留下僵尸进程；启动器本身不等待。
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

/// 常见安装位置。
pub fn candidate_paths(program: Program) -> Vec<PathBuf> {
    match program {
        Program::Factorio => factorio_candidates(),
        Program::Steam => steam_candidates(),
    }
}

fn factorio_candidates() -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = Vec::new();
    #[cfg(windows)]
    {
        v.extend(
            [
                r"C:\Program Files (x86)\Steam\steamapps\common\Factorio\bin\x64\factorio.exe",
                r"C:\Program Files\Steam\steamapps\common\Factorio\bin\x64\factorio.exe",
                r"C:\Program Files\Factorio\bin\x64\factorio.exe",
            ]
            .map(PathBuf::from),
        );
    }
    #[cfg(not(windows))]
    {
        if let Some(home) = directories::BaseDirs::new().map(|d| d.home_dir().to_path_buf()) {
            #[cfg(target_os = "macos")]
            v.push(home.join(
                "Library/Application Support/Steam/steamapps/common/Factorio/factorio.app/Contents/MacOS/factorio",
            ));
            #[cfg(not(target_os = "macos"))]
            v.extend([
                home.join(".steam/steam/steamapps/common/Factorio/bin/x64/factorio"),
                home.join(".local/share/Steam/steamapps/common/Factorio/bin/x64/factorio"),
                home.join("factorio/bin/x64/factorio"),
            ]);
        }
        #[cfg(target_os = "macos")]
        v.push(PathBuf::from(
            "/Applications/factorio.app/Contents/MacOS/factorio",
        ));
    }
    v
}

fn steam_candidates() -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = Vec::new();
    #[cfg(windows)]
    {
        v.extend(
            [
                r"C:\Program Files (x86)\Steam\steam.exe",
                r"C:\Program Files\Steam\steam.exe",
            ]
            .map(PathBuf::from),
        );
    }
    #[cfg(target_os = "macos")]
    v.push(PathBuf::from(
        "/Applications/Steam.app/Contents/MacOS/steam_osx",
    ));
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        // 优先使用 PATH 中的 steam，再看发行版常见位置。
        if let Some(path) = std::env::var_os("PATH") {
            v.extend(std::env::split_paths(&path).map(|d| d.join("steam")));
        }
        v.extend(["/usr/bin/steam", "/usr/games/steam", "/usr/local/bin/steam"].map(PathBuf::from));
        v.dedup();
    }
    v
}

/// 返回第一个存在的常见安装位置。
pub fn detect_exe(program: Program) -> Option<PathBuf> {
    first_existing(candidate_paths(program))
}

fn first_existing(paths: impl IntoIterator<Item = PathBuf>) -> Option<PathBuf> {
    paths.into_iter().find(|p| p.is_file())
}

/// 便于日志输出：隐藏密码后的命令行。
pub fn redacted(args: &[String]) -> String {
    let mut out = Vec::with_capacity(args.len());
    let mut hide_next = false;
    for a in args {
        if hide_next {
            out.push("******".to_string());
            hide_next = false;
        } else {
            hide_next = a == "--password";
            out.push(a.clone());
        }
    }
    out.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(address: &str, password: &str) -> ServerEntry {
        ServerEntry::new("n", address, password, "")
    }

    #[test]
    fn args_without_password() {
        assert_eq!(
            build_args(&entry("a.com:34197", "")),
            ["--mp-connect", "a.com:34197"]
        );
    }

    #[test]
    fn args_with_password() {
        assert_eq!(
            build_args(&entry("a.com", "hunter2")),
            ["--mp-connect", "a.com", "--password", "hunter2"]
        );
    }

    #[test]
    fn password_with_spaces_and_quotes_is_one_arg() {
        let pw = r#"my "secret" pass\ 'word'"#;
        let args = build_args(&entry("[::1]:34197", pw));
        assert_eq!(args.len(), 4);
        assert_eq!(args[3], pw);
    }

    #[test]
    fn whitespace_only_password_is_still_passed() {
        assert_eq!(build_args(&entry("a.com", " ")).len(), 4);
    }

    #[test]
    fn redacts_password() {
        let args = build_args(&entry("a.com", "hunter2"));
        assert_eq!(redacted(&args), "--mp-connect a.com --password ******");
    }

    #[test]
    fn direct_mode_passes_game_args_unchanged() {
        let game = build_args(&entry("a.com", "hunter2"));
        assert_eq!(command_args(LaunchMode::Direct, &game), game);
        assert!(command_args(LaunchMode::Direct, &[]).is_empty());
    }

    #[test]
    fn steam_mode_prefixes_applaunch() {
        let game = build_args(&entry("a.com:34197", "a b"));
        assert_eq!(
            command_args(LaunchMode::Steam, &game),
            [
                "-applaunch",
                "427520",
                "--mp-connect",
                "a.com:34197",
                "--password",
                "a b"
            ]
        );
        assert_eq!(
            command_args(LaunchMode::Steam, &build_args(&entry("a.com", ""))),
            ["-applaunch", "427520", "--mp-connect", "a.com"]
        );
        assert_eq!(
            command_args(LaunchMode::Steam, &[]),
            ["-applaunch", "427520"]
        );
    }

    #[test]
    fn program_for_mode() {
        assert_eq!(Program::for_mode(LaunchMode::Steam), Program::Steam);
        assert_eq!(Program::for_mode(LaunchMode::Direct), Program::Factorio);
    }

    #[test]
    fn check_exe_errors() {
        let p = Program::Factorio;
        assert!(matches!(
            check_exe("  ", p),
            Err(LaunchError::NotConfigured(_))
        ));
        assert!(matches!(
            check_exe("/definitely/not/here/factorio.exe", p),
            Err(LaunchError::NotFound(..))
        ));
        let dir = tempfile::tempdir().unwrap();
        assert!(matches!(
            check_exe(dir.path().to_str().unwrap(), p),
            Err(LaunchError::NotFound(..))
        ));
        let f = dir.path().join(p.file_name());
        std::fs::write(&f, "").unwrap();
        assert_eq!(check_exe(f.to_str().unwrap(), p).unwrap(), f);
        let err = check_exe("", Program::Steam).unwrap_err();
        assert!(err.to_string().contains("Steam"));
    }

    #[test]
    fn first_existing_picks_existing_file() {
        let dir = tempfile::tempdir().unwrap();
        let f = dir.path().join("factorio");
        std::fs::write(&f, "").unwrap();
        let got = first_existing([dir.path().join("missing"), f.clone()]);
        assert_eq!(got, Some(f));
    }

    #[cfg(unix)]
    #[test]
    fn launch_passes_args_verbatim() {
        // 用一个 shell 脚本代替 factorio，把收到的参数逐行写入文件。
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("out.txt");
        let script = dir.path().join("fake-factorio");
        std::fs::write(
            &script,
            format!(
                "#!/bin/sh\nfor a in \"$@\"; do printf '%s\\n' \"$a\"; done > '{}'\npwd >> '{}'\n",
                out.display(),
                out.display()
            ),
        )
        .unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();

        // 以 Steam 方式启动：脚本收到的应是 -applaunch 427520 + 游戏参数。
        let pw = r#"a b "c" $HOME; rm -rf"#;
        let game = build_args(&entry("a.com:34197", pw));
        launch_game(LaunchMode::Steam, script.to_str().unwrap(), &game).unwrap();

        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        let text = loop {
            if let Ok(t) = std::fs::read_to_string(&out) {
                if t.lines().count() == 7 {
                    break t;
                }
            }
            assert!(
                std::time::Instant::now() < deadline,
                "fake factorio did not run"
            );
            std::thread::sleep(std::time::Duration::from_millis(20));
        };
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(
            &lines[..6],
            [
                "-applaunch",
                "427520",
                "--mp-connect",
                "a.com:34197",
                "--password",
                pw
            ]
        );
        assert_eq!(
            std::fs::canonicalize(lines[6]).unwrap(),
            std::fs::canonicalize(dir.path()).unwrap()
        );
    }
}
