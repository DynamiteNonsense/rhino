use std::path::{Path, PathBuf};

use egui::{Align, Key, Layout, Modifiers, RichText};
use rhino_core::{Edit, Id, Project};
use rhino_egui::TextureCache;
use rhino_logic::{Game, ScriptRegistry};
use rhino_mcp::BridgeRequest;
use rhino_render::Camera2D;

use crate::ai_ui::{self, AiState};
use crate::code_ui::{self, CodeState};
use crate::console::{Console, Level};
use crate::events_ui::{self, EventsState};
use crate::history::History;
use crate::mcp_host::McpHost;
use crate::palette::{self, PaletteState};
use crate::scaffold;
use crate::settings::Settings;
use crate::theme;
use crate::viewport::{self, ViewportState};
use crate::{inspector, objects};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Selection {
    None,
    Instance(Id),
    ObjectType(Id),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BottomTab {
    Events,
    Code,
    Ai,
    Console,
}

/// Что сделать после вопроса о несохранённых изменениях.
#[derive(Clone, Debug)]
pub enum AfterConfirm {
    NewProject,
    OpenDialog,
}

pub struct PlayState {
    pub game: Game,
    pub camera: Camera2D,
    pub paused: bool,
}

pub struct EditorApp {
    pub project: Project,
    pub project_path: Option<PathBuf>,
    pub dirty: bool,
    pub scene: Id,
    pub selection: Selection,
    pub history: History,
    pub viewport: ViewportState,
    pub play: Option<PlayState>,
    pub bottom_open: bool,
    pub bottom_tab: BottomTab,
    pub console: Console,
    pub code: CodeState,
    pub ai: AiState,
    pub events: EventsState,
    pub mcp: McpHost,
    pub palette: PaletteState,
    pub textures: TextureCache,
    pub settings: Settings,
    pub show_settings: bool,
    pub confirm: Option<AfterConfirm>,
    pub toast: Option<(String, f64)>,
    pub time: f64,
    pending: Vec<(Edit, Option<String>)>,
    last_title: String,
}

impl EditorApp {
    pub fn new(cc: &eframe::CreationContext<'_>, path: Option<PathBuf>) -> Self {
        theme::apply(&cc.egui_ctx);
        let settings = Settings::load();
        let mut mcp = McpHost::new(cc.egui_ctx.clone());
        if settings.mcp_enabled {
            mcp.start(settings.mcp_port);
        }
        let project = Project::example();
        let scene = project.start_scene_id().unwrap_or_default();

        let mut app = EditorApp {
            project,
            project_path: None,
            dirty: false,
            scene,
            selection: Selection::None,
            history: History::default(),
            viewport: ViewportState::new(settings.grid_size, settings.snap),
            play: None,
            bottom_open: true,
            bottom_tab: BottomTab::Events,
            console: Console::default(),
            code: CodeState::default(),
            ai: AiState::default(),
            events: EventsState::default(),
            mcp,
            palette: PaletteState::default(),
            textures: TextureCache::new(PathBuf::from(".")),
            settings,
            show_settings: false,
            confirm: None,
            toast: None,
            time: 0.0,
            pending: Vec::new(),
            last_title: String::new(),
        };
        let status = app.mcp.status.clone();
        app.console.info(status);

        let to_open = path.or_else(|| app.settings.recent.first().cloned());
        match to_open {
            Some(p) if p.exists() => app.open_path(&p),
            _ => app.console.info("Открыт пример проекта. Сохраните его в папку, чтобы появился код на Rust."),
        }
        app
    }

    // ---------- Правки ----------

    /// Поставить правку в очередь. Применится в конце кадра.
    pub fn queue(&mut self, edit: Edit) {
        self.pending.push((edit, None));
    }

    /// То же, но правки с одинаковым ключом склеиваются в один шаг отмены.
    pub fn queue_merge(&mut self, edit: Edit, key: impl Into<String>) {
        self.pending.push((edit, Some(key.into())));
    }

    /// Применить правку сразу и получить результат, например номер нового объекта.
    pub fn apply_now(&mut self, edit: Edit, merge_key: Option<String>) -> Result<Option<Id>, String> {
        let before = self.project.clone();
        match self.project.apply(edit) {
            Ok(id) => {
                self.history.record(before, merge_key, self.time);
                self.dirty = true;
                self.fix_selection();
                Ok(id)
            }
            Err(e) => {
                self.project = before;
                Err(e)
            }
        }
    }

    fn flush(&mut self) {
        for (edit, key) in std::mem::take(&mut self.pending) {
            if let Err(e) = self.apply_now(edit, key) {
                self.console.warn(e.clone());
                self.notify(e);
            }
        }
    }

    pub fn undo(&mut self) {
        if self.history.undo(&mut self.project) {
            self.dirty = true;
            self.fix_selection();
        }
    }

    pub fn redo(&mut self) {
        if self.history.redo(&mut self.project) {
            self.dirty = true;
            self.fix_selection();
        }
    }

    /// После отмены или чужой правки выделение может указывать в пустоту.
    fn fix_selection(&mut self) {
        if self.project.scene(self.scene).is_none() {
            self.scene = self.project.start_scene_id().unwrap_or_default();
        }
        let valid = match self.selection {
            Selection::None => true,
            Selection::Instance(id) => self
                .project
                .scene(self.scene)
                .map(|s| s.instance(id).is_some())
                .unwrap_or(false),
            Selection::ObjectType(id) => self.project.object_type(id).is_some(),
        };
        if !valid {
            self.selection = Selection::None;
        }
    }

    pub fn switch_scene(&mut self, id: Id) {
        if self.scene != id {
            self.scene = id;
            self.selection = Selection::None;
            self.viewport.request_fit();
        }
    }

    pub fn notify(&mut self, text: impl Into<String>) {
        self.toast = Some((text.into(), self.time));
    }

    // ---------- Файлы ----------

    pub fn root(&self) -> Option<PathBuf> {
        self.project_path
            .as_ref()
            .and_then(|p| p.parent().map(Path::to_path_buf))
    }

    pub fn save(&mut self) {
        let Some(path) = self.project_path.clone() else {
            self.save_as();
            return;
        };
        let result = path
            .parent()
            .ok_or_else(|| "Странный путь проекта".to_string())
            .and_then(scaffold::ensure)
            .and_then(|_| self.project.save(&path));
        match result {
            Ok(()) => {
                self.dirty = false;
                code_ui::save_open_file(self);
                self.notify("Сохранено");
            }
            Err(e) => {
                self.console.error(e.clone());
                self.notify(e);
            }
        }
    }

    pub fn save_as(&mut self) {
        let Some(dir) = rfd::FileDialog::new()
            .set_title("Папка для проекта")
            .pick_folder()
        else {
            return;
        };
        match scaffold::ensure(&dir) {
            Ok(path) => {
                self.set_project_path(Some(path));
                self.save();
                self.console
                    .good(format!("Проект сохранён в {}", dir.display()));
            }
            Err(e) => self.console.error(e),
        }
    }

    pub fn open_dialog(&mut self) {
        if let Some(dir) = rfd::FileDialog::new()
            .set_title("Открыть папку проекта")
            .pick_folder()
        {
            self.open_path(&dir);
        }
    }

    pub fn open_path(&mut self, path: &Path) {
        let file = if path.is_dir() {
            path.join(scaffold::PROJECT_FILE)
        } else {
            path.to_path_buf()
        };
        match Project::load(&file) {
            Ok(project) => {
                self.stop_play();
                self.scene = project.start_scene_id().unwrap_or_default();
                self.project = project;
                self.dirty = false;
                self.selection = Selection::None;
                self.history.clear();
                self.viewport.request_fit();
                self.set_project_path(Some(file.clone()));
                self.console.good(format!("Открыт {}", file.display()));
            }
            Err(e) => {
                self.console.error(e.clone());
                self.notify(e);
            }
        }
    }

    pub fn new_project(&mut self) {
        self.stop_play();
        self.project = Project::empty("Новая игра");
        self.scene = self.project.start_scene_id().unwrap_or_default();
        self.dirty = false;
        self.selection = Selection::None;
        self.history.clear();
        self.viewport.request_fit();
        self.set_project_path(None);
    }

    fn set_project_path(&mut self, path: Option<PathBuf>) {
        self.project_path = path.clone();
        let root = self.root();
        self.mcp.set_root(root.clone());
        if let Some(r) = &root {
            self.textures.set_root(r.clone());
        }
        if let Some(p) = path {
            self.settings.remember(p);
            self.settings.save();
        }
        code_ui::refresh(self);
    }

    /// Выполнить действие, но сначала спросить про несохранённое.
    pub fn guarded(&mut self, action: AfterConfirm) {
        if self.dirty {
            self.confirm = Some(action);
        } else {
            self.run_after_confirm(action);
        }
    }

    fn run_after_confirm(&mut self, action: AfterConfirm) {
        match action {
            AfterConfirm::NewProject => self.new_project(),
            AfterConfirm::OpenDialog => self.open_dialog(),
        }
    }

    // ---------- Игра ----------

    pub fn start_play(&mut self) {
        match Game::new(self.project.clone(), Some(self.scene), ScriptRegistry::new()) {
            Ok(game) => {
                let mut camera = Camera2D::default();
                camera.center = game
                    .project()
                    .scene(self.scene)
                    .map(|s| s.size * 0.5)
                    .unwrap_or_default();
                self.play = Some(PlayState {
                    game,
                    camera,
                    paused: false,
                });
                self.console.info("Игра запущена. Esc в листе событий примера перезапускает сцену, F5 останавливает.");
            }
            Err(e) => self.console.error(e),
        }
    }

    pub fn stop_play(&mut self) {
        if self.play.take().is_some() {
            self.console.info("Игра остановлена");
        }
    }

    pub fn toggle_play(&mut self) {
        if self.play.is_some() {
            self.stop_play();
        } else {
            self.start_play();
        }
    }

    // ---------- ИИ и MCP ----------

    fn process_bridge(&mut self) {
        for req in self.mcp.drain() {
            match req {
                BridgeRequest::Project(tx) => {
                    let _ = tx.send(self.project.clone());
                }
                BridgeRequest::Apply(edit, tx) => {
                    let label = serde_json::to_value(&edit)
                        .ok()
                        .and_then(|v| v.get("op").and_then(|o| o.as_str()).map(String::from))
                        .unwrap_or_else(|| "правка".into());
                    let result = self.apply_now(edit, None);
                    match &result {
                        Ok(_) => self.console.push(Level::Info, format!("ИИ: {label}")),
                        Err(e) => self.console.warn(format!("ИИ: {label} не прошла: {e}")),
                    }
                    let _ = tx.send(result);
                }
            }
        }
    }

    // ---------- Клавиши ----------

    fn shortcuts(&mut self, ctx: &egui::Context) {
        let typing = ctx.wants_keyboard_input();
        let cmd = Modifiers::COMMAND;
        let shift_cmd = Modifiers::COMMAND | Modifiers::SHIFT;

        if ctx.input_mut(|i| i.consume_key(cmd, Key::S)) {
            self.save();
        }
        if ctx.input_mut(|i| i.consume_key(cmd, Key::K) || i.consume_key(cmd, Key::P)) {
            self.palette.toggle();
        }
        if ctx.input_mut(|i| i.consume_key(cmd, Key::J)) {
            self.bottom_open = !self.bottom_open;
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::F5)) {
            self.toggle_play();
        }
        if typing || self.play.is_some() {
            return;
        }
        if ctx.input_mut(|i| i.consume_key(shift_cmd, Key::Z) || i.consume_key(cmd, Key::Y)) {
            self.redo();
        }
        if ctx.input_mut(|i| i.consume_key(cmd, Key::Z)) {
            self.undo();
        }
        if let Selection::Instance(id) = self.selection {
            let scene = self.scene;
            if ctx.input_mut(|i| {
                i.consume_key(Modifiers::NONE, Key::Delete) || i.consume_key(Modifiers::NONE, Key::Backspace)
            }) {
                self.queue(Edit::DeleteInstance { scene, instance: id });
            }
            if ctx.input_mut(|i| i.consume_key(cmd, Key::D)) {
                if let Ok(Some(new_id)) = self.apply_now(Edit::DuplicateInstance { scene, instance: id }, None) {
                    self.selection = Selection::Instance(new_id);
                }
            }
            // Стрелки двигают на пиксель, с Shift на клетку сетки.
            let step = if ctx.input(|i| i.modifiers.shift) { self.viewport.grid } else { 1.0 };
            let mut d = glam::Vec2::ZERO;
            ctx.input(|i| {
                if i.key_pressed(Key::ArrowLeft) { d.x -= step; }
                if i.key_pressed(Key::ArrowRight) { d.x += step; }
                if i.key_pressed(Key::ArrowUp) { d.y -= step; }
                if i.key_pressed(Key::ArrowDown) { d.y += step; }
            });
            if d != glam::Vec2::ZERO {
                if let Some(inst) = self.project.scene(scene).and_then(|s| s.instance(id)) {
                    let p = inst.transform.xy() + d;
                    self.queue_merge(
                        Edit::SetTransform { scene, instance: id, x: Some(p.x), y: Some(p.y), angle: None, scale_x: None, scale_y: None },
                        format!("nudge:{id}"),
                    );
                }
            }
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            self.selection = Selection::None;
        }
    }

    // ---------- Интерфейс ----------

    fn top_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_centered(|ui| {
            ui.label(RichText::new("◆").color(theme::ACCENT).size(18.0));
            ui.menu_button(RichText::new(&self.project.name).strong(), |ui| {
                ui.set_min_width(220.0);
                if ui.button("Новый проект").clicked() {
                    ui.close_menu();
                    self.guarded(AfterConfirm::NewProject);
                }
                if ui.button("Открыть…").clicked() {
                    ui.close_menu();
                    self.guarded(AfterConfirm::OpenDialog);
                }
                if ui.button("Сохранить        Ctrl S").clicked() {
                    ui.close_menu();
                    self.save();
                }
                if ui.button("Сохранить в папку…").clicked() {
                    ui.close_menu();
                    self.save_as();
                }
                ui.separator();
                let mut name = self.project.name.clone();
                ui.label(theme::muted("Название"));
                if ui.text_edit_singleline(&mut name).changed() {
                    // Название проекта меняем напрямую: это не часть игры,
                    // и отменять его по Ctrl+Z было бы странно.
                    self.project.name = name;
                    self.dirty = true;
                }
            });
            if self.dirty {
                ui.label(RichText::new("●").color(theme::WARN).size(9.0))
                    .on_hover_text("Есть несохранённые изменения");
            }

            ui.add_space(20.0);
            let scenes: Vec<(Id, String)> = self.project.scenes.iter().map(|s| (s.id, s.name.clone())).collect();
            for (id, name) in scenes {
                let r = ui.selectable_label(self.scene == id, name);
                if r.clicked() {
                    self.switch_scene(id);
                }
                r.context_menu(|ui| {
                    if ui.button("Сделать стартовой").clicked() {
                        self.queue(Edit::SetStartScene { scene: id });
                        ui.close_menu();
                    }
                    if ui.button("Удалить сцену").clicked() {
                        self.queue(Edit::DeleteScene { scene: id });
                        ui.close_menu();
                    }
                });
            }
            if ui.add(egui::Button::new("+").frame(false)).on_hover_text("Новая сцена").clicked() {
                let name = format!("Уровень {}", self.project.scenes.len() + 1);
                if let Ok(Some(id)) = self.apply_now(Edit::CreateScene { name }, None) {
                    self.switch_scene(id);
                }
            }

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.add(egui::Button::new("⚙").frame(false)).on_hover_text("Настройки").clicked() {
                    self.show_settings = !self.show_settings;
                }

                let mcp_color = if self.mcp.listening { theme::GOOD } else { theme::MUTED };
                ui.label(RichText::new("● MCP").size(12.0).color(mcp_color))
                    .on_hover_text(self.mcp.status.as_str());

                if ui
                    .add(egui::Button::new(theme::muted("Ctrl K")).frame(false))
                    .on_hover_text("Палитра команд: всё, что умеет редактор, по названию")
                    .clicked()
                {
                    self.palette.toggle();
                }

                // Отмена и повтор: тихие кнопки, которые гаснут, когда делать нечего.
                let can_redo = self.history.can_redo() && self.play.is_none();
                if ui
                    .add_enabled(can_redo, egui::Button::new("↪").frame(false))
                    .on_hover_text("Повторить · Ctrl Shift Z")
                    .clicked()
                {
                    self.redo();
                }
                let can_undo = self.history.can_undo() && self.play.is_none();
                if ui
                    .add_enabled(can_undo, egui::Button::new("↩").frame(false))
                    .on_hover_text("Отменить · Ctrl Z")
                    .clicked()
                {
                    self.undo();
                }

                ui.add_space(8.0);
                let (label, fill) = if self.play.is_some() {
                    ("■  Стоп", theme::BAD)
                } else {
                    ("▶  Играть", theme::ACCENT)
                };
                let btn = egui::Button::new(RichText::new(label).color(theme::BG).strong())
                    .fill(fill)
                    .min_size(egui::vec2(104.0, 30.0));
                if ui.add(btn).on_hover_text("F5").clicked() {
                    self.toggle_play();
                }
            });
        });
    }

    fn bottom_panel(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let unread = self.console.unread;
            let tabs = [
                (BottomTab::Events, "События".to_string()),
                (BottomTab::Code, "Код".to_string()),
                (BottomTab::Ai, if self.ai.busy { "ИИ  ···".to_string() } else { "ИИ".to_string() }),
                (
                    BottomTab::Console,
                    if unread > 0 && self.bottom_tab != BottomTab::Console {
                        format!("Консоль  {unread}")
                    } else {
                        "Консоль".to_string()
                    },
                ),
            ];
            for (tab, label) in tabs {
                if ui.selectable_label(self.bottom_tab == tab, label).clicked() {
                    self.bottom_tab = tab;
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.add(egui::Button::new("⌄").frame(false)).on_hover_text("Скрыть (Ctrl J)").clicked() {
                    self.bottom_open = false;
                }
            });
        });
        ui.add_space(4.0);
        match self.bottom_tab {
            BottomTab::Events => events_ui::show(self, ui),
            BottomTab::Code => code_ui::show(self, ui),
            BottomTab::Ai => ai_ui::show(self, ui),
            BottomTab::Console => self.console.show(ui),
        }
    }

    fn settings_window(&mut self, ctx: &egui::Context) {
        let mut open = self.show_settings;
        egui::Window::new("Настройки")
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_width(520.0)
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .show(ctx, |ui| {
                egui::ScrollArea::vertical().max_height(560.0).show(ui, |ui| {
                    theme::section(ui, "Сцена");
                    ui.horizontal(|ui| {
                        ui.label("Шаг сетки");
                        ui.add(egui::DragValue::new(&mut self.settings.grid_size).range(2.0..=256.0));
                        ui.checkbox(&mut self.settings.snap, "Привязка к сетке");
                    });
                    self.viewport.grid = self.settings.grid_size;
                    self.viewport.snap = self.settings.snap;

                    theme::section(ui, "MCP-сервер");
                    ui.horizontal(|ui| {
                        ui.checkbox(&mut self.settings.mcp_enabled, "Включён");
                        ui.label("порт");
                        ui.add(egui::DragValue::new(&mut self.settings.mcp_port).range(1024..=65535));
                    });
                    ui.label(theme::muted(format!("{}. Порт и включение применяются после перезапуска.", self.mcp.status)));
                    if !self.mcp.listening && self.settings.mcp_enabled && ui.button("Запустить сейчас").clicked() {
                        self.mcp.start(self.settings.mcp_port);
                        let status = self.mcp.status.clone();
                        self.console.info(status);
                    }

                    theme::section(ui, "Модели ИИ");
                    ai_ui::providers_editor(ui, &mut self.settings);

                    ui.add_space(12.0);
                    if ui.button("Сохранить настройки").clicked() {
                        self.settings.save();
                        self.notify("Настройки сохранены");
                    }
                });
            });
        if !open && self.show_settings {
            self.settings.save();
        }
        self.show_settings = open;
    }

    fn confirm_window(&mut self, ctx: &egui::Context) {
        let Some(action) = self.confirm.clone() else { return };
        egui::Window::new("Несохранённые изменения")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .show(ctx, |ui| {
                ui.label("В проекте есть изменения, которые ещё не сохранены.");
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.button("Сохранить").clicked() {
                        self.save();
                        self.confirm = None;
                        if !self.dirty {
                            self.run_after_confirm(action.clone());
                        }
                    }
                    if ui.button("Не сохранять").clicked() {
                        self.confirm = None;
                        self.run_after_confirm(action.clone());
                    }
                    if ui.button("Отмена").clicked() {
                        self.confirm = None;
                    }
                });
            });
    }

    fn toast(&mut self, ctx: &egui::Context) {
        let Some((text, at)) = self.toast.clone() else { return };
        let age = self.time - at;
        if age > 2.5 {
            self.toast = None;
            return;
        }
        let alpha = ((2.5 - age) / 0.4).clamp(0.0, 1.0) as f32;
        egui::Area::new(egui::Id::new("toast"))
            .anchor(egui::Align2::CENTER_BOTTOM, egui::vec2(0.0, -28.0))
            .interactable(false)
            .show(ctx, |ui| {
                egui::Frame::none()
                    .fill(theme::SURFACE_HI.gamma_multiply(alpha))
                    .rounding(20.0)
                    .inner_margin(egui::Margin::symmetric(16.0, 8.0))
                    .show(ui, |ui| {
                        ui.label(RichText::new(text).color(theme::TEXT.gamma_multiply(alpha)));
                    });
            });
        ctx.request_repaint();
    }

    fn update_title(&mut self, ctx: &egui::Context) {
        let title = format!(
            "{}{} · Rhino",
            if self.dirty { "• " } else { "" },
            self.project.name
        );
        if title != self.last_title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.last_title = title;
        }
    }
}

impl eframe::App for EditorApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.time = ctx.input(|i| i.time);
        self.process_bridge();
        ai_ui::poll(self, ctx);
        code_ui::poll(self, ctx);
        self.shortcuts(ctx);

        egui::TopBottomPanel::top("top")
            .exact_height(48.0)
            .frame(egui::Frame::none().fill(theme::PANEL).inner_margin(egui::Margin::symmetric(14.0, 6.0)))
            .show_separator_line(false)
            .show(ctx, |ui| self.top_bar(ui));

        if self.bottom_open {
            egui::TopBottomPanel::bottom("bottom")
                .resizable(true)
                .default_height(300.0)
                .height_range(160.0..=720.0)
                .frame(theme::panel_frame())
                .show_separator_line(false)
                .show(ctx, |ui| self.bottom_panel(ui));
        }

        // В режиме игры убираем боковые панели: ничего не должно отвлекать.
        if self.play.is_none() {
            egui::SidePanel::left("objects")
                .resizable(true)
                .default_width(230.0)
                .width_range(190.0..=380.0)
                .frame(theme::panel_frame())
                .show_separator_line(false)
                .show(ctx, |ui| objects::show(self, ui));

            egui::SidePanel::right("inspector")
                .resizable(true)
                .default_width(290.0)
                .width_range(240.0..=440.0)
                .frame(theme::panel_frame())
                .show_separator_line(false)
                .show(ctx, |ui| inspector::show(self, ui));
        }

        egui::CentralPanel::default()
            .frame(egui::Frame::none().fill(theme::BG))
            .show(ctx, |ui| viewport::show(self, ui));

        palette::show(self, ctx);
        if self.show_settings {
            self.settings_window(ctx);
        }
        self.confirm_window(ctx);
        self.toast(ctx);

        self.flush();
        self.update_title(ctx);
    }
}
