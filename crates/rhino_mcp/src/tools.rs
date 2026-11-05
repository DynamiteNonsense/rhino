//! Инструменты, которые видит ИИ-агент. Ими же пользуется встроенный
//! ассистент редактора, так что поведение у внешних и внутренних агентов одно.

use std::path::{Component, Path, PathBuf};

use rhino_core::{
    Action, Animation, Behavior, Color, CompareOp, Condition, Edit, Event, Id, Key, Project, Value, Vec2,
    Visual,
};
use serde_json::{json, Value as Json};

use crate::backend::Backend;

fn tool(name: &str, description: &str, schema: Json) -> Json {
    json!({ "name": name, "description": description, "inputSchema": schema })
}

fn no_args() -> Json {
    json!({ "type": "object", "properties": {} })
}

pub fn definitions() -> Vec<Json> {
    vec![
        tool(
            "project_overview",
            "Сводка проекта: типы объектов с поведениями и переменными, сцены, количество экземпляров, события в читаемом виде, подключённые скрипты. Начинай с этого инструмента, здесь же видны номера (id) для правок.",
            no_args(),
        ),
        tool(
            "get_scene",
            "Подробно о сцене: все экземпляры с координатами и лист событий в JSON. Пригодится перед правкой событий через replace_event.",
            json!({ "type": "object", "properties": {
                "scene": { "type": "string", "description": "Имя или номер сцены. Если не указать, берётся стартовая." }
            }}),
        ),
        tool(
            "create_object_type",
            "Создаёт тип объекта. Возвращает его номер.",
            json!({ "type": "object", "required": ["name"], "properties": {
                "name": { "type": "string" },
                "shape": { "type": "string", "enum": ["rect", "ellipse", "sprite", "text"], "default": "rect" },
                "color": { "type": "string", "description": "Цвет в виде #rrggbb" },
                "width": { "type": "number" },
                "height": { "type": "number" },
                "sprite_path": { "type": "string", "description": "Путь к картинке относительно папки проекта" },
                "text": { "type": "string" },
                "behaviors": { "type": "array", "items": { "type": "string",
                    "enum": ["platform", "eight_direction", "bullet", "solid", "rotate", "bound_to_scene", "destroy_outside", "scroll_to"] } },
                "variables": { "type": "object", "description": "Переменные и значения по умолчанию, например {\"здоровье\": 3}" },
                "animations": { "type": "array", "description": "Только для shape=sprite. Первая анимация основная.",
                    "items": { "type": "object", "required": ["name"], "properties": {
                        "name": { "type": "string" },
                        "frames": { "type": "array", "items": { "type": "string" }, "description": "Пути к кадрам относительно папки проекта" },
                        "fps": { "type": "number", "default": 8 },
                        "looping": { "type": "boolean", "default": true }
                    }}}
            }}),
        ),
        tool(
            "place_instances",
            "Ставит на сцену один или несколько экземпляров типа.",
            json!({ "type": "object", "required": ["object", "positions"], "properties": {
                "scene": { "type": "string", "description": "Имя или номер сцены, по умолчанию стартовая" },
                "object": { "type": "string", "description": "Имя или номер типа" },
                "positions": { "type": "array", "items": { "type": "array", "items": { "type": "number" }, "minItems": 2, "maxItems": 2 } }
            }}),
        ),
        tool(
            "apply_edits",
            "Применяет список правок по порядку. Каждая правка это объект с полем op. Если правка не прошла, следующие не применяются. Формат и примеры в edit_reference.",
            json!({ "type": "object", "required": ["edits"], "properties": {
                "edits": { "type": "array", "items": { "type": "object" } }
            }}),
        ),
        tool(
            "edit_reference",
            "Справка с примерами: все виды правок, условий, действий и поведений в точном JSON-формате.",
            no_args(),
        ),
        tool("list_files", "Список файлов проекта (без target и .git).", no_args()),
        tool(
            "read_file",
            "Читает файл проекта, например src/scripts/mod.rs.",
            json!({ "type": "object", "required": ["path"], "properties": { "path": { "type": "string" } } }),
        ),
        tool(
            "write_file",
            "Записывает файл проекта целиком. Новые скрипты кладут в src/scripts и регистрируют в src/scripts/mod.rs.",
            json!({ "type": "object", "required": ["path", "content"], "properties": {
                "path": { "type": "string" }, "content": { "type": "string" }
            }}),
        ),
        tool(
            "build_project",
            "Запускает cargo build в папке проекта и возвращает конец вывода компилятора. Используй после правок Rust-кода.",
            no_args(),
        ),
    ]
}

pub fn call(backend: &mut dyn Backend, name: &str, args: &Json) -> Result<String, String> {
    match name {
        "project_overview" => overview(&backend.project()?),
        "get_scene" => {
            let p = backend.project()?;
            let scene = resolve_scene(&p, args.get("scene"))?;
            let s = p.scene(scene).unwrap();
            let readable = describe_events(&p, &s.events.events, 0);
            Ok(format!(
                "Сцена «{}» (id {}), события по-человечески:\n{}\nJSON сцены:\n{}",
                s.name,
                s.id,
                if readable.is_empty() { "  пока пусто\n".into() } else { readable },
                serde_json::to_string_pretty(s).unwrap_or_default()
            ))
        }
        "create_object_type" => create_object_type(backend, args),
        "place_instances" => {
            let p = backend.project()?;
            let scene = resolve_scene(&p, args.get("scene"))?;
            let object = resolve_type(&p, args.get("object"))?;
            let positions = args
                .get("positions")
                .and_then(Json::as_array)
                .ok_or("Нужен список positions")?;
            let mut ids = Vec::new();
            for pos in positions {
                let x = pos.get(0).and_then(Json::as_f64).ok_or("Позиция должна быть [x, y]")?;
                let y = pos.get(1).and_then(Json::as_f64).ok_or("Позиция должна быть [x, y]")?;
                let id = backend.apply(Edit::PlaceInstance {
                    scene,
                    object,
                    x: x as f32,
                    y: y as f32,
                    layer: None,
                })?;
                ids.extend(id.map(|i| i.0));
            }
            Ok(format!("Поставил {} шт., номера: {:?}", ids.len(), ids))
        }
        "apply_edits" => {
            let edits = args
                .get("edits")
                .and_then(Json::as_array)
                .ok_or("Нужен список edits")?;
            let mut report = Vec::new();
            for (i, raw) in edits.iter().enumerate() {
                let edit: Edit = serde_json::from_value(raw.clone())
                    .map_err(|e| format!("Правка №{i} не разобрана: {e}. Сверься с edit_reference."))?;
                match backend.apply(edit) {
                    Ok(Some(id)) => report.push(format!("№{i}: готово, создан id {id}")),
                    Ok(None) => report.push(format!("№{i}: готово")),
                    Err(e) => {
                        report.push(format!("№{i}: ошибка: {e}. Остальные правки не применялись."));
                        return Err(report.join("\n"));
                    }
                }
            }
            Ok(report.join("\n"))
        }
        "edit_reference" => Ok(reference()),
        "list_files" => {
            let root = root(backend)?;
            let mut out = Vec::new();
            walk(&root, &root, &mut out);
            out.sort();
            Ok(out.join("\n"))
        }
        "read_file" => {
            let path = safe_path(&root(backend)?, str_arg(args, "path")?)?;
            std::fs::read_to_string(&path).map_err(|e| format!("Не прочитал {}: {e}", path.display()))
        }
        "write_file" => {
            let path = safe_path(&root(backend)?, str_arg(args, "path")?)?;
            let content = str_arg(args, "content")?;
            if let Some(dir) = path.parent() {
                std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
            }
            std::fs::write(&path, content).map_err(|e| format!("Не записал {}: {e}", path.display()))?;
            Ok(format!("Записал {} байт в {}", content.len(), path.display()))
        }
        "build_project" => {
            let root = root(backend)?;
            let mut cmd = std::process::Command::new("cargo");
            cmd.arg("build").arg("--color=never").current_dir(&root);
            #[cfg(windows)]
            {
                // Без этого флага из редактора без консоли всплывало бы пустое окно.
                use std::os::windows::process::CommandExt;
                cmd.creation_flags(0x0800_0000);
            }
            let out = cmd
                .output()
                .map_err(|e| format!("Не удалось запустить cargo: {e}"))?;
            let mut text = String::from_utf8_lossy(&out.stderr).to_string();
            text.push_str(&String::from_utf8_lossy(&out.stdout));
            let tail = tail_chars(&text, 6000);
            if out.status.success() {
                Ok(format!("Сборка прошла.\n{tail}"))
            } else {
                Err(format!("Сборка упала.\n{tail}"))
            }
        }
        other => Err(format!("Нет такого инструмента: {other}")),
    }
}

fn str_arg<'a>(args: &'a Json, key: &str) -> Result<&'a str, String> {
    args.get(key)
        .and_then(Json::as_str)
        .ok_or_else(|| format!("Не хватает параметра {key}"))
}

fn root(backend: &dyn Backend) -> Result<PathBuf, String> {
    backend
        .root()
        .ok_or_else(|| "Проект ещё не сохранён в папку, файлов кода пока нет".to_string())
}

fn tail_chars(s: &str, max: usize) -> String {
    let count = s.chars().count();
    if count <= max {
        return s.to_string();
    }
    let tail: String = s.chars().skip(count - max).collect();
    format!("…{tail}")
}

/// Не выпускаем агента за пределы папки проекта.
fn safe_path(root: &Path, rel: &str) -> Result<PathBuf, String> {
    let rel_path = Path::new(rel);
    if rel_path.is_absolute()
        || rel_path
            .components()
            .any(|c| matches!(c, Component::ParentDir | Component::Prefix(_) | Component::RootDir))
    {
        return Err("Путь должен быть внутри папки проекта и без ..".into());
    }
    Ok(root.join(rel_path))
}

fn walk(root: &Path, dir: &Path, out: &mut Vec<String>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        if out.len() > 500 {
            return;
        }
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        if name == "target" || name.starts_with('.') {
            continue;
        }
        if path.is_dir() {
            walk(root, &path, out);
        } else if let Ok(rel) = path.strip_prefix(root) {
            out.push(rel.to_string_lossy().replace('\\', "/"));
        }
    }
}

fn arg_text(v: Option<&Json>) -> Option<String> {
    match v? {
        Json::String(s) => Some(s.clone()),
        Json::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

pub fn resolve_scene(p: &Project, v: Option<&Json>) -> Result<Id, String> {
    let Some(text) = arg_text(v) else {
        return p.start_scene_id().ok_or_else(|| "В проекте нет сцен".to_string());
    };
    if let Ok(n) = text.parse::<u64>() {
        if p.scene(Id(n)).is_some() {
            return Ok(Id(n));
        }
    }
    let lower = text.to_lowercase();
    p.scenes
        .iter()
        .find(|s| s.name.to_lowercase() == lower)
        .map(|s| s.id)
        .ok_or_else(|| format!("Сцена «{text}» не найдена"))
}

pub fn resolve_type(p: &Project, v: Option<&Json>) -> Result<Id, String> {
    let text = arg_text(v).ok_or("Не указан тип объекта")?;
    if let Ok(n) = text.parse::<u64>() {
        if p.object_type(Id(n)).is_some() {
            return Ok(Id(n));
        }
    }
    p.type_by_name(&text)
        .map(|t| t.id)
        .ok_or_else(|| format!("Тип «{text}» не найден"))
}

fn json_to_value(v: &Json) -> Value {
    match v {
        Json::Bool(b) => Value::Bool(*b),
        Json::Number(n) => Value::Number(n.as_f64().unwrap_or(0.0)),
        Json::String(s) => Value::Text(s.clone()),
        other => Value::Text(other.to_string()),
    }
}

fn create_object_type(backend: &mut dyn Backend, args: &Json) -> Result<String, String> {
    let name = str_arg(args, "name")?.to_string();
    let color = args
        .get("color")
        .and_then(Json::as_str)
        .and_then(Color::from_hex)
        .unwrap_or(Color::rgb(140, 160, 200));
    let shape = args.get("shape").and_then(Json::as_str).unwrap_or("rect");
    let visual = match shape {
        "ellipse" => Visual::Ellipse { color },
        "sprite" => Visual::Sprite {
            path: args
                .get("sprite_path")
                .and_then(Json::as_str)
                .unwrap_or("")
                .to_string(),
            tint: Color::WHITE,
        },
        "text" => Visual::Text {
            text: args.get("text").and_then(Json::as_str).unwrap_or(&name).to_string(),
            size: 24.0,
            color,
        },
        _ => Visual::Rect { color },
    };
    let w = args.get("width").and_then(Json::as_f64).unwrap_or(64.0) as f32;
    let h = args.get("height").and_then(Json::as_f64).unwrap_or(64.0) as f32;
    let id = backend
        .apply(Edit::CreateObjectType {
            name,
            visual: Some(visual),
            size: Some(Vec2::new(w, h)),
        })?
        .ok_or("Тип не создался")?;

    let mut notes = Vec::new();
    if let Some(list) = args.get("behaviors").and_then(Json::as_array) {
        for key in list.iter().filter_map(Json::as_str) {
            match Behavior::from_key(key) {
                Some(b) => {
                    backend.apply(Edit::AddBehavior { object: id, behavior: b })?;
                }
                None => notes.push(format!("поведения «{key}» нет, пропустил")),
            }
        }
    }
    if let Some(vars) = args.get("variables").and_then(Json::as_object) {
        for (k, v) in vars {
            backend.apply(Edit::SetVariable {
                object: id,
                name: k.clone(),
                default: json_to_value(v),
            })?;
        }
    }
    if let Some(raw) = args.get("animations") {
        let animations: Vec<Animation> = serde_json::from_value(raw.clone())
            .map_err(|e| format!("Не понял список animations: {e}"))?;
        if !animations.is_empty() {
            if shape != "sprite" {
                notes.push("анимации бывают только у спрайтов, пропустил".to_string());
            } else {
                backend.apply(Edit::SetAnimations { object: id, animations })?;
            }
        }
    }
    let p = backend.project()?;
    let mut text = format!("Создан тип «{}» с id {id}", p.type_name(id));
    if !notes.is_empty() {
        text.push_str(&format!(" ({})", notes.join("; ")));
    }
    Ok(text)
}

fn describe_events(p: &Project, list: &[Event], depth: usize) -> String {
    let name = |id: Id| p.type_name(id);
    let scene = |id: Id| p.scene_name(id);
    let mut out = String::new();
    let pad = "  ".repeat(depth + 1);
    for ev in list {
        let conds: Vec<String> = ev.conditions.iter().map(|c| c.describe(&name)).collect();
        let acts: Vec<String> = ev.actions.iter().map(|a| a.describe(&name, &scene)).collect();
        let off = if ev.enabled { "" } else { " [выключено]" };
        if let Some(c) = &ev.comment {
            out.push_str(&format!("{pad}// {c}\n"));
        }
        out.push_str(&format!(
            "{pad}[{}]{off} если {} то {}\n",
            ev.id,
            if conds.is_empty() { "всегда".into() } else { conds.join(" и ") },
            if acts.is_empty() { "ничего".into() } else { acts.join("; ") },
        ));
        out.push_str(&describe_events(p, &ev.children, depth + 1));
    }
    out
}

fn overview(p: &Project) -> Result<String, String> {
    let mut out = format!(
        "Проект «{}», окно игры {}×{}\n\nТипы объектов:\n",
        p.name, p.settings.window[0], p.settings.window[1]
    );
    if p.object_types.is_empty() {
        out.push_str("  пока нет\n");
    }
    for t in &p.object_types {
        let behaviors: Vec<&str> = t.behaviors.iter().map(|b| b.key()).collect();
        let anims: Vec<String> = t
            .animations
            .iter()
            .map(|a| format!("{} ({} кадр., {} к/с{})", a.name, a.frames.len(), a.fps, if a.looping { "" } else { ", один раз" }))
            .collect();
        let vars: Vec<String> = t
            .variables
            .iter()
            .map(|v| format!("{}={}", v.name, v.default))
            .collect();
        out.push_str(&format!(
            "  [{}] {} — {}, {}×{}, поведения: [{}], переменные: [{}]{}\n",
            t.id,
            t.name,
            t.visual.kind_title(),
            t.size.x,
            t.size.y,
            behaviors.join(", "),
            vars.join(", "),
            if anims.is_empty() { String::new() } else { format!(", анимации: [{}]", anims.join(", ")) }
        ));
    }
    out.push_str("\nСцены:\n");
    for s in &p.scenes {
        let start = if p.start_scene_id() == Some(s.id) { " (стартовая)" } else { "" };
        out.push_str(&format!(
            "  [{}] {}{start}: {}×{}, экземпляров {}, событий {}, скрипты: [{}]\n",
            s.id,
            s.name,
            s.size.x,
            s.size.y,
            s.instances.len(),
            s.events.count(),
            s.scripts.join(", ")
        ));
        out.push_str(&describe_events(p, &s.events.events, 1));
    }
    Ok(out)
}

fn reference() -> String {
    let t = Id(1);
    let s = Id(2);
    let edits = vec![
        Edit::CreateObjectType {
            name: "Враг".into(),
            visual: Some(Visual::Rect { color: Color::rgb(230, 80, 80) }),
            size: Some(Vec2::new(48.0, 48.0)),
        },
        Edit::UpdateObjectType { id: t, name: None, visual: Some(Visual::Ellipse { color: Color::rgb(80, 200, 120) }), size: None },
        Edit::AddBehavior { object: t, behavior: Behavior::Bullet { speed: 300.0 } },
        Edit::SetVariable { object: t, name: "здоровье".into(), default: Value::Number(3.0) },
        Edit::SetWindowSize { width: 1280, height: 720 },
        Edit::SetAnimations {
            object: t,
            animations: vec![
                Animation { name: "Стоит".into(), frames: vec!["assets/hero_idle.png".into()], fps: 4.0, looping: true },
                Animation {
                    name: "Бег".into(),
                    frames: vec!["assets/hero_run1.png".into(), "assets/hero_run2.png".into(), "assets/hero_run3.png".into()],
                    fps: 10.0,
                    looping: true,
                },
            ],
        },
        Edit::PlaceInstance { scene: s, object: t, x: 400.0, y: 300.0, layer: None },
        Edit::SetTransform { scene: s, instance: Id(10), x: Some(500.0), y: None, angle: Some(45.0), scale_x: None, scale_y: None },
        Edit::DeleteInstance { scene: s, instance: Id(10) },
        Edit::AddEvent {
            scene: s,
            parent: None,
            conditions: vec![Condition::KeyPressed { key: Key::Space }],
            actions: vec![Action::SpawnAt { object: Id(3), at: t }],
            comment: Some("Стрельба".into()),
        },
        Edit::DeleteEvent { scene: s, event: Id(20) },
        Edit::MoveEvent { scene: s, event: Id(20), to_index: 0 },
        Edit::CreateScene { name: "Уровень 2".into() },
        Edit::AttachScript { scene: s, name: "example".into() },
    ];
    let mut out = String::from(
        "Правки для apply_edits. Поле op задаёт вид правки, необязательные поля можно опускать.\n\
         Есть и другие: delete_object_type, update_behavior, remove_behavior, rename_variable, remove_variable,\n\
         update_scene, delete_scene, set_start_scene, set_instance_var, duplicate_instance, replace_event, detach_script.\n\n",
    );
    for e in &edits {
        out.push_str(&compact(e));
        out.push('\n');
    }
    out.push_str("\nУсловия (поле kind):\n");
    for c in Condition::templates(t) {
        out.push_str(&compact(&c));
        out.push('\n');
    }
    out.push_str("\nДействия (поле kind):\n");
    for a in Action::templates(t, s) {
        out.push_str(&compact(&a));
        out.push('\n');
    }
    out.push_str("\nПоведения:\n");
    for b in Behavior::catalog() {
        out.push_str(&compact(&b));
        out.push('\n');
    }
    let keys: Vec<String> = Key::ALL.iter().map(|k| format!("{k:?}")).collect();
    let ops: Vec<String> = CompareOp::ALL
        .iter()
        .map(|o| serde_json::to_string(o).unwrap_or_default())
        .collect();
    out.push_str(&format!(
        "\nКлавиши: {}\nСравнения: {}\nЦвет пишется массивом [r, g, b, a].\n\
         Окно игры (set_window_size) это ещё и область камеры: если сцена больше, камера ездит по ней,\n\
         за объектом с поведением scroll_to или по действию scroll_to.\n\
         Анимации есть только у спрайтов. set_animations заменяет весь список, первая анимация основная.\n\
         «Включить анимацию» не перезапускает уже играющую, её можно ставить в каждый кадр.\n\
         Условия в одном событии соединяются через И. Подсобытия (children) видят экземпляры,\n\
         отобранные родителем: «Игрок касается Монеты» и затем «Удалить Монету» удалит только ту монету.\n",
        keys.join(", "),
        ops.join(", ")
    ));
    out
}

fn compact<T: serde::Serialize>(v: &T) -> String {
    serde_json::to_string(v).unwrap_or_default()
}
