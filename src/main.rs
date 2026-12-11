#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod config;
mod launcher;
mod model;
mod validate;

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

// 仅用于在 Linux 上启用 fontconfig 的 dlopen 特性（见 Cargo.toml）。
#[cfg(target_os = "linux")]
use fontique as _;

use config::{ConfigError, Paths, Startup};
use launcher::Program;
use model::{AppData, LaunchMode, ServerEntry};

slint::include_modules!();

/// 窗口的应用 ID（Wayland 的 app_id / X11 的 WM_CLASS），供桌面环境匹配图标、
/// `.desktop` 文件和窗口规则。仅在 Linux 等 freedesktop 平台上生效。
const APP_ID: &str = "factorio_launcher";

/// 应用状态。`data` 为 `None` 表示数据文件无法使用，此时绝不写入 `data_path`。
struct App {
    paths: Paths,
    data_path: PathBuf,
    data: Option<AppData>,
    data_error: String,
    /// 正在编辑的条目 id；`None` 表示新增。
    editing_id: Option<String>,
}

type State = Rc<RefCell<App>>;

fn main() -> Result<(), slint::PlatformError> {
    // 默认输出 info 级别日志；仍可用 RUST_LOG 环境变量覆盖。
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();

    let paths = Paths::system().unwrap_or_else(|e| {
        log::error!("{e}，改用程序所在目录");
        let dir = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(Path::to_path_buf))
            .unwrap_or_default();
        Paths::in_dir(&dir)
    });

    let mut app = App {
        data_path: paths.default_data.clone(),
        paths,
        data: None,
        data_error: String::new(),
        editing_id: None,
    };
    match config::startup(&app.paths) {
        Startup::Ready { data_path, data } => {
            app.data_path = data_path;
            app.data = Some(data);
        }
        Startup::Failed { data_path, error } => {
            log::error!("{error}");
            app.data_path = data_path;
            app.data_error = error.to_string();
        }
    }

    let ui = AppWindow::new()?;
    // 必须在平台初始化（AppWindow::new）之后、窗口显示之前设置。
    if let Err(e) = slint::set_xdg_app_id(APP_ID) {
        log::warn!("无法设置窗口 app_id：{e}");
    }

    // 首次使用时自动探测路径、推断启动方式。
    let mut detect_note = None;
    if let Some(data) = app.data.as_mut() {
        let notes = auto_configure(data);
        if !notes.is_empty() {
            detect_note = Some(notes.join("；"));
            persist(&ui, &app);
        }
    }

    refresh(&ui, &app);
    sync_settings(&ui, &app);
    if let Some(note) = detect_note {
        ui.set_status_text(note.into());
    }

    let state: State = Rc::new(RefCell::new(app));
    wire_callbacks(&ui, &state);
    ui.run()
}

/// 为未设置的项自动探测 Steam / Factorio 路径并推断启动方式。
/// 返回给用户看的提示（为空表示没有任何修改）。
fn auto_configure(data: &mut AppData) -> Vec<String> {
    let mut notes = Vec::new();
    for program in [Program::Steam, Program::Factorio] {
        if !path_of(data, program).is_empty() {
            continue;
        }
        if let Some(found) = launcher::detect_exe(program) {
            *path_of_mut(data, program) = found.display().to_string();
            notes.push(format!("已自动检测到 {program}：{}", found.display()));
        }
    }
    if data.infer_launch_mode(!data.steam_exe.is_empty()) {
        let mode = match data.mode() {
            LaunchMode::Steam => "通过 Steam 启动",
            LaunchMode::Direct => "直接运行 Factorio",
        };
        notes.push(format!("启动方式：{mode}（可在设置中修改）"));
    }
    notes
}

fn path_of(data: &AppData, program: Program) -> &str {
    match program {
        Program::Factorio => &data.factorio_exe,
        Program::Steam => &data.steam_exe,
    }
}

fn path_of_mut(data: &mut AppData, program: Program) -> &mut String {
    match program {
        Program::Factorio => &mut data.factorio_exe,
        Program::Steam => &mut data.steam_exe,
    }
}

fn mode_to_index(mode: LaunchMode) -> i32 {
    match mode {
        LaunchMode::Steam => 0,
        LaunchMode::Direct => 1,
    }
}

fn mode_from_index(index: i32) -> LaunchMode {
    if index == 0 {
        LaunchMode::Steam
    } else {
        LaunchMode::Direct
    }
}

// ---------------------------------------------------------------------------
// UI 同步
// ---------------------------------------------------------------------------

fn to_item(e: &ServerEntry) -> ServerItem {
    ServerItem {
        id: e.id.as_str().into(),
        name: e.name.as_str().into(),
        address: e.address.as_str().into(),
        password: e.password.as_str().into(),
        note: e.note.as_str().into(),
        has_password: e.has_password(),
    }
}

/// 把 Rust 状态同步到 UI（不含 exe 路径输入框，避免打断用户输入）。
fn refresh(ui: &AppWindow, app: &App) {
    ui.set_data_path(app.data_path.display().to_string().into());
    match &app.data {
        Some(data) => {
            ui.set_data_ok(true);
            ui.set_data_error(SharedString::new());
            let items: Vec<ServerItem> = data.servers.iter().map(to_item).collect();
            ui.set_servers(ModelRc::new(VecModel::from(items)));
            ui.set_selected_index(data.selected_index().map_or(-1, |i| i as i32));
        }
        None => {
            ui.set_data_ok(false);
            ui.set_data_error(app.data_error.as_str().into());
            ui.set_servers(ModelRc::default());
            ui.set_selected_index(-1);
        }
    }
}

/// 把设置项（启动方式、各可执行文件路径）同步到 UI。
fn sync_settings(ui: &AppWindow, app: &App) {
    let Some(data) = &app.data else {
        ui.set_exe_path(SharedString::new());
        ui.set_steam_path(SharedString::new());
        return;
    };
    ui.set_exe_path(data.factorio_exe.as_str().into());
    ui.set_steam_path(data.steam_exe.as_str().into());
    ui.set_launch_mode(mode_to_index(data.mode()));
}

fn show_modal(
    ui: &AppWindow,
    kind: &str,
    title: &str,
    message: &str,
    primary: &str,
    secondary: &str,
) {
    ui.set_modal_kind(kind.into());
    ui.set_modal_title(title.into());
    ui.set_modal_message(message.into());
    ui.set_modal_primary(primary.into());
    ui.set_modal_secondary(secondary.into());
    ui.set_modal_visible(true);
}

fn show_error(ui: &AppWindow, title: &str, message: impl std::fmt::Display) {
    show_modal(ui, "info", title, &message.to_string(), "确定", "");
}

/// 保存数据文件；失败时提示用户。
fn persist(ui: &AppWindow, app: &App) -> bool {
    let Some(data) = &app.data else {
        return false;
    };
    match config::save_data(&app.data_path, data) {
        Ok(()) => true,
        Err(e) => {
            log::error!("保存失败：{e}");
            show_error(ui, "保存失败", format!("{e}\n\n本次修改仅在内存中生效。"));
            false
        }
    }
}

// ---------------------------------------------------------------------------
// 文件对话框
// ---------------------------------------------------------------------------

fn toml_dialog(start: &Path) -> rfd::FileDialog {
    let mut d = rfd::FileDialog::new().add_filter("TOML 数据文件", &["toml"]);
    if let Some(dir) = start.parent().filter(|p| p.is_dir()) {
        d = d.set_directory(dir);
    }
    d
}

fn pick_data_file_to_open(start: &Path) -> Option<PathBuf> {
    toml_dialog(start).set_title("打开已有数据文件").pick_file()
}

fn pick_data_file_to_save(start: &Path) -> Option<PathBuf> {
    let name = start
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "servers.toml".into());
    toml_dialog(start)
        .set_title("选择数据文件保存位置")
        .set_file_name(name)
        .save_file()
        .map(|p| {
            if p.extension().is_none() {
                p.with_extension("toml")
            } else {
                p
            }
        })
}

// ---------------------------------------------------------------------------
// 回调
// ---------------------------------------------------------------------------

/// 为回调生成闭包：自动升级 UI 弱引用并克隆状态。
macro_rules! handler {
    ($ui:expr, $state:expr, |$u:ident, $s:ident $(, $arg:ident : $ty:ty)*| $body:block) => {{
        let weak = $ui.as_weak();
        let $s = $state.clone();
        move |$($arg: $ty),*| {
            let Some($u) = weak.upgrade() else { return Default::default() };
            $body
        }
    }};
}

fn wire_callbacks(ui: &AppWindow, state: &State) {
    ui.on_check_address(|addr| match validate::validate_address(&addr) {
        Ok(()) => SharedString::new(),
        Err(e) => e.to_string().into(),
    });

    ui.on_check_exe(|path| match launcher::check_exe(&path, Program::Factorio) {
        Ok(_) => SharedString::new(),
        Err(e) => e.to_string().into(),
    });

    ui.on_check_steam(|path| match launcher::check_exe(&path, Program::Steam) {
        Ok(_) => SharedString::new(),
        Err(e) => e.to_string().into(),
    });

    ui.on_launch_mode_changed(handler!(ui, state, |ui, state, index: i32| {
        let mut app = state.borrow_mut();
        let Some(data) = app.data.as_mut() else {
            return;
        };
        let mode = mode_from_index(index);
        if data.launch_mode != Some(mode) {
            data.launch_mode = Some(mode);
            persist(&ui, &app);
        }
    }));

    ui.on_select(handler!(ui, state, |ui, state, index: i32| {
        let mut app = state.borrow_mut();
        let Some(data) = app.data.as_mut() else {
            return;
        };
        let Some(entry) = usize::try_from(index)
            .ok()
            .and_then(|i| data.servers.get(i))
        else {
            return;
        };
        if data.last_selected.as_deref() != Some(entry.id.as_str()) {
            data.last_selected = Some(entry.id.clone());
            persist(&ui, &app);
        }
        ui.set_selected_index(index);
    }));

    ui.on_add_server(handler!(ui, state, |ui, state| {
        state.borrow_mut().editing_id = None;
        open_form(&ui, "新增服务器", None);
    }));

    ui.on_edit_server(handler!(ui, state, |ui, state| {
        let mut app = state.borrow_mut();
        let Some(entry) = selected_entry(&ui, &app).cloned() else {
            return;
        };
        app.editing_id = Some(entry.id.clone());
        open_form(&ui, "编辑服务器", Some(&entry));
    }));

    ui.on_form_submit(handler!(ui, state, |ui, state| {
        let name = ui.get_form_name().trim().to_string();
        let address = ui.get_form_address().trim().to_string();
        if name.is_empty() {
            ui.set_form_error("名称不能为空".into());
            return;
        }
        if let Err(e) = validate::validate_address(&address) {
            ui.set_form_error(e.to_string().into());
            return;
        }
        let password = ui.get_form_password().to_string();
        let note = ui.get_form_note().to_string();

        let mut app = state.borrow_mut();
        let editing = app.editing_id.take();
        let Some(data) = app.data.as_mut() else {
            return;
        };
        match editing {
            Some(id) => {
                let updated = ServerEntry {
                    id,
                    name,
                    address,
                    password,
                    note,
                };
                if !data.update(updated) {
                    ui.set_form_error("该条目已不存在".into());
                    return;
                }
            }
            None => {
                let id = data.add(ServerEntry::new(name, address, password, note));
                data.last_selected = Some(id);
            }
        }
        ui.set_form_visible(false);
        persist(&ui, &app);
        refresh(&ui, &app);
    }));

    ui.on_request_delete(handler!(ui, state, |ui, state| {
        let app = state.borrow();
        let Some(entry) = selected_entry(&ui, &app) else {
            return;
        };
        show_modal(
            &ui,
            "delete",
            "删除服务器",
            &format!("确定要删除「{}」吗？此操作无法撤销。", entry.name),
            "删除",
            "取消",
        );
    }));

    ui.on_delete_confirmed(handler!(ui, state, |ui, state| {
        let mut app = state.borrow_mut();
        let Some(id) = selected_entry(&ui, &app).map(|e| e.id.clone()) else {
            return;
        };
        let Some(data) = app.data.as_mut() else {
            return;
        };
        let Some(idx) = data.index_of(&id) else {
            return;
        };
        data.remove(&id);
        // 选中相邻的条目，方便连续操作。
        let next = idx.min(data.servers.len().saturating_sub(1));
        data.last_selected = data.servers.get(next).map(|e| e.id.clone());
        persist(&ui, &app);
        refresh(&ui, &app);
    }));

    ui.on_launch_join(handler!(ui, state, |ui, state| {
        let app = state.borrow();
        let Some(data) = &app.data else { return };
        let Some(entry) = selected_entry(&ui, &app) else {
            return;
        };
        let args = launcher::build_args(entry);
        do_launch(
            &ui,
            data,
            &args,
            &format!("已启动 Factorio，正在加入「{}」", entry.name),
        );
    }));

    ui.on_launch_only(handler!(ui, state, |ui, state| {
        let app = state.borrow();
        let Some(data) = &app.data else { return };
        do_launch(&ui, data, &[], "已启动 Factorio");
    }));

    for program in [Program::Factorio, Program::Steam] {
        let edited = handler!(ui, state, |ui, state, text: SharedString| {
            set_path(&ui, &state, program, text.trim().to_string(), false);
        });
        let browse = handler!(ui, state, |ui, state| {
            browse_path(&ui, &state, program);
        });
        let detect = handler!(ui, state, |ui, state| {
            detect_path(&ui, &state, program);
        });
        match program {
            Program::Factorio => {
                ui.on_exe_edited(edited);
                ui.on_browse_exe(browse);
                ui.on_detect_exe(detect);
            }
            Program::Steam => {
                ui.on_steam_edited(edited);
                ui.on_browse_steam(browse);
                ui.on_detect_steam(detect);
            }
        }
    }

    ui.on_save_as(handler!(ui, state, |ui, state| {
        let start = state.borrow().data_path.clone();
        let Some(path) = pick_data_file_to_save(&start) else {
            return;
        };
        let mut app = state.borrow_mut();
        let Some(data) = &app.data else { return };
        if let Err(e) = config::save_data(&path, data) {
            show_error(&ui, "另存失败", e);
            return;
        }
        app.data_path = path;
        update_bootstrap(&ui, &app);
        refresh(&ui, &app);
        ui.set_status_text(format!("数据已另存到 {}", app.data_path.display()).into());
    }));

    ui.on_open_existing(handler!(ui, state, |ui, state| {
        open_existing(&ui, &state);
    }));

    ui.on_recover_open(handler!(ui, state, |ui, state| {
        open_existing(&ui, &state);
    }));

    ui.on_recover_new(handler!(ui, state, |ui, state| {
        let start = state.borrow().data_path.clone();
        let Some(path) = pick_data_file_to_save(&start) else {
            return;
        };
        if path.exists() {
            show_error(
                &ui,
                "文件已存在",
                format!(
                    "{}\n已经存在。为避免覆盖已有数据，请换一个文件名，或使用「重新选择…」打开它。",
                    path.display()
                ),
            );
            return;
        }
        let mut data = AppData::default();
        auto_configure(&mut data);
        if let Err(e) = config::save_data(&path, &data) {
            show_error(&ui, "新建失败", e);
            return;
        }
        let mut app = state.borrow_mut();
        app.data_path = path;
        app.data = Some(data);
        app.data_error.clear();
        update_bootstrap(&ui, &app);
        refresh(&ui, &app);
        sync_settings(&ui, &app);
        ui.set_page(0);
        ui.set_status_text(format!("已新建数据文件 {}", app.data_path.display()).into());
    }));
}

fn selected_entry<'a>(ui: &AppWindow, app: &'a App) -> Option<&'a ServerEntry> {
    let idx = usize::try_from(ui.get_selected_index()).ok()?;
    app.data.as_ref()?.servers.get(idx)
}

fn open_form(ui: &AppWindow, title: &str, entry: Option<&ServerEntry>) {
    ui.set_form_title(title.into());
    ui.set_form_name(entry.map_or("", |e| e.name.as_str()).into());
    ui.set_form_address(entry.map_or("", |e| e.address.as_str()).into());
    ui.set_form_password(entry.map_or("", |e| e.password.as_str()).into());
    ui.set_form_note(entry.map_or("", |e| e.note.as_str()).into());
    ui.set_form_error(SharedString::new());
    ui.set_form_visible(true);
}

/// 按当前启动方式启动 Factorio；成功后关闭启动器，失败时向用户显示错误并保持打开。
fn do_launch(ui: &AppWindow, data: &AppData, game_args: &[String], success: &str) {
    let mode = data.mode();
    let program = Program::for_mode(mode);
    match launcher::launch_game(mode, path_of(data, program), game_args) {
        Ok(()) => {
            ui.set_status_text(success.into());
            // 游戏已在独立进程中启动，所有数据也已即时保存，启动器可以直接退出，
            // 把窗口交给游戏。失败时保持打开，以便用户看到错误提示。
            log::info!("启动成功，关闭启动器");
            if let Err(e) = slint::quit_event_loop() {
                log::warn!("无法退出事件循环：{e}");
            }
        }
        Err(e) if e.needs_settings() => show_modal(
            ui,
            "need-settings",
            "无法启动 Factorio",
            &format!(
                "{e}\n\n请在设置中选择 {}，或切换启动方式。",
                program.file_name()
            ),
            "去设置",
            "关闭",
        ),
        Err(e) => show_error(ui, "无法启动 Factorio", e),
    }
}

/// 修改 Steam / Factorio 路径并立即保存。`sync_input` 为 true 时同时更新输入框。
fn set_path(ui: &AppWindow, state: &State, program: Program, path: String, sync_input: bool) {
    let mut app = state.borrow_mut();
    let Some(data) = app.data.as_mut() else {
        return;
    };
    let slot = path_of_mut(data, program);
    if *slot != path {
        *slot = path;
        persist(ui, &app);
    }
    if sync_input {
        sync_settings(ui, &app);
    }
}

/// 用文件选择对话框选择 Steam / Factorio 可执行文件。
fn browse_path(ui: &AppWindow, state: &State, program: Program) {
    let current = state
        .borrow()
        .data
        .as_ref()
        .map(|d| path_of(d, program).to_string())
        .unwrap_or_default();
    let mut dialog = rfd::FileDialog::new().set_title(format!("选择 {program} 可执行文件"));
    if cfg!(windows) {
        dialog = dialog.add_filter(program.file_name(), &["exe"]);
    }
    if let Some(dir) = Path::new(&current).parent().filter(|p| p.is_dir()) {
        dialog = dialog.set_directory(dir);
    }
    if let Some(path) = dialog.pick_file() {
        set_path(ui, state, program, path.display().to_string(), true);
    }
}

/// 在常见位置探测 Steam / Factorio；找不到时列出查找过的位置。
fn detect_path(ui: &AppWindow, state: &State, program: Program) {
    match launcher::detect_exe(program) {
        Some(path) => {
            set_path(ui, state, program, path.display().to_string(), true);
            ui.set_status_text(format!("已检测到 {program}：{}", path.display()).into());
        }
        None => {
            let list = launcher::candidate_paths(program)
                .iter()
                .map(|p| format!("• {}", p.display()))
                .collect::<Vec<_>>()
                .join("\n");
            show_error(
                ui,
                &format!("未找到 {program}"),
                format!(
                    "以下常见位置都没有找到 {}：\n{list}\n\n请点击「浏览…」手动选择。",
                    program.file_name()
                ),
            );
        }
    }
}

/// 让引导文件指向当前数据文件；失败时提示（数据本身已保存）。
fn update_bootstrap(ui: &AppWindow, app: &App) {
    if let Err(e) = config::point_bootstrap_to(&app.paths, &app.data_path) {
        show_error(
            ui,
            "无法更新引导文件",
            format!("{e}\n\n本次运行将使用新的数据文件，但下次启动时可能仍会打开旧位置。"),
        );
    }
}

/// 选择并切换到一个已有的数据文件。加载失败时保持当前状态不变。
fn open_existing(ui: &AppWindow, state: &State) {
    let start = state.borrow().data_path.clone();
    let Some(path) = pick_data_file_to_open(&start) else {
        return;
    };
    let data = match config::load_data(&path) {
        Ok(d) => d,
        Err(e) => {
            let hint = match e {
                ConfigError::Parse { .. } => "\n\n该文件不会被修改。",
                _ => "",
            };
            show_error(ui, "无法打开数据文件", format!("{e}{hint}"));
            return;
        }
    };
    let mut app = state.borrow_mut();
    app.data_path = path;
    app.data = Some(data);
    app.data_error.clear();
    update_bootstrap(ui, &app);
    refresh(ui, &app);
    sync_settings(ui, &app);
    ui.set_page(0);
    ui.set_status_text(format!("已打开 {}", app.data_path.display()).into());
}
