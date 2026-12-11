//! 数据结构：服务器条目与数据文件内容。不依赖 UI。

use serde::{Deserialize, Serialize};

/// 当前数据文件格式版本。
pub const CURRENT_VERSION: u32 = 1;

/// 启动游戏的方式。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LaunchMode {
    /// 通过 Steam 客户端启动：`steam -applaunch 427520 <参数>`。
    Steam,
    /// 直接运行 Factorio 可执行文件（独立版 / 非 Steam 版）。
    Direct,
}

/// 一个服务器条目。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerEntry {
    pub id: String,
    pub name: String,
    pub address: String,
    #[serde(default)]
    pub password: String,
    #[serde(default)]
    pub note: String,
}

impl ServerEntry {
    /// 新建条目并自动分配 UUID v4。
    pub fn new(
        name: impl Into<String>,
        address: impl Into<String>,
        password: impl Into<String>,
        note: impl Into<String>,
    ) -> Self {
        Self {
            id: uuid::Uuid::new_v4().to_string(),
            name: name.into(),
            address: address.into(),
            password: password.into(),
            note: note.into(),
        }
    }

    pub fn has_password(&self) -> bool {
        !self.password.is_empty()
    }
}

/// 数据文件的完整内容。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppData {
    pub version: u32,
    /// Factorio 可执行文件路径；空串表示未设置。
    #[serde(default)]
    pub factorio_exe: String,
    /// 启动方式；旧版数据文件中没有此字段，加载后由 [`AppData::infer_launch_mode`] 推断。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub launch_mode: Option<LaunchMode>,
    /// Steam 客户端可执行文件路径；空串表示未设置。
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub steam_exe: String,
    /// 上次选中条目的 id。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_selected: Option<String>,
    #[serde(default)]
    pub servers: Vec<ServerEntry>,
}

impl Default for AppData {
    fn default() -> Self {
        Self {
            version: CURRENT_VERSION,
            factorio_exe: String::new(),
            launch_mode: None,
            steam_exe: String::new(),
            last_selected: None,
            servers: Vec::new(),
        }
    }
}

impl AppData {
    /// 当前启动方式（未设置时视为直接运行）。
    pub fn mode(&self) -> LaunchMode {
        self.launch_mode.unwrap_or(LaunchMode::Direct)
    }

    /// 为没有 `launch_mode` 的数据推断启动方式；返回是否做了修改。
    ///
    /// - 已设置的 exe 路径位于 `steamapps` 目录下 → Steam；
    /// - 已设置了其他 exe 路径 → 直接运行（保持旧版行为）；
    /// - 都没设置时，若找到了 Steam（`steam_found`）→ Steam，否则直接运行。
    pub fn infer_launch_mode(&mut self, steam_found: bool) -> bool {
        if self.launch_mode.is_some() {
            return false;
        }
        let exe = self.factorio_exe.trim();
        let mode = if exe.to_ascii_lowercase().contains("steamapps") {
            LaunchMode::Steam
        } else if !exe.is_empty() {
            LaunchMode::Direct
        } else if steam_found {
            LaunchMode::Steam
        } else {
            LaunchMode::Direct
        };
        self.launch_mode = Some(mode);
        true
    }

    pub fn index_of(&self, id: &str) -> Option<usize> {
        self.servers.iter().position(|s| s.id == id)
    }

    #[cfg(test)]
    pub fn get(&self, id: &str) -> Option<&ServerEntry> {
        self.servers.iter().find(|s| s.id == id)
    }

    /// 上次选中条目的下标（若该条目仍存在）。
    pub fn selected_index(&self) -> Option<usize> {
        self.last_selected
            .as_deref()
            .and_then(|id| self.index_of(id))
    }

    /// 添加条目并返回其 id。
    pub fn add(&mut self, entry: ServerEntry) -> String {
        let id = entry.id.clone();
        self.servers.push(entry);
        id
    }

    /// 用新内容替换同 id 的条目；条目不存在时返回 false。
    pub fn update(&mut self, entry: ServerEntry) -> bool {
        match self.servers.iter_mut().find(|s| s.id == entry.id) {
            Some(slot) => {
                *slot = entry;
                true
            }
            None => false,
        }
    }

    /// 删除条目，返回被删除的条目。若删除的是选中项，则清除选中状态。
    pub fn remove(&mut self, id: &str) -> Option<ServerEntry> {
        let idx = self.index_of(id)?;
        if self.last_selected.as_deref() == Some(id) {
            self.last_selected = None;
        }
        Some(self.servers.remove(idx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_entry_gets_unique_ids() {
        let a = ServerEntry::new("a", "a.com", "", "");
        let b = ServerEntry::new("b", "b.com", "", "");
        assert_ne!(a.id, b.id);
        assert!(uuid::Uuid::parse_str(&a.id).is_ok());
    }

    #[test]
    fn crud() {
        let mut data = AppData::default();
        let id = data.add(ServerEntry::new("a", "a.com", "pw", ""));
        assert!(data.get(&id).unwrap().has_password());

        let mut edited = data.get(&id).unwrap().clone();
        edited.name = "b".into();
        assert!(data.update(edited));
        assert_eq!(data.get(&id).unwrap().name, "b");
        assert!(!data.update(ServerEntry::new("x", "x", "", "")));

        data.last_selected = Some(id.clone());
        assert_eq!(data.selected_index(), Some(0));
        assert!(data.remove(&id).is_some());
        assert_eq!(data.last_selected, None);
        assert!(data.remove(&id).is_none());
    }

    #[test]
    fn infer_launch_mode() {
        let infer = |exe: &str, steam_found: bool| {
            let mut d = AppData {
                factorio_exe: exe.into(),
                ..Default::default()
            };
            assert!(d.infer_launch_mode(steam_found));
            d.mode()
        };
        let steam_path =
            r"C:\Program Files (x86)\Steam\SteamApps\common\Factorio\bin\x64\factorio.exe";
        assert_eq!(infer(steam_path, false), LaunchMode::Steam);
        assert_eq!(
            infer("D:/Games/Factorio/bin/x64/factorio.exe", true),
            LaunchMode::Direct
        );
        assert_eq!(infer("", true), LaunchMode::Steam);
        assert_eq!(infer("", false), LaunchMode::Direct);

        let mut d = AppData {
            launch_mode: Some(LaunchMode::Direct),
            ..Default::default()
        };
        assert!(!d.infer_launch_mode(true));
        assert_eq!(d.mode(), LaunchMode::Direct);
    }
}
