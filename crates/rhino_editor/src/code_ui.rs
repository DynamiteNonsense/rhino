//! Вкладка «Код». Здесь Rust-скрипты проекта: список файлов, редактор
//! с подсветкой, создание нового скрипта одной кнопкой, сборка и запуск
//! игры через cargo. Ошибки компилятора подсвечиваются прямо в тексте.
//!
//! Это не замена полноценной IDE, а способ быстро поправить скрипт,
//! не выходя из редактора. Папка проекта остаётся обычным Cargo-крейтом,
//! и её можно открыть в VS Code или RustRover параллельно: изменения на
//! диске редактор подхватывает сам.

use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use egui::text::LayoutJob;
use egui::{Color32, FontId, RichText, TextFormat};
use rhino_core::Edit;

use crate::app::EditorApp;
use crate::console::Level;
use crate::{scaffold, theme};

const OUTPUT_LIMIT: usize = 3000;

#[derive(Default)]
pub struct CodeState {
    pub files: Vec<PathBuf>,
    /// Открытый файл, путь относительно папки проекта.
    pub open: Option<PathBuf>,
    pub text: String,
    saved: String,
    mtime: Option<SystemTime>,
    last_check: f64,
    pub new_name: String,
    pub focus_new_script: bool,
    job: Option<Job>,
    output: Vec<(Level, String)>,
    show_output: bool,
    diags: Vec<Diag>,
    ctx: Option<egui::Context>,
}

impl CodeState {
    pub fn modified(&self) -> bool {
        self.open.is_some() && self.text != self.saved
    }

    pub fn busy(&self) -> bool {
        self.job.is_some()
    }
}

struct Job {
    rx: Receiver<JobMsg>,
    child: Arc<Mutex<Option<Child>>>,
    run: bool,
}

enum JobMsg {
    Line(String),
    Done(bool),
}

/// Сообщение компилятора с привязкой к месту в файле.
#[derive(Clone)]
struct Diag {
    error: bool,
    file: PathBuf,
    line: usize,
    text: String,
}

// ---------- Файлы ----------

/// Перечитать список файлов. Если открытый файл пропал, открыть другой.
pub fn refresh(app: &mut EditorApp) {
    let Some(root) = app.root() else {
        app.code.files.clear();
        app.code.open = None;
        app.code.text.clear();
        app.code.saved.clear();
        return;
    };
    app.code.files = scaffold::rust_files(&root);
    let still_there = app
        .code
        .open
        .as_ref()
        .map(|p| app.code.files.contains(p))
        .unwrap_or(false);
    if !still_there {
        app.code.open = None;
        let preferred = PathBuf::from("src/scripts/example.rs");
        let pick = if app.code.files.contains(&preferred) {
            Some(preferred)
        } else {
            app.code
                .files
                .iter()
                .find(|p| p.starts_with("src/scripts") && !p.ends_with("mod.rs"))
                .or_else(|| app.code.files.first())
                .cloned()
        };
        if let Some(p) = pick {
            load(app, &root, p);
        }
    }
}

fn load(app: &mut EditorApp, root: &Path, rel: PathBuf) {
    let abs = root.join(&rel);
    match std::fs::read_to_string(&abs) {
        Ok(text) => {
            app.code.text = text.clone();
            app.code.saved = text;
            app.code.mtime = mtime(&abs);
            app.code.open = Some(rel);
        }
        Err(e) => app.console.error(format!("Не открыл {}: {e}", abs.display())),
    }
}

fn mtime(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

pub fn open_file(app: &mut EditorApp, rel: PathBuf) {
    if app.code.open.as_ref() == Some(&rel) {
        return;
    }
    // Переключаясь на другой файл, молча сохраняем текущий:
    // терять набранное из-за клика по списку обидно.
    save_open_file(app);
    if let Some(root) = app.root() {
        load(app, &root, rel);
    }
}

/// Записать открытый файл, если в нём есть изменения.
pub fn save_open_file(app: &mut EditorApp) {
    if !app.code.modified() {
        return;
    }
    let (Some(root), Some(rel)) = (app.root(), app.code.open.clone()) else { return };
    // Табы превращаем в пробелы: так принято в Rust, и rustfmt не будет ругаться.
    if app.code.text.contains('\t') {
        app.code.text = app.code.text.replace('\t', "    ");
    }
    let abs = root.join(&rel);
    match std::fs::write(&abs, &app.code.text) {
        Ok(()) => {
            app.code.saved = app.code.text.clone();
            app.code.mtime = mtime(&abs);
        }
        Err(e) => app.console.error(format!("Не сохранил {}: {e}", abs.display())),
    }
}

fn create_script(app: &mut EditorApp) {
    let Some(root) = app.root() else { return };
    let name = app.code.new_name.trim().to_string();
    if name.is_empty() {
        return;
    }
    match scaffold::new_script(&root, &name) {
        Ok(abs) => {
            app.code.new_name.clear();
            let rel = abs.strip_prefix(&root).map(Path::to_path_buf).unwrap_or(abs.clone());
            let script = abs
                .file_stem()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or(name);
            refresh(app);
            open_file(app, rel);
            // Сразу подключаем к открытой сцене: почти всегда скрипт
            // создают именно для неё. Отключить можно в инспекторе сцены.
            let scene = app.scene;
            app.queue(Edit::AttachScript { scene, name: script.clone() });
            app.console.good(format!("Создан скрипт {script} и подключён к сцене"));
            app.notify(format!("Скрипт {script} готов"));
        }
        Err(e) => {
            app.console.warn(e.clone());
            app.notify(e);
        }
    }
}

// ---------- Сборка и запуск ----------

/// Запустить `cargo build` или `cargo run` в папке проекта.
pub fn build(app: &mut EditorApp, run: bool) {
    if app.code.job.is_some() {
        app.notify("Cargo уже работает, дождитесь конца");
        return;
    }
    if app.root().is_none() {
        app.notify("Сначала сохраните проект в папку");
        return;
    }
    // Собранная игра читает rhino.json с диска, поэтому сохраняем всё.
    save_open_file(app);
    if app.dirty {
        app.save();
    }
    let Some(root) = app.root() else { return };

    let verb = if run { "run" } else { "build" };
    let mut cmd = Command::new("cargo");
    cmd.arg(verb)
        .arg("--color=never")
        .current_dir(&root)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    hide_console(&mut cmd);
    let spawned = cmd.spawn();
    let mut child = match spawned {
        Ok(c) => c,
        Err(e) => {
            let msg = format!("Не удалось запустить cargo: {e}. Установлен ли Rust (rustup.rs)?");
            app.console.error(msg.clone());
            app.notify(msg);
            return;
        }
    };

    let (tx, rx) = channel();
    let ctx = app.code.ctx.clone();
    let wake = move || {
        if let Some(c) = &ctx {
            c.request_repaint();
        }
    };
    if let Some(out) = child.stdout.take() {
        pipe(out, tx.clone(), wake.clone());
    }
    if let Some(err) = child.stderr.take() {
        pipe(err, tx.clone(), wake.clone());
    }
    let child = Arc::new(Mutex::new(Some(child)));
    {
        // Ждём завершения опросом, а не блокирующим wait(): иначе кнопка
        // «Стоп» не смогла бы забрать процесс, чтобы его убить.
        let child = child.clone();
        std::thread::spawn(move || loop {
            std::thread::sleep(Duration::from_millis(120));
            let status = match child.lock() {
                Ok(mut guard) => match guard.as_mut() {
                    Some(c) => c.try_wait().ok().flatten().map(|s| s.success()),
                    None => Some(false),
                },
                Err(_) => Some(false),
            };
            if let Some(ok) = status {
                let _ = tx.send(JobMsg::Done(ok));
                wake();
                break;
            }
        });
    }

    app.code.output.clear();
    app.code.diags.clear();
    app.code.show_output = true;
    app.code.job = Some(Job { rx, child, run });
    app.console.info(if run { "cargo run: собираю и запускаю игру…" } else { "cargo build…" });
}

/// На Windows редактор работает без консоли, и без этого флага каждый
/// запуск cargo открывал бы пустое чёрное окно.
pub fn hide_console(cmd: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(not(windows))]
    let _ = cmd;
}

fn pipe<R: Read + Send + 'static>(src: R, tx: Sender<JobMsg>, wake: impl Fn() + Send + 'static) {
    std::thread::spawn(move || {
        for line in BufReader::new(src).lines().map_while(Result::ok) {
            if tx.send(JobMsg::Line(line)).is_err() {
                break;
            }
            wake();
        }
    });
}

pub fn stop(app: &mut EditorApp) {
    if let Some(job) = &app.code.job {
        if let Ok(mut guard) = job.child.lock() {
            if let Some(c) = guard.as_mut() {
                let _ = c.kill();
            }
        }
    }
}

/// Разбор очередной строки вывода cargo. Заголовок ошибки запоминаем,
/// а когда следом приходит строка `--> файл:строка:столбец`, связываем их.
fn classify(line: &str) -> Level {
    let t = line.trim_start();
    if t.starts_with("error") {
        Level::Error
    } else if t.starts_with("warning") {
        Level::Warn
    } else if t.starts_with("Finished") {
        Level::Good
    } else if t.starts_with("Compiling") || t.starts_with("Running") || t.starts_with("-->") || t.starts_with('|') {
        Level::Info
    } else {
        Level::Game
    }
}

fn parse_location(line: &str) -> Option<(PathBuf, usize)> {
    let rest = line.trim_start().strip_prefix("-->")?.trim();
    let mut parts = rest.rsplitn(3, ':');
    let _col = parts.next()?;
    let line_no: usize = parts.next()?.parse().ok()?;
    let file = parts.next()?;
    Some((PathBuf::from(file.replace('\\', "/")), line_no))
}

pub fn poll(app: &mut EditorApp, ctx: &egui::Context) {
    if app.code.ctx.is_none() {
        app.code.ctx = Some(ctx.clone());
    }

    // Файл могли поменять снаружи: ИИ-агент через MCP или внешняя IDE.
    if app.time - app.code.last_check > 1.0 {
        app.code.last_check = app.time;
        watch_disk(app);
    }

    let Some(job) = &app.code.job else { return };
    let run = job.run;
    let msgs: Vec<JobMsg> = job.rx.try_iter().collect();
    let mut finished = None;
    for m in msgs {
        match m {
            JobMsg::Line(line) => {
                let level = classify(&line);
                if let Some((file, line_no)) = parse_location(&line) {
                    // Заголовок сообщения обычно двумя строками выше.
                    let header = app
                        .code
                        .output
                        .iter()
                        .rev()
                        .take(4)
                        .find(|(l, _)| matches!(l, Level::Error | Level::Warn))
                        .cloned();
                    if let Some((l, text)) = header {
                        app.code.diags.push(Diag { error: l == Level::Error, file, line: line_no, text });
                    }
                }
                if run && level == Level::Game {
                    app.console.push(Level::Game, line.clone());
                }
                app.code.output.push((level, line));
                if app.code.output.len() > OUTPUT_LIMIT {
                    app.code.output.remove(0);
                }
            }
            JobMsg::Done(ok) => finished = Some(ok),
        }
    }

    if let Some(ok) = finished {
        app.code.job = None;
        let errors = app.code.diags.iter().filter(|d| d.error).count();
        if run {
            if ok {
                app.console.good("Игра закрыта");
            } else if errors > 0 {
                app.console.error(format!("Игра не собралась, ошибок: {errors}. Подробности во вкладке «Код»."));
                app.notify("Ошибки в коде");
            } else {
                app.console.info("Игра завершилась");
            }
        } else if ok {
            let warns = app.code.diags.iter().filter(|d| !d.error).count();
            app.console.good(if warns > 0 { format!("Сборка прошла, предупреждений: {warns}") } else { "Сборка прошла".to_string() });
            app.notify("Собрано");
        } else {
            app.console.error(format!("Сборка упала, ошибок: {errors}"));
            app.notify("Ошибки в коде");
        }
    }
}

fn watch_disk(app: &mut EditorApp) {
    let Some(root) = app.root() else { return };
    let files = scaffold::rust_files(&root);
    if files != app.code.files {
        app.code.files = files;
    }
    let Some(rel) = app.code.open.clone() else {
        if !app.code.files.is_empty() {
            refresh(app);
        }
        return;
    };
    let abs = root.join(&rel);
    let now = mtime(&abs);
    if now.is_none() {
        refresh(app);
        return;
    }
    if now != app.code.mtime {
        if app.code.modified() {
            // Конфликт: правили и тут, и там. Ничего не трогаем, только предупреждаем.
            app.code.mtime = now;
            app.console.warn(format!(
                "{} изменился на диске, но у вас тут несохранённая правка. При сохранении победит версия из редактора.",
                rel.display()
            ));
        } else if let Ok(text) = std::fs::read_to_string(&abs) {
            app.code.text = text.clone();
            app.code.saved = text;
            app.code.mtime = now;
            app.console.info(format!("{} обновлён с диска", rel.display()));
        }
    }
}

// ---------- Интерфейс ----------

pub fn show(app: &mut EditorApp, ui: &mut egui::Ui) {
    if app.root().is_none() {
        ui.add_space(30.0);
        ui.vertical_centered(|ui| {
            ui.label(RichText::new("Код появится, когда у проекта будет папка").size(16.0));
            ui.add_space(6.0);
            ui.label(theme::muted(
                "Проект Rhino это обычный Cargo-крейт: rhino.json с данными игры и src/ с Rust-скриптами.",
            ));
            ui.add_space(12.0);
            if ui.button("Сохранить проект в папку…").clicked() {
                app.save_as();
            }
        });
        return;
    }

    let height = ui.available_height();
    ui.horizontal_top(|ui| {
        ui.allocate_ui_with_layout(
            egui::vec2(200.0, height),
            egui::Layout::top_down(egui::Align::Min),
            |ui| sidebar(app, ui),
        );
        ui.add_space(6.0);
        ui.allocate_ui_with_layout(
            egui::vec2(ui.available_width(), height),
            egui::Layout::top_down(egui::Align::Min),
            |ui| editor(app, ui),
        );
    });
}

fn sidebar(app: &mut EditorApp, ui: &mut egui::Ui) {
    ui.set_width(200.0);
    let busy = app.code.busy();
    ui.horizontal(|ui| {
        if ui
            .add_enabled(!busy, egui::Button::new("Собрать"))
            .on_hover_text("cargo build: проверить, что код компилируется")
            .clicked()
        {
            build(app, false);
        }
        if ui
            .add_enabled(!busy, egui::Button::new(RichText::new("▶ Игра").color(theme::ACCENT)))
            .on_hover_text("cargo run: собрать и запустить игру отдельным окном, вместе с Rust-скриптами")
            .clicked()
        {
            build(app, true);
        }
    });
    if busy {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(theme::muted("cargo работает"));
            if ui.small_button("Стоп").clicked() {
                stop(app);
            }
        });
    }

    theme::section(ui, "Файлы");
    let files = app.code.files.clone();
    let open = app.code.open.clone();
    let modified = app.code.modified();
    let bad_files: Vec<PathBuf> = app.code.diags.iter().filter(|d| d.error).map(|d| d.file.clone()).collect();
    egui::ScrollArea::vertical()
        .id_salt("code_files")
        .max_height((ui.available_height() - 90.0).max(60.0))
        .show(ui, |ui| {
            for f in files {
                let shown = f
                    .strip_prefix("src")
                    .unwrap_or(&f)
                    .to_string_lossy()
                    .replace('\\', "/");
                let is_open = open.as_ref() == Some(&f);
                let mut text = RichText::new(shown).monospace().size(12.5);
                if bad_files.contains(&f) {
                    text = text.color(theme::BAD);
                }
                ui.horizontal(|ui| {
                    if ui.selectable_label(is_open, text).clicked() {
                        open_file(app, f.clone());
                    }
                    if is_open && modified {
                        ui.label(RichText::new("●").size(9.0).color(theme::WARN));
                    }
                });
            }
        });

    theme::section(ui, "Новый скрипт");
    let r = ui.add(
        egui::TextEdit::singleline(&mut app.code.new_name)
            .hint_text("например, enemy_ai")
            .desired_width(150.0),
    );
    if app.code.focus_new_script {
        r.request_focus();
        app.code.focus_new_script = false;
    }
    let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
    if (ui.button("Создать").clicked() || enter) && !app.code.new_name.trim().is_empty() {
        create_script(app);
    }
}

fn editor(app: &mut EditorApp, ui: &mut egui::Ui) {
    let Some(rel) = app.code.open.clone() else {
        ui.label(theme::muted("Выберите файл слева или создайте новый скрипт."));
        return;
    };

    ui.horizontal(|ui| {
        ui.label(RichText::new(rel.to_string_lossy().replace('\\', "/")).monospace().strong());
        if app.code.modified() {
            if ui.small_button("Сохранить").on_hover_text("Ctrl S сохраняет и проект, и файл").clicked() {
                save_open_file(app);
            }
        } else {
            ui.label(theme::muted("сохранён").size(12.0));
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if !app.code.output.is_empty() {
                let label = if app.code.show_output { "Скрыть вывод" } else { "Вывод cargo" };
                if ui.add(egui::Button::new(theme::muted(label)).frame(false)).clicked() {
                    app.code.show_output = !app.code.show_output;
                }
            }
            ui.label(
                theme::muted("Скрипты работают в собранной игре. ▶ в шапке запускает события и поведения.")
                    .size(11.5),
            )
            .on_hover_text(
                "Rust компилируется, поэтому скрипты оживают через «▶ Игра» слева (cargo run). \
                 Кнопка «Играть» в шапке мгновенно запускает сцену без компиляции.",
            );
        });
    });

    let output_h = if app.code.show_output && !app.code.output.is_empty() { 130.0 } else { 0.0 };
    let editor_h = (ui.available_height() - output_h - 8.0).max(80.0);

    let bad_lines: Vec<(usize, bool)> = app
        .code
        .diags
        .iter()
        .filter(|d| d.file == rel)
        .map(|d| (d.line, d.error))
        .collect();
    let mut layouter = |ui: &egui::Ui, text: &str, wrap: f32| {
        let mut job = highlight(text, &bad_lines);
        job.wrap.max_width = wrap;
        ui.fonts(|f| f.layout_job(job))
    };

    egui::Frame::none()
        .fill(Color32::from_rgb(16, 17, 20))
        .rounding(10.0)
        .inner_margin(egui::Margin::same(8.0))
        .show(ui, |ui| {
            egui::ScrollArea::both()
                .id_salt("code_editor")
                .max_height(editor_h)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.add(
                        egui::TextEdit::multiline(&mut app.code.text)
                            .code_editor()
                            .lock_focus(true)
                            .frame(false)
                            .desired_width(f32::INFINITY)
                            .desired_rows(12)
                            .layouter(&mut layouter),
                    );
                });
        });

    if output_h > 0.0 {
        ui.add_space(6.0);
        output_panel(app, ui, output_h);
    }
}

fn output_panel(app: &mut EditorApp, ui: &mut egui::Ui, height: f32) {
    let diags = app.code.diags.clone();
    let mut jump: Option<PathBuf> = None;
    egui::ScrollArea::vertical()
        .id_salt("code_output")
        .max_height(height)
        .auto_shrink([false, true])
        .stick_to_bottom(diags.is_empty())
        .show(ui, |ui| {
            if !diags.is_empty() {
                // Сначала короткий список проблем со ссылками на файлы,
                // сырой вывод cargo ниже, если захочется подробностей.
                for d in &diags {
                    let color = if d.error { theme::BAD } else { theme::WARN };
                    let label = format!("{}:{}  {}", d.file.display(), d.line, d.text.trim());
                    if ui
                        .add(egui::Label::new(RichText::new(label).monospace().size(12.5).color(color)).sense(egui::Sense::click()))
                        .on_hover_text("Открыть файл")
                        .clicked()
                    {
                        jump = Some(d.file.clone());
                    }
                }
                ui.separator();
            }
            for (level, line) in &app.code.output {
                let color = match level {
                    Level::Error => theme::BAD,
                    Level::Warn => theme::WARN,
                    Level::Good => theme::GOOD,
                    Level::Info => theme::MUTED,
                    Level::Game => theme::TEXT,
                };
                ui.label(RichText::new(line.as_str()).monospace().size(12.0).color(color));
            }
        });
    if let Some(f) = jump {
        if app.code.files.contains(&f) {
            open_file(app, f);
        }
    }
}

// ---------- Подсветка ----------

const KEYWORDS: &[&str] = &[
    "as", "break", "const", "continue", "crate", "else", "enum", "extern", "false", "fn", "for",
    "if", "impl", "in", "let", "loop", "match", "mod", "move", "mut", "pub", "ref", "return",
    "self", "Self", "static", "struct", "super", "trait", "true", "type", "unsafe", "use",
    "where", "while", "async", "await", "dyn",
];

const C_TEXT: Color32 = Color32::from_rgb(214, 218, 224);
const C_KEYWORD: Color32 = Color32::from_rgb(198, 146, 234);
const C_STRING: Color32 = Color32::from_rgb(152, 200, 121);
const C_COMMENT: Color32 = Color32::from_rgb(110, 118, 130);
const C_NUMBER: Color32 = Color32::from_rgb(232, 165, 102);
const C_TYPE: Color32 = Color32::from_rgb(110, 200, 210);
const C_MACRO: Color32 = Color32::from_rgb(236, 200, 110);
const C_FN: Color32 = Color32::from_rgb(120, 170, 255);

/// Простая подсветка Rust без внешних зависимостей. Она не понимает код
/// по-настоящему, но отличает ключевые слова, строки, комментарии, числа,
/// типы и макросы, а этого хватает, чтобы глазу было за что зацепиться.
fn highlight(code: &str, bad: &[(usize, bool)]) -> LayoutJob {
    let mut job = LayoutJob::default();
    let font = FontId::monospace(13.5);
    let mut in_block = false;
    let mut in_str = false;

    for (n, line) in code.split_inclusive('\n').enumerate() {
        let bg = match bad.iter().find(|(l, _)| *l == n + 1) {
            Some((_, true)) => theme::BAD.gamma_multiply(0.18),
            Some((_, false)) => theme::WARN.gamma_multiply(0.14),
            None => Color32::TRANSPARENT,
        };
        let mut push = |s: &str, color: Color32| {
            job.append(
                s,
                0.0,
                TextFormat { font_id: font.clone(), color, background: bg, ..Default::default() },
            );
        };

        let mut pos = 0;
        while pos < line.len() {
            let rest = &line[pos..];
            let c = rest.chars().next().unwrap_or(' ');

            if in_block {
                match rest.find("*/") {
                    Some(p) => {
                        push(&rest[..p + 2], C_COMMENT);
                        pos += p + 2;
                        in_block = false;
                    }
                    None => {
                        push(rest, C_COMMENT);
                        pos = line.len();
                    }
                }
                continue;
            }
            if in_str {
                let mut end = None;
                let mut escaped = false;
                for (i, ch) in rest.char_indices() {
                    if escaped {
                        escaped = false;
                    } else if ch == '\\' {
                        escaped = true;
                    } else if ch == '"' {
                        end = Some(i + 1);
                        break;
                    }
                }
                let len = end.unwrap_or(rest.len());
                push(&rest[..len], C_STRING);
                pos += len;
                in_str = end.is_none();
                continue;
            }
            if rest.starts_with("//") {
                push(rest, C_COMMENT);
                break;
            }
            if rest.starts_with("/*") {
                push("/*", C_COMMENT);
                pos += 2;
                in_block = true;
                continue;
            }
            if c == '"' {
                push("\"", C_STRING);
                pos += 1;
                in_str = true;
                continue;
            }
            if c == '\'' {
                // Символ вроде 'a' или '\n'. Всё остальное считаем
                // временем жизни и красим как обычный текст.
                let chars: Vec<char> = rest.chars().take(4).collect();
                let len = if chars.get(1) == Some(&'\\') {
                    rest[2..].find('\'').map(|p| p + 3)
                } else if chars.get(2) == Some(&'\'') {
                    Some(rest.char_indices().nth(2).map(|(i, _)| i + 1).unwrap_or(rest.len()))
                } else {
                    None
                };
                match len {
                    Some(l) if l <= rest.len() => {
                        push(&rest[..l], C_STRING);
                        pos += l;
                    }
                    _ => {
                        push("'", C_TEXT);
                        pos += 1;
                    }
                }
                continue;
            }
            if c.is_ascii_digit() {
                let mut len = rest
                    .char_indices()
                    .find(|(_, ch)| !(ch.is_ascii_alphanumeric() || *ch == '_'))
                    .map(|(i, _)| i)
                    .unwrap_or(rest.len());
                // Дробная часть, но не диапазон вроде 0..10.
                let tail = &rest[len..];
                if tail.starts_with('.') && tail[1..].starts_with(|ch: char| ch.is_ascii_digit()) {
                    len += 1 + tail[1..]
                        .char_indices()
                        .find(|(_, ch)| !(ch.is_ascii_alphanumeric() || *ch == '_'))
                        .map(|(i, _)| i)
                        .unwrap_or(tail.len() - 1);
                }
                push(&rest[..len], C_NUMBER);
                pos += len;
                continue;
            }
            if c.is_alphabetic() || c == '_' {
                let len = rest
                    .char_indices()
                    .find(|(_, ch)| !(ch.is_alphanumeric() || *ch == '_'))
                    .map(|(i, _)| i)
                    .unwrap_or(rest.len());
                let word = &rest[..len];
                let next = rest[len..].chars().next();
                if KEYWORDS.contains(&word) {
                    push(word, C_KEYWORD);
                } else if next == Some('!') {
                    push(word, C_MACRO);
                    push("!", C_MACRO);
                    pos += 1;
                } else if word.starts_with(|ch: char| ch.is_uppercase()) {
                    push(word, C_TYPE);
                } else if next == Some('(') {
                    push(word, C_FN);
                } else {
                    push(word, C_TEXT);
                }
                pos += len;
                continue;
            }
            let len = c.len_utf8();
            push(&rest[..len], C_TEXT);
            pos += len;
        }
    }
    job
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn location_is_parsed() {
        let (f, l) = parse_location("  --> src/scripts/enemy.rs:12:9").unwrap();
        assert_eq!(f, PathBuf::from("src/scripts/enemy.rs"));
        assert_eq!(l, 12);
    }

    #[test]
    fn highlight_keeps_all_text() {
        let code = "fn main() {\n    let s = \"при\\\"вет\"; // ком\n    /* блок\n */ let c = '\\n'; 0..10; 1.5f32\n}";
        let job = highlight(code, &[]);
        assert_eq!(job.text, code);
    }
}
