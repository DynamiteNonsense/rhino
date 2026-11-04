//! Вкладка «ИИ». Встроенный ассистент работает через те же инструменты,
//! что и внешние агенты по MCP, и через тот же канал правок. Поэтому всё,
//! что он сделал, видно на сцене сразу и отменяется обычным Ctrl Z.
//!
//! Модель спрашиваем в отдельном потоке, чтобы интерфейс не замирал,
//! пока она думает. Поток общается с редактором только сообщениями.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;

use egui::{Key, Modifiers, RichText};
use rhino_ai::{AgentEvent, Message, ProviderConfig, ProviderKind, ToolSpec};
use serde_json::Value as Json;

use crate::app::{EditorApp, Selection};
use crate::settings::Settings;
use crate::theme;

const MAX_STEPS: usize = 24;

#[derive(Default)]
pub struct AiState {
    pub busy: bool,
    pub input: String,
    items: Vec<Item>,
    history: Vec<Message>,
    history_before: usize,
    rx: Option<Receiver<AiMsg>>,
    cancel: Arc<AtomicBool>,
    ctx: Option<egui::Context>,
    show_connect: bool,
}

/// То, что видно в ленте. Историю для модели храним отдельно:
/// там свой формат и свои правила.
enum Item {
    User(String),
    Assistant(String),
    Tool { name: String, input: String, ok: Option<bool>, output: String },
    Error(String),
    Note(String),
}

enum AiMsg {
    Event(AgentEvent),
    Done(Vec<Message>, Result<(), String>),
}

const SUGGESTIONS: &[&str] = &[
    "Что сейчас есть в проекте?",
    "Сделай врага, который ходит туда-сюда и убивает игрока при касании",
    "Добавь счёт: +1 за каждую собранную монету, показывай его текстом",
    "Напиши Rust-скрипт, который плавно двигает камеру за игроком",
];

fn system_prompt(app: &EditorApp) -> String {
    let p = &app.project;
    let scene = p
        .scene(app.scene)
        .map(|s| format!("«{}» (id {})", s.name, s.id))
        .unwrap_or_else(|| "не выбрана".into());
    let selection = match app.selection {
        Selection::None => "ничего".to_string(),
        Selection::Instance(id) => {
            let ty = p
                .scene(app.scene)
                .and_then(|s| s.instance(id))
                .map(|i| p.type_name(i.type_id))
                .unwrap_or_default();
            format!("экземпляр {id} типа «{ty}»")
        }
        Selection::ObjectType(id) => format!("тип объекта «{}» (id {id})", p.type_name(id)),
    };
    let folder = if app.root().is_some() {
        "Проект сохранён в папку, файлы кода доступны."
    } else {
        "Проект ещё не сохранён в папку, поэтому файлов кода нет: работай только со сценами, объектами и событиями."
    };
    format!(
        "Ты встроенный ассистент игрового движка Rhino и работаешь прямо в открытом проекте. \
Отвечай по-русски, коротко и по делу, без вступлений.\n\
\n\
Как устроен Rhino: есть типы объектов (с видом, размером, поведениями и переменными), \
сцены с экземплярами этих типов и лист событий у каждой сцены. Событие это условия плюс действия, \
как в Construct. Для сложной логики есть Rust-скрипты в src/scripts, они видят тот же мир, что и события.\n\
\n\
Правила работы:\n\
- Перед правками посмотри project_overview, номера (id) бери оттуда, не выдумывай.\n\
- Все изменения делай инструментами, они попадают в историю отмены редактора.\n\
- Логику по возможности собирай в листе событий: так её увидит и поправит мышью человек. \
Rust-скрипт пиши, когда событий не хватает или об этом просят прямо.\n\
- Новый скрипт: файл в src/scripts, строка pub mod и r.add в src/scripts/mod.rs перед меткой // rhino:register, \
затем attach_script через apply_edits и build_project для проверки.\n\
- Формат правок смотри в edit_reference. Координаты в пикселях, ось Y вниз, углы в градусах.\n\
- В конце коротко скажи, что сделал и как это проверить.\n\
\n\
Сейчас: проект «{}», открыта сцена {scene}, выделено: {selection}. {folder}",
        p.name
    )
}

fn tool_specs() -> Vec<ToolSpec> {
    rhino_mcp::tools::definitions()
        .into_iter()
        .filter_map(|d| {
            Some(ToolSpec {
                name: d.get("name")?.as_str()?.to_string(),
                description: d.get("description").and_then(Json::as_str).unwrap_or("").to_string(),
                schema: d.get("inputSchema").cloned().unwrap_or_else(|| serde_json::json!({ "type": "object" })),
            })
        })
        .collect()
}

fn is_local(cfg: &ProviderConfig) -> bool {
    let u = cfg.base_url.to_lowercase();
    u.contains("localhost") || u.contains("127.0.0.1") || u.contains("0.0.0.0")
}

pub fn send(app: &mut EditorApp, text: String) {
    let text = text.trim().to_string();
    if text.is_empty() || app.ai.busy {
        return;
    }
    let Some(cfg) = app.settings.provider().cloned() else {
        app.ai.items.push(Item::Note("Модель не выбрана. Добавьте её в настройках (⚙ в правом верхнем углу).".into()));
        return;
    };
    if cfg.key().is_none() && !is_local(&cfg) {
        let hint = if cfg.api_key_env.trim().is_empty() {
            "впишите ключ в настройках".to_string()
        } else {
            format!("впишите ключ в настройках или задайте переменную окружения {}", cfg.api_key_env.trim())
        };
        app.ai.items.push(Item::Error(format!("Для «{}» нет ключа API: {hint}.", cfg.name)));
        return;
    }

    app.ai.items.push(Item::User(text.clone()));
    app.ai.history_before = app.ai.history.len();
    app.ai.history.push(Message::User(text));
    app.ai.busy = true;

    let (tx, rx) = channel();
    app.ai.rx = Some(rx);
    let cancel = Arc::new(AtomicBool::new(false));
    app.ai.cancel = cancel.clone();

    let system = system_prompt(app);
    let tools = tool_specs();
    let mut history = app.ai.history.clone();
    let mut backend = app.mcp.backend();
    let ctx = app.ai.ctx.clone();

    std::thread::Builder::new()
        .name("rhino-ai".into())
        .spawn(move || {
            let wake = || {
                if let Some(c) = &ctx {
                    c.request_repaint();
                }
            };
            let mut exec = |name: &str, input: &Json| -> Result<String, String> {
                if cancel.load(Ordering::Relaxed) {
                    return Err("Пользователь остановил ассистента, ничего не делай и закончи ответ.".into());
                }
                rhino_mcp::tools::call(&mut backend, name, input)
            };
            let mut on_event = |e: AgentEvent| {
                let _ = tx.send(AiMsg::Event(e));
                wake();
            };
            let result = rhino_ai::run_agent(&cfg, &system, &mut history, &tools, MAX_STEPS, &mut exec, &mut on_event);
            let _ = tx.send(AiMsg::Done(history, result));
            wake();
        })
        .ok();
}

fn stop(app: &mut EditorApp) {
    app.ai.cancel.store(true, Ordering::Relaxed);
    // Ответ модели может идти ещё долго, ждать его незачем. Поток доработает
    // сам, но его результат мы уже не слушаем, а историю откатываем к началу
    // запроса, чтобы следующий разговор начался с чистого места.
    app.ai.rx = None;
    app.ai.busy = false;
    app.ai.history.truncate(app.ai.history_before);
    app.ai.items.push(Item::Note(
        "Остановлено. Правки, которые ассистент успел сделать, остались в проекте, их можно отменить через Ctrl Z.".into(),
    ));
}

pub fn poll(app: &mut EditorApp, ctx: &egui::Context) {
    if app.ai.ctx.is_none() {
        app.ai.ctx = Some(ctx.clone());
    }
    let Some(rx) = &app.ai.rx else { return };
    let msgs: Vec<AiMsg> = rx.try_iter().collect();
    for m in msgs {
        match m {
            AiMsg::Event(AgentEvent::Text(t)) => app.ai.items.push(Item::Assistant(t)),
            AiMsg::Event(AgentEvent::ToolStarted { name, input }) => {
                let input = serde_json::to_string_pretty(&input).unwrap_or_default();
                app.ai.items.push(Item::Tool { name, input, ok: None, output: String::new() });
            }
            AiMsg::Event(AgentEvent::ToolFinished { name, ok, output }) => {
                let slot = app.ai.items.iter_mut().rev().find_map(|it| match it {
                    Item::Tool { name: n, ok: o @ None, output: out, .. } if *n == name => Some((o, out)),
                    _ => None,
                });
                if let Some((o, out)) = slot {
                    *o = Some(ok);
                    *out = output;
                }
            }
            AiMsg::Done(history, result) => {
                app.ai.busy = false;
                app.ai.rx = None;
                match result {
                    Ok(()) => app.ai.history = history,
                    Err(e) => {
                        // После ошибки история могла остаться недописанной.
                        // Откатываем её, а в ленте честно показываем, что случилось.
                        app.ai.history.truncate(app.ai.history_before);
                        app.console.warn(format!("ИИ: {e}"));
                        app.ai.items.push(Item::Error(e));
                    }
                }
                break;
            }
        }
    }
}

// ---------- Интерфейс ----------

pub fn show(app: &mut EditorApp, ui: &mut egui::Ui) {
    header(app, ui);
    if app.ai.show_connect {
        connect_help(app, ui);
    }

    let input_h = 76.0;
    let chat_h = (ui.available_height() - input_h).max(60.0);
    let mut picked: Option<String> = None;

    egui::ScrollArea::vertical()
        .id_salt("ai_chat")
        .max_height(chat_h)
        .auto_shrink([false, false])
        .stick_to_bottom(true)
        .show(ui, |ui| {
            if app.ai.items.is_empty() {
                ui.add_space(8.0);
                ui.label(theme::muted(
                    "Ассистент видит проект и меняет его теми же инструментами, что и вы. \
                     Каждую его правку можно отменить через Ctrl Z.",
                ));
                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    for s in SUGGESTIONS {
                        if ui.button(*s).clicked() {
                            picked = Some(s.to_string());
                        }
                    }
                });
                return;
            }
            let width = ui.available_width();
            for (i, it) in app.ai.items.iter().enumerate() {
                match it {
                    Item::User(t) => {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                            egui::Frame::none()
                                .fill(theme::SURFACE_HI)
                                .rounding(12.0)
                                .inner_margin(egui::Margin::symmetric(12.0, 8.0))
                                .show(ui, |ui| {
                                    ui.set_max_width(width * 0.7);
                                    ui.label(t.as_str());
                                });
                        });
                    }
                    Item::Assistant(t) => {
                        ui.add_space(2.0);
                        ui.add(egui::Label::new(t.as_str()).selectable(true));
                        ui.add_space(2.0);
                    }
                    Item::Tool { name, input, ok, output } => {
                        let (mark, color) = match ok {
                            None => ("···", theme::MUTED),
                            Some(true) => ("✓", theme::GOOD),
                            Some(false) => ("✗", theme::BAD),
                        };
                        let title = RichText::new(format!("{mark}  {}", tool_title(name))).size(12.5).color(color);
                        egui::CollapsingHeader::new(title)
                            .id_salt(("ai_tool", i))
                            .default_open(false)
                            .show(ui, |ui| {
                                ui.label(theme::muted("Запрос").size(11.0));
                                ui.label(RichText::new(input.as_str()).monospace().size(12.0));
                                if !output.is_empty() {
                                    ui.label(theme::muted("Ответ").size(11.0));
                                    let shown: String = output.chars().take(3000).collect();
                                    ui.add(egui::Label::new(RichText::new(shown).monospace().size(12.0)).selectable(true));
                                }
                            });
                    }
                    Item::Error(t) => {
                        ui.label(RichText::new(t.as_str()).color(theme::BAD));
                    }
                    Item::Note(t) => {
                        ui.label(theme::muted(t.as_str()).size(12.5));
                    }
                }
            }
            if app.ai.busy {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(theme::muted("думает…"));
                });
            }
        });

    if let Some(s) = picked {
        send(app, s);
    }
    input_row(app, ui);
}

/// Понятное название инструмента для ленты.
fn tool_title(name: &str) -> String {
    let t = match name {
        "project_overview" => "смотрит проект",
        "get_scene" => "смотрит сцену",
        "create_object_type" => "создаёт объект",
        "place_instances" => "расставляет объекты",
        "apply_edits" => "вносит правки",
        "edit_reference" => "читает справку по правкам",
        "list_files" => "смотрит файлы",
        "read_file" => "читает файл",
        "write_file" => "пишет файл",
        "build_project" => "собирает проект",
        other => return other.to_string(),
    };
    t.to_string()
}

fn header(app: &mut EditorApp, ui: &mut egui::Ui) {
    ui.horizontal(|ui| {
        let names: Vec<String> = app.settings.providers.iter().map(|p| format!("{} · {}", p.name, p.model)).collect();
        let current = names
            .get(app.settings.active_provider)
            .cloned()
            .unwrap_or_else(|| "модель не выбрана".into());
        let before = app.settings.active_provider;
        egui::ComboBox::from_id_salt("ai_provider")
            .selected_text(current)
            .width(260.0)
            .show_ui(ui, |ui| {
                for (i, n) in names.iter().enumerate() {
                    ui.selectable_value(&mut app.settings.active_provider, i, n.as_str());
                }
            });
        if app.settings.active_provider != before {
            app.settings.save();
        }
        if ui.add(egui::Button::new(theme::muted("Настроить")).frame(false)).clicked() {
            app.show_settings = true;
        }

        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui
                .add_enabled(!app.ai.busy, egui::Button::new(theme::muted("Новый разговор")).frame(false))
                .clicked()
            {
                app.ai.items.clear();
                app.ai.history.clear();
            }
            let label = if app.ai.show_connect { "Скрыть" } else { "Внешний агент по MCP" };
            if ui.add(egui::Button::new(theme::muted(label)).frame(false)).clicked() {
                app.ai.show_connect = !app.ai.show_connect;
            }
        });
    });
    ui.add_space(2.0);
}

fn input_row(app: &mut EditorApp, ui: &mut egui::Ui) {
    let id = egui::Id::new("ai_input");
    // Enter отправляет, Shift Enter переносит строку. Клавишу забираем
    // до поля ввода, иначе оно успеет вставить перевод строки.
    let focused = ui.memory(|m| m.has_focus(id));
    let enter = focused && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));

    ui.add_space(4.0);
    ui.horizontal(|ui| {
        let busy = app.ai.busy;
        let w = ui.available_width() - 110.0;
        ui.add(
            egui::TextEdit::multiline(&mut app.ai.input)
                .id(id)
                .hint_text("Попросите что-нибудь сделать или объяснить. Enter отправить, Shift Enter новая строка")
                .desired_rows(2)
                .desired_width(w),
        );
        if busy {
            if ui.add(egui::Button::new("Стоп").min_size(egui::vec2(96.0, 36.0))).clicked() {
                stop(app);
            }
        } else {
            let btn = egui::Button::new(RichText::new("Отправить").color(theme::BG).strong())
                .fill(theme::ACCENT)
                .min_size(egui::vec2(96.0, 36.0));
            if ui.add(btn).clicked() || enter {
                let text = std::mem::take(&mut app.ai.input);
                send(app, text);
            }
        }
    });
}

fn connect_help(app: &mut EditorApp, ui: &mut egui::Ui) {
    let exe = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join(if cfg!(windows) { "rhino-mcp.exe" } else { "rhino-mcp" })))
        .unwrap_or_else(|| PathBuf::from("rhino-mcp"));
    let exe = exe.to_string_lossy().replace('\\', "/");
    let project = app
        .project_path
        .as_ref()
        .map(|p| p.to_string_lossy().replace('\\', "/"))
        .unwrap_or_else(|| "путь/к/проекту/rhino.json".into());
    let json = format!(
        "{{\n  \"mcpServers\": {{\n    \"rhino\": {{\n      \"command\": \"{exe}\",\n      \"args\": [\"--project\", \"{project}\", \"--port\", \"{}\"]\n    }}\n  }}\n}}",
        app.settings.mcp_port
    );
    let claude = format!("claude mcp add rhino -- \"{exe}\" --project \"{project}\" --port {}", app.settings.mcp_port);

    theme::card().show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(RichText::new("Подключить Claude Desktop, Claude Code, Cursor и другие").strong());
        ui.label(theme::muted(format!(
            "{}. Мост rhino-mcp соединяет агента с открытым редактором, а если редактор закрыт, работает с файлом проекта напрямую.",
            app.mcp.status
        )).size(12.5));
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.label(theme::muted("Конфиг для Claude Desktop и Cursor").size(12.0));
            if ui.small_button("Копировать").clicked() {
                ui.ctx().copy_text(json.clone());
            }
        });
        ui.label(RichText::new(json.as_str()).monospace().size(12.0));
        ui.horizontal(|ui| {
            ui.label(theme::muted("Claude Code").size(12.0));
            if ui.small_button("Копировать").clicked() {
                ui.ctx().copy_text(claude.clone());
            }
        });
        ui.label(RichText::new(claude.as_str()).monospace().size(12.0));
    });
    ui.add_space(6.0);
}

// ---------- Настройки провайдеров ----------

/// Список моделей в окне настроек. Подробно редактируется только активная,
/// остальные свёрнуты в одну строку, чтобы окно не превращалось в анкету.
pub fn providers_editor(ui: &mut egui::Ui, settings: &mut Settings) {
    let mut remove: Option<usize> = None;
    let count = settings.providers.len();
    for i in 0..count {
        let active = settings.active_provider == i;
        ui.horizontal(|ui| {
            let p = &settings.providers[i];
            let key_state = if p.key().is_some() || is_local(p) { "" } else { "  нет ключа" };
            if ui.radio(active, format!("{} · {}", p.name, p.model)).clicked() {
                settings.active_provider = i;
            }
            if !key_state.is_empty() {
                ui.label(RichText::new(key_state).size(11.5).color(theme::WARN));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.add(egui::Button::new(theme::muted("×")).frame(false)).on_hover_text("Убрать").clicked() {
                    remove = Some(i);
                }
            });
        });
        if active {
            let p = &mut settings.providers[i];
            theme::card().show(ui, |ui| {
                egui::Grid::new(("provider", i)).num_columns(2).spacing([12.0, 8.0]).show(ui, |ui| {
                    ui.label("Название");
                    ui.text_edit_singleline(&mut p.name);
                    ui.end_row();

                    ui.label("Формат API");
                    egui::ComboBox::from_id_salt(("provider_kind", i))
                        .selected_text(match p.kind {
                            ProviderKind::OpenAi => "OpenAI-совместимый",
                            ProviderKind::Anthropic => "Anthropic",
                        })
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut p.kind, ProviderKind::OpenAi, "OpenAI-совместимый");
                            ui.selectable_value(&mut p.kind, ProviderKind::Anthropic, "Anthropic");
                        });
                    ui.end_row();

                    ui.label("Адрес");
                    ui.add(egui::TextEdit::singleline(&mut p.base_url).desired_width(300.0));
                    ui.end_row();

                    ui.label("Модель");
                    ui.add(egui::TextEdit::singleline(&mut p.model).desired_width(300.0));
                    ui.end_row();

                    ui.label("Ключ API");
                    ui.add(egui::TextEdit::singleline(&mut p.api_key).password(true).desired_width(300.0));
                    ui.end_row();

                    ui.label("или переменная");
                    ui.add(
                        egui::TextEdit::singleline(&mut p.api_key_env)
                            .hint_text("например, ANTHROPIC_API_KEY")
                            .desired_width(300.0),
                    );
                    ui.end_row();

                    ui.label("Предел ответа");
                    ui.add(egui::DragValue::new(&mut p.max_tokens).range(256..=64000).suffix(" токенов"));
                    ui.end_row();
                });
            });
        }
    }
    if let Some(i) = remove {
        settings.providers.remove(i);
        if settings.active_provider >= settings.providers.len() {
            settings.active_provider = settings.providers.len().saturating_sub(1);
        }
    }
    ui.add_space(4.0);
    ui.menu_button("+ Добавить модель", |ui| {
        for preset in ProviderConfig::presets() {
            if ui.button(preset.name.as_str()).clicked() {
                settings.providers.push(preset);
                settings.active_provider = settings.providers.len() - 1;
                ui.close_menu();
            }
        }
    });
    ui.label(
        theme::muted(
            "Ключи хранятся в настройках пользователя, не в проекте, и в git не попадут. \
             Надёжнее указать имя переменной окружения, а поле ключа оставить пустым.",
        )
        .size(12.0),
    );
}
