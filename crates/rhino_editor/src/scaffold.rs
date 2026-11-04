//! Файлы проекта на диске. Проект Rhino это обычный Cargo-крейт:
//!
//! ```text
//! моя-игра/
//!   rhino.json          сцены, объекты, события
//!   Cargo.toml
//!   src/main.rs         запуск игры
//!   src/scripts/mod.rs  список скриптов
//!   src/scripts/*.rs    сами скрипты
//!   assets/             картинки и звуки
//! ```
//!
//! Код игры живёт рядом с данными, его можно открыть в любой IDE,
//! и rust-analyzer увидит все типы движка.

use std::path::{Path, PathBuf};

pub const PROJECT_FILE: &str = "rhino.json";
const REGISTER_MARK: &str = "// rhino:register";

/// Путь к крейту рантайма, на который будут ссылаться игры.
/// Пока движок не опубликован на crates.io, проекты ссылаются на него по пути.
///
/// Ищем по порядку: переменная RHINO_RUNTIME, папки выше exe (exe обычно
/// лежит в target/release внутри репозитория или рядом с папкой crates),
/// и в конце путь, запомненный при сборке. Так работает и exe, собранный
/// на другой машине, если положить его в папку с исходниками движка.
fn runtime_path() -> String {
    let marker = |dir: &Path| dir.join("Cargo.toml").is_file();
    let mut found: Option<PathBuf> = std::env::var_os("RHINO_RUNTIME")
        .map(PathBuf::from)
        .filter(|p| marker(p));
    if found.is_none() {
        if let Ok(exe) = std::env::current_exe() {
            found = exe
                .ancestors()
                .map(|a| a.join("crates").join("rhino_runtime"))
                .find(|p| marker(p));
        }
    }
    let p = found.unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..").join("rhino_runtime"));
    let p = p.canonicalize().unwrap_or(p);
    // canonicalize на Windows добавляет префикс \\?\, cargo его не любит.
    let s = p.to_string_lossy().replace('\\', "/");
    s.strip_prefix("//?/").map(str::to_string).unwrap_or(s)
}

fn crate_name(dir: &Path) -> String {
    let raw = dir
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "game".into());
    let mut name: String = raw
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '_' })
        .collect();
    name = name.trim_matches('_').to_string();
    if name.is_empty() || name.starts_with(|c: char| c.is_ascii_digit()) {
        name = format!("game_{name}");
    }
    name
}

fn write_if_missing(path: &Path, content: &str) -> Result<(), String> {
    if path.exists() {
        return Ok(());
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("Не создал {}: {e}", dir.display()))?;
    }
    std::fs::write(path, content).map_err(|e| format!("Не записал {}: {e}", path.display()))
}

/// Создаёт недостающие файлы проекта. Существующие не трогает,
/// так что вызывать можно и для уже готовой папки.
pub fn ensure(dir: &Path) -> Result<PathBuf, String> {
    std::fs::create_dir_all(dir.join("assets")).map_err(|e| e.to_string())?;

    write_if_missing(
        &dir.join("Cargo.toml"),
        &format!(
            "[package]\nname = \"{}\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[dependencies]\nrhino_runtime = {{ path = \"{}\" }}\n\n# Пустая секция делает игру отдельным workspace. Без неё cargo ругается,\n# если папку игры положить внутрь репозитория движка.\n[workspace]\n",
            crate_name(dir),
            runtime_path()
        ),
    )?;

    write_if_missing(
        &dir.join("src/main.rs"),
        r#"mod scripts;

fn main() {
    // Игра читает тот же rhino.json, который вы редактируете в Rhino.
    let project = concat!(env!("CARGO_MANIFEST_DIR"), "/rhino.json");
    if let Err(e) = rhino_runtime::run(project, scripts::registry()) {
        eprintln!("Игра не запустилась: {e}");
    }
}
"#,
    )?;

    write_if_missing(
        &dir.join("src/scripts/mod.rs"),
        &format!(
            r#"// Здесь перечислены все Rust-скрипты проекта.
// Редактор сам дописывает сюда новые, но править руками тоже можно.

use rhino_runtime::prelude::*;

pub mod example;

pub fn registry() -> ScriptRegistry {{
    let mut r = ScriptRegistry::new();
    r.add::<example::Example>("example");
    {REGISTER_MARK}
    r
}}
"#
        ),
    )?;

    write_if_missing(&dir.join("src/scripts/example.rs"), &script_template("Example", "example"))?;
    write_if_missing(&dir.join(".gitignore"), "/target\n")?;

    Ok(dir.join(PROJECT_FILE))
}

fn script_template(type_name: &str, name: &str) -> String {
    format!(
        r#"use rhino_runtime::prelude::*;

/// Скрипт «{name}». Подключите его к сцене в инспекторе сцены,
/// и он начнёт работать в собранной игре.
#[derive(Default)]
pub struct {type_name} {{
    time: f32,
}}

impl Script for {type_name} {{
    fn start(&mut self, world: &mut World) {{
        world.log("{name}: сцена загружена");
    }}

    fn update(&mut self, world: &mut World, dt: f32) {{
        self.time += dt;
        // Пример: покачиваем все монеты вверх-вниз.
        let Some(coin) = world.type_id("Монета") else {{ return }};
        let wave = (self.time * 4.0).cos() * 0.4;
        for id in world.ids_of(coin) {{
            if let Some(e) = world.get_mut(id) {{
                e.transform.position.y += wave;
            }}
        }}
    }}

    /// Сюда приходят вызовы из листа событий: действие «Вызвать Rust-скрипт».
    fn call(&mut self, function: &str, world: &mut World) {{
        match function {{
            "hello" => world.log("Привет из Rust!"),
            other => world.log(format!("{name}: функции {{other}} нет")),
        }}
    }}
}}
"#
    )
}

fn to_type_name(name: &str) -> String {
    name.split('_')
        .filter(|p| !p.is_empty())
        .map(|p| {
            let mut c = p.chars();
            match c.next() {
                Some(f) => f.to_ascii_uppercase().to_string() + c.as_str(),
                None => String::new(),
            }
        })
        .collect()
}

/// Создаёт файл скрипта и регистрирует его в `mod.rs`. Возвращает путь к файлу.
pub fn new_script(dir: &Path, raw_name: &str) -> Result<PathBuf, String> {
    let name: String = raw_name
        .trim()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '_' })
        .collect();
    let name = name.trim_matches('_').to_string();
    if name.is_empty() || name.starts_with(|c: char| c.is_ascii_digit()) {
        return Err("Имя скрипта: латиница, цифры и подчёркивание, начинается с буквы".into());
    }
    let file = dir.join("src/scripts").join(format!("{name}.rs"));
    if file.exists() {
        return Err(format!("Скрипт {name} уже есть"));
    }
    let ty = to_type_name(&name);
    write_if_missing(&file, &script_template(&ty, &name))?;

    let mod_path = dir.join("src/scripts/mod.rs");
    let mut text = std::fs::read_to_string(&mod_path).map_err(|e| e.to_string())?;
    let mod_line = format!("pub mod {name};");
    if !text.contains(&mod_line) {
        // Ставим объявление модуля после последнего `pub mod`, а если их нет,
        // в самое начало.
        let insert_at = text
            .match_indices("pub mod ")
            .last()
            .and_then(|(i, _)| text[i..].find('\n').map(|n| i + n + 1))
            .unwrap_or(0);
        text.insert_str(insert_at, &format!("{mod_line}\n"));
    }
    let reg_line = format!("r.add::<{name}::{ty}>(\"{name}\");\n    ");
    match text.find(REGISTER_MARK) {
        Some(i) => text.insert_str(i, &reg_line),
        None => {
            return Err(format!(
                "Файл создан, но в mod.rs нет метки «{REGISTER_MARK}». Добавьте r.add::<{name}::{ty}>(\"{name}\"); вручную."
            ))
        }
    }
    std::fs::write(&mod_path, text).map_err(|e| e.to_string())?;
    Ok(file)
}

/// Имена скриптов из `mod.rs`: всё, что зарегистрировано через `r.add`.
pub fn script_names(dir: &Path) -> Vec<String> {
    let Ok(text) = std::fs::read_to_string(dir.join("src/scripts/mod.rs")) else {
        return Vec::new();
    };
    text.lines()
        .filter(|l| l.trim_start().starts_with("r.add::<"))
        .filter_map(|l| {
            let start = l.find("(\"")? + 2;
            let end = l[start..].find('"')? + start;
            Some(l[start..end].to_string())
        })
        .collect()
}

/// Все .rs-файлы в src, пути относительно папки проекта.
pub fn rust_files(dir: &Path) -> Vec<PathBuf> {
    fn walk(root: &Path, d: &Path, out: &mut Vec<PathBuf>) {
        let Ok(entries) = std::fs::read_dir(d) else { return };
        for e in entries.flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(root, &p, out);
            } else if p.extension().map(|x| x == "rs").unwrap_or(false) {
                if let Ok(rel) = p.strip_prefix(root) {
                    out.push(rel.to_path_buf());
                }
            }
        }
    }
    let mut out = Vec::new();
    walk(dir, &dir.join("src"), &mut out);
    out.sort();
    out
}
