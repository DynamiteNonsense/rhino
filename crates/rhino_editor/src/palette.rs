//! Палитра команд (Ctrl K). Всё, что умеет редактор, можно найти по
//! названию и выполнить с клавиатуры. Панели при этом остаются чистыми:
//! редкие действия живут здесь, а не в кнопках по углам.

use egui::{Key, Modifiers, RichText};
use rhino_core::{Edit, Id};

use crate::app::{AfterConfirm, BottomTab, EditorApp, Selection};
use crate::{code_ui, objects, theme};

#[derive(Default)]
pub struct PaletteState {
    pub open: bool,
    query: String,
    cursor: usize,
    focus: bool,
}

impl PaletteState {
    pub fn toggle(&mut self) {
        self.open = !self.open;
        if self.open {
            self.query.clear();
            self.cursor = 0;
            self.focus = true;
        }
    }
}

#[derive(Clone)]
enum Command {
    Play,
    Save,
    SaveAs,
    Open,
    NewProject,
    Undo,
    Redo,
    NewType(usize),
    NewScene,
    GoScene(Id),
    SelectType(Id),
    FitView,
    ToggleGrid,
    ToggleSnap,
    Tab(BottomTab),
    Settings,
    NewScript,
    Build,
    RunGame,
}

struct Item {
    title: String,
    hint: &'static str,
    command: Command,
}

fn item(title: impl Into<String>, hint: &'static str, command: Command) -> Item {
    Item { title: title.into(), hint, command }
}

fn items(app: &EditorApp) -> Vec<Item> {
    let mut v = vec![
        item(if app.play.is_some() { "Остановить игру" } else { "Запустить игру" }, "F5", Command::Play),
        item("Сохранить", "Ctrl S", Command::Save),
        item("Сохранить в папку…", "", Command::SaveAs),
        item("Открыть проект…", "", Command::Open),
        item("Новый проект", "", Command::NewProject),
    ];
    // Отмену показываем, только когда есть что отменять: пустые команды в палитре лишь мешают.
    if app.history.can_undo() {
        v.push(item("Отменить", "Ctrl Z", Command::Undo));
    }
    if app.history.can_redo() {
        v.push(item("Повторить", "Ctrl Shift Z", Command::Redo));
    }
    for (i, (name, _, _)) in objects::presets().iter().enumerate() {
        v.push(item(format!("Новый объект: {}", name.to_lowercase()), "", Command::NewType(i)));
    }
    v.push(item("Новая сцена", "", Command::NewScene));
    for s in &app.project.scenes {
        v.push(item(format!("Перейти к сцене «{}»", s.name), "сцена", Command::GoScene(s.id)));
    }
    for t in &app.project.object_types {
        v.push(item(format!("Объект «{}»", t.name), "тип", Command::SelectType(t.id)));
    }
    v.extend([
        item("Показать всю сцену", "", Command::FitView),
        item(if app.viewport.show_grid { "Скрыть сетку" } else { "Показать сетку" }, "", Command::ToggleGrid),
        item(if app.viewport.snap { "Выключить привязку к сетке" } else { "Включить привязку к сетке" }, "Alt временно", Command::ToggleSnap),
        item("Открыть лист событий", "", Command::Tab(BottomTab::Events)),
        item("Открыть код", "", Command::Tab(BottomTab::Code)),
        item("Открыть ИИ-ассистента", "", Command::Tab(BottomTab::Ai)),
        item("Открыть консоль", "", Command::Tab(BottomTab::Console)),
        item("Новый Rust-скрипт…", "", Command::NewScript),
        item("Собрать проект (cargo build)", "", Command::Build),
        item("Запустить собранную игру (cargo run)", "", Command::RunGame),
        item("Настройки", "", Command::Settings),
    ]);
    v
}

/// Совпадение по всем словам запроса в любом порядке: «сц ур» найдёт
/// «Перейти к сцене «Уровень 2»».
fn matches(title: &str, query: &str) -> bool {
    let t = title.to_lowercase();
    query.to_lowercase().split_whitespace().all(|w| t.contains(w))
}

pub fn show(app: &mut EditorApp, ctx: &egui::Context) {
    if !app.palette.open {
        return;
    }
    // В кадре открытия клик ещё «свежий» (например, по кнопке Ctrl K
    // в шапке), и закрывать палитру из-за него нельзя.
    let first_frame = app.palette.focus;
    let all = items(app);
    let query = app.palette.query.clone();
    let found: Vec<&Item> = all.iter().filter(|i| matches(&i.title, &query)).collect();

    // Стрелки и Enter забираем до того, как их увидит поле ввода.
    let (down, up, enter, esc) = ctx.input_mut(|i| {
        (
            i.consume_key(Modifiers::NONE, Key::ArrowDown),
            i.consume_key(Modifiers::NONE, Key::ArrowUp),
            i.consume_key(Modifiers::NONE, Key::Enter),
            i.consume_key(Modifiers::NONE, Key::Escape),
        )
    });
    if esc {
        app.palette.open = false;
        return;
    }
    let count = found.len();
    if count == 0 {
        app.palette.cursor = 0;
    } else {
        if down {
            app.palette.cursor = (app.palette.cursor + 1) % count;
        }
        if up {
            app.palette.cursor = (app.palette.cursor + count - 1) % count;
        }
        app.palette.cursor = app.palette.cursor.min(count - 1);
    }

    let mut chosen: Option<Command> = None;
    if enter {
        chosen = found.get(app.palette.cursor).map(|i| i.command.clone());
    }

    let area = egui::Area::new(egui::Id::new("command_palette"))
        .order(egui::Order::Foreground)
        .anchor(egui::Align2::CENTER_TOP, egui::vec2(0.0, 90.0))
        .show(ctx, |ui| {
            egui::Frame::popup(ui.style())
                .fill(theme::PANEL)
                .rounding(14.0)
                .inner_margin(egui::Margin::same(10.0))
                .show(ui, |ui| {
                    ui.set_width(520.0);
                    let edit = ui.add(
                        egui::TextEdit::singleline(&mut app.palette.query)
                            .hint_text("Что сделать?")
                            .desired_width(f32::INFINITY)
                            .frame(false)
                            .font(egui::TextStyle::Heading),
                    );
                    if app.palette.focus {
                        edit.request_focus();
                        app.palette.focus = false;
                    }
                    if edit.changed() {
                        app.palette.cursor = 0;
                    }
                    ui.add_space(4.0);
                    ui.separator();

                    if found.is_empty() {
                        ui.add_space(6.0);
                        ui.label(theme::muted("Ничего не нашлось"));
                        ui.add_space(6.0);
                        return;
                    }
                    egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
                        for (i, it) in found.iter().enumerate() {
                            let selected = i == app.palette.cursor;
                            let frame = egui::Frame::none()
                                .fill(if selected { theme::SURFACE_HI } else { egui::Color32::TRANSPARENT })
                                .rounding(8.0)
                                .inner_margin(egui::Margin::symmetric(10.0, 6.0));
                            let r = frame
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.horizontal(|ui| {
                                        ui.label(it.title.as_str());
                                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                            ui.label(RichText::new(it.hint).size(12.0).color(theme::MUTED));
                                        });
                                    });
                                })
                                .response
                                .interact(egui::Sense::click());
                            if selected && (down || up) {
                                r.scroll_to_me(None);
                            }
                            if r.hovered() && ui.input(|inp| inp.pointer.delta() != egui::Vec2::ZERO) {
                                app.palette.cursor = i;
                            }
                            if r.clicked() {
                                chosen = Some(it.command.clone());
                            }
                        }
                    });
                });
        });

    if !first_frame && area.response.clicked_elsewhere() {
        app.palette.open = false;
    }

    if let Some(cmd) = chosen {
        app.palette.open = false;
        run(app, cmd);
    }
}

fn run(app: &mut EditorApp, cmd: Command) {
    match cmd {
        Command::Play => app.toggle_play(),
        Command::Save => app.save(),
        Command::SaveAs => app.save_as(),
        Command::Open => app.guarded(AfterConfirm::OpenDialog),
        Command::NewProject => app.guarded(AfterConfirm::NewProject),
        Command::Undo => app.undo(),
        Command::Redo => app.redo(),
        Command::NewType(i) => objects::create_from_preset(app, i),
        Command::NewScene => {
            let name = format!("Уровень {}", app.project.scenes.len() + 1);
            if let Ok(Some(id)) = app.apply_now(Edit::CreateScene { name }, None) {
                app.switch_scene(id);
            }
        }
        Command::GoScene(id) => app.switch_scene(id),
        Command::SelectType(id) => app.selection = Selection::ObjectType(id),
        Command::FitView => app.viewport.request_fit(),
        Command::ToggleGrid => app.viewport.show_grid = !app.viewport.show_grid,
        Command::ToggleSnap => {
            app.viewport.snap = !app.viewport.snap;
            app.settings.snap = app.viewport.snap;
        }
        Command::Tab(tab) => {
            app.bottom_open = true;
            app.bottom_tab = tab;
        }
        Command::Settings => app.show_settings = true,
        Command::NewScript => {
            app.bottom_open = true;
            app.bottom_tab = BottomTab::Code;
            app.code.focus_new_script = true;
        }
        Command::Build => code_ui::build(app, false),
        Command::RunGame => code_ui::build(app, true),
    }
}
