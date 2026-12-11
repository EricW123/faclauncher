//! 引导文件 / 数据文件的读写、默认路径与原子保存。不依赖 UI。
//!
//! - 引导文件位置固定：`<系统配置目录>/factorio-launcher/launcher.toml`，只记录数据文件路径。
//! - 数据文件位置可自定义，默认与引导文件同目录的 `servers.toml`。

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::model::{AppData, CURRENT_VERSION};

const APP_DIR_NAME: &str = "factorio-launcher";
const BOOTSTRAP_FILE: &str = "launcher.toml";
const DEFAULT_DATA_FILE: &str = "servers.toml";

#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("无法确定系统配置目录")]
    NoConfigDir,
    #[error("数据文件不存在：{}", .0.display())]
    NotFound(PathBuf),
    #[error("无法读写文件 {}：{source}", .path.display())]
    Io {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("文件格式错误（{}）：{message}", .path.display())]
    Parse { path: PathBuf, message: String },
    #[error("数据文件版本为 {found}，高于本程序支持的版本 {CURRENT_VERSION}，请升级启动器")]
    UnsupportedVersion { found: u32 },
    #[error("序列化失败：{0}")]
    Serialize(#[from] toml::ser::Error),
}

impl ConfigError {
    fn io(path: &Path, source: io::Error) -> Self {
        Self::Io {
            path: path.to_path_buf(),
            source,
        }
    }
}

pub type Result<T> = std::result::Result<T, ConfigError>;

/// 引导文件内容。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Bootstrap {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data_file: Option<PathBuf>,
}

/// 引导文件与默认数据文件的位置。
#[derive(Debug, Clone)]
pub struct Paths {
    pub bootstrap: PathBuf,
    pub default_data: PathBuf,
}

impl Paths {
    /// 系统配置目录下的标准位置（Windows：`%APPDATA%\factorio-launcher\config\`）。
    pub fn system() -> Result<Self> {
        let dirs =
            directories::ProjectDirs::from("", "", APP_DIR_NAME).ok_or(ConfigError::NoConfigDir)?;
        Ok(Self::in_dir(dirs.config_dir()))
    }

    /// 以指定目录为配置目录（测试用）。
    pub fn in_dir(dir: &Path) -> Self {
        Self {
            bootstrap: dir.join(BOOTSTRAP_FILE),
            default_data: dir.join(DEFAULT_DATA_FILE),
        }
    }
}

/// 原子写入：先写 `<path>.tmp`，刷盘后 rename 覆盖目标文件。
pub fn atomic_write(path: &Path, contents: &[u8]) -> Result<()> {
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent).map_err(|e| ConfigError::io(parent, e))?;
    }
    let mut tmp_name = path.as_os_str().to_owned();
    tmp_name.push(".tmp");
    let tmp = PathBuf::from(tmp_name);

    let write = || -> io::Result<()> {
        let mut f = fs::File::create(&tmp)?;
        f.write_all(contents)?;
        f.sync_all()?;
        Ok(())
    };
    if let Err(e) = write() {
        let _ = fs::remove_file(&tmp);
        return Err(ConfigError::io(&tmp, e));
    }
    fs::rename(&tmp, path).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        ConfigError::io(path, e)
    })
}

/// 读取引导文件；文件不存在时返回默认值。
pub fn load_bootstrap(path: &Path) -> Result<Bootstrap> {
    match fs::read_to_string(path) {
        Ok(text) => toml::from_str(&text).map_err(|e| ConfigError::Parse {
            path: path.to_path_buf(),
            message: e.message().to_string(),
        }),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Bootstrap::default()),
        Err(e) => Err(ConfigError::io(path, e)),
    }
}

pub fn save_bootstrap(path: &Path, bootstrap: &Bootstrap) -> Result<()> {
    let text = toml::to_string_pretty(bootstrap)?;
    atomic_write(path, text.as_bytes())
}

/// 读取数据文件。文件不存在、解析失败、版本过高都会返回错误，调用方据此提示用户。
pub fn load_data(path: &Path) -> Result<AppData> {
    let text = match fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            return Err(ConfigError::NotFound(path.to_path_buf()))
        }
        Err(e) => return Err(ConfigError::io(path, e)),
    };
    let data: AppData = toml::from_str(&text).map_err(|e| ConfigError::Parse {
        path: path.to_path_buf(),
        message: e.to_string(),
    })?;
    if data.version > CURRENT_VERSION {
        return Err(ConfigError::UnsupportedVersion {
            found: data.version,
        });
    }
    Ok(data)
}

pub fn save_data(path: &Path, data: &AppData) -> Result<()> {
    let text = toml::to_string_pretty(data)?;
    atomic_write(path, text.as_bytes())
}

/// 启动时加载的结果。
#[derive(Debug)]
pub enum Startup {
    /// 数据已加载（或首次运行，已在默认位置新建空数据文件）。
    Ready { data_path: PathBuf, data: AppData },
    /// 数据文件无法使用。此时绝不能写入 `data_path`。
    Failed {
        data_path: PathBuf,
        error: ConfigError,
    },
}

/// 按引导文件定位并加载数据文件。
///
/// 只有在引导文件未指定自定义路径、且默认数据文件不存在（即首次运行）时，
/// 才会自动新建空数据文件；其他任何失败都交由用户处理。
pub fn startup(paths: &Paths) -> Startup {
    let bootstrap = load_bootstrap(&paths.bootstrap).unwrap_or_else(|e| {
        log::warn!("引导文件读取失败，使用默认数据文件位置：{e}");
        Bootstrap::default()
    });
    let custom = bootstrap.data_file.is_some();
    let data_path = bootstrap
        .data_file
        .unwrap_or_else(|| paths.default_data.clone());

    match load_data(&data_path) {
        Ok(data) => Startup::Ready { data_path, data },
        Err(ConfigError::NotFound(_)) if !custom => {
            let data = AppData::default();
            match save_data(&data_path, &data) {
                Ok(()) => Startup::Ready { data_path, data },
                Err(error) => Startup::Failed { data_path, error },
            }
        }
        Err(error) => Startup::Failed { data_path, error },
    }
}

/// 让引导文件指向 `data_path`。
pub fn point_bootstrap_to(paths: &Paths, data_path: &Path) -> Result<()> {
    save_bootstrap(
        &paths.bootstrap,
        &Bootstrap {
            data_file: Some(data_path.to_path_buf()),
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{LaunchMode, ServerEntry};

    fn sample() -> AppData {
        let mut data = AppData {
            factorio_exe: "C:/Games/Factorio/bin/x64/factorio.exe".into(),
            launch_mode: Some(LaunchMode::Steam),
            steam_exe: "C:/Program Files (x86)/Steam/steam.exe".into(),
            ..Default::default()
        };
        let id = data.add(ServerEntry::new(
            "朋友的 SE 服",
            "example.com:34197",
            "hun\"ter 2",
            "备注",
        ));
        data.add(ServerEntry::new("无密码", "1.2.3.4", "", ""));
        data.last_selected = Some(id);
        data
    }

    #[test]
    fn data_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sub/servers.toml");
        let data = sample();
        save_data(&path, &data).unwrap();
        assert_eq!(load_data(&path).unwrap(), data);
        // 临时文件已被 rename 掉
        assert!(!dir.path().join("sub/servers.toml.tmp").exists());
    }

    #[test]
    fn data_format_matches_spec() {
        let text = r#"
            version = 1
            factorio_exe = "C:/factorio.exe"
            last_selected = "abc"

            [[servers]]
            id = "abc"
            name = "朋友的 SE 服"
            address = "example.com:34197"
            password = "hunter2"
            note = ""

            [[servers]]
            id = "def"
            name = "缺省字段"
            address = "a.com"
        "#;
        let data: AppData = toml::from_str(text).unwrap();
        assert_eq!(data.servers.len(), 2);
        assert_eq!(data.servers[0].password, "hunter2");
        assert_eq!(data.servers[1].password, "");
        assert_eq!(data.selected_index(), Some(0));
        // 旧版文件没有启动方式字段
        assert_eq!(data.launch_mode, None);
        assert_eq!(data.steam_exe, "");
    }

    #[test]
    fn launch_mode_format() {
        let text = r#"
            version = 1
            launch_mode = "direct"
            steam_exe = "/usr/bin/steam"
        "#;
        let data: AppData = toml::from_str(text).unwrap();
        assert_eq!(data.launch_mode, Some(LaunchMode::Direct));
        assert_eq!(data.steam_exe, "/usr/bin/steam");

        let out = toml::to_string(&sample()).unwrap();
        assert!(out.contains(r#"launch_mode = "steam""#), "{out}");
        assert!(toml::from_str::<AppData>(
            r#"version = 1
launch_mode = "bogus""#
        )
        .is_err());
    }

    #[test]
    fn load_missing_file() {
        let dir = tempfile::tempdir().unwrap();
        let err = load_data(&dir.path().join("nope.toml")).unwrap_err();
        assert!(matches!(err, ConfigError::NotFound(_)));
    }

    #[test]
    fn load_corrupt_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("bad.toml");
        fs::write(&path, "this is = = not toml").unwrap();
        assert!(matches!(load_data(&path), Err(ConfigError::Parse { .. })));
    }

    #[test]
    fn load_newer_version() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("v99.toml");
        fs::write(&path, "version = 99").unwrap();
        assert!(matches!(
            load_data(&path),
            Err(ConfigError::UnsupportedVersion { found: 99 })
        ));
    }

    #[test]
    fn bootstrap_roundtrip_and_missing() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("launcher.toml");
        assert_eq!(load_bootstrap(&path).unwrap(), Bootstrap::default());
        let b = Bootstrap {
            data_file: Some(PathBuf::from("D:/sync/factorio-servers.toml")),
        };
        save_bootstrap(&path, &b).unwrap();
        assert_eq!(load_bootstrap(&path).unwrap(), b);
    }

    #[test]
    fn startup_first_run_creates_default() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::in_dir(dir.path());
        match startup(&paths) {
            Startup::Ready { data_path, data } => {
                assert_eq!(data_path, paths.default_data);
                assert_eq!(data, AppData::default());
                assert!(data_path.exists());
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn startup_follows_bootstrap() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::in_dir(&dir.path().join("cfg"));
        let custom = dir.path().join("sync/servers.toml");
        let expected = sample();
        save_data(&custom, &expected).unwrap();
        point_bootstrap_to(&paths, &custom).unwrap();
        match startup(&paths) {
            Startup::Ready { data_path, data } => {
                assert_eq!(data_path, custom);
                assert_eq!(data, expected);
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn startup_missing_custom_file_fails_without_creating() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::in_dir(dir.path());
        let custom = dir.path().join("gone.toml");
        point_bootstrap_to(&paths, &custom).unwrap();
        assert!(matches!(
            startup(&paths),
            Startup::Failed {
                error: ConfigError::NotFound(_),
                ..
            }
        ));
        assert!(!custom.exists());
    }

    #[test]
    fn startup_corrupt_file_is_not_overwritten() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::in_dir(dir.path());
        let garbage = "[[[ broken";
        fs::write(&paths.default_data, garbage).unwrap();
        assert!(matches!(
            startup(&paths),
            Startup::Failed {
                error: ConfigError::Parse { .. },
                ..
            }
        ));
        assert_eq!(fs::read_to_string(&paths.default_data).unwrap(), garbage);
    }
}
