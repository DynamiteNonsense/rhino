//! Правая панель. Показывает только то, что относится к выделенному:
//! экземпляр, тип объекта или, если ничего не выбрано, саму сцену.

use egui::{DragValue, RichText};
use rhino_core::{Animation, Behavior, Edit, Id, Value, Vec2, Visual};
use rhino_egui::{color32, from_color32};

use crate::app::{EditorApp, Selection};
use crate::{scaffold, theme};

pub fn show(app: &mut EditorApp, ui: &mut egui::Ui) {
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        match app.selection {
            Selection::Instance(id) => instance(app, ui, id),
            Selection::ObjectType(id) => object_type(app, ui, id),
            Selection::None => scene(app, ui),
        }
    });
}

/// Текстовое поле, которое применяет значение, только когда из него ушли:
/// по Enter или кликом в другое место. Пока человек печатает, черновик
/// хранится в памяти egui. Так переименование не спотыкается о пустую
/// строку посередине набора и не плодит лишних шагов отмены.
pub fn commit_text(ui: &mut egui::Ui, salt: impl std::hash::Hash, current: &str, width: f32) -> Option<String> {
    let id = ui.make_persistent_id(salt);
    let draft_id = id.with("draft");
    let mut draft: String = ui
        .data_mut(|d| d.get_temp::<String>(draft_id))
        .unwrap_or_else(|| current.to_string());
    let r = ui.add(egui::TextEdit::singleline(&mut draft).id(id).desired_width(width));
    if r.lost_focus() {
        ui.data_mut(|d| d.remove::<String>(draft_id));
        let text = draft.trim().to_string();
        return (!text.is_empty() && text != current).then_some(text);
    }
    if r.has_focus() {
        ui.data_mut(|d| d.insert_temp(draft_id, draft));
    }
    None
}

/// Поле значения переменной. Тип можно сменить кликом по подписи.
pub fn value_editor(ui: &mut egui::Ui, value: &mut Value) -> bool {
    let mut changed = false;
    let kind = value.kind_name();
    if ui
        .add(egui::Button::new(theme::muted(kind).size(11.0)).frame(false))
        .on_hover_text("Сменить тип значения")
        .clicked()
    {
        *value = match value {
            Value::Number(_) => Value::Text(String::new()),
            Value::Text(_) => Value::Bool(false),
            Value::Bool(_) => Value::Number(0.0),
        };
        changed = true;
    }
    changed |= match value {
        Value::Number(n) => ui.add(DragValue::new(n).speed(0.1)).changed(),
        Value::Text(s) => ui.add(egui::TextEdit::singleline(s).desired_width(120.0)).changed(),
        Value::Bool(b) => ui.checkbox(b, "").changed(),
    };
    changed
}

fn instance(app: &mut EditorApp, ui: &mut egui::Ui, id: Id) {
    let scene_id = app.scene;
    let Some(inst) = app.project.scene(scene_id).and_then(|s| s.instance(id)).cloned() else {
        return;
    };
    let ty = app.project.object_type(inst.type_id).cloned();
    let type_name = ty.as_ref().map(|t| t.name.clone()).unwrap_or_default();

    ui.horizontal(|ui| {
        ui.label(RichText::new(&type_name).heading());
        ui.label(theme::muted(format!("#{id}")).size(12.0));
    });
    if ui.link("настройки типа →").clicked() {
        app.selection = Selection::ObjectType(inst.type_id);
    }

    theme::section(ui, "Положение");
    let t = inst.transform;
    let mut x = t.position.x;
    let mut y = t.position.y;
    let mut angle = t.angle().to_degrees();
    let mut sx = t.scale.x;
    let mut sy = t.scale.y;
    let key = format!("inspector:{id}");
    egui::Grid::new("inst-grid").num_columns(2).spacing([12.0, 8.0]).show(ui, |ui| {
        ui.label(theme::muted("X, Y"));
        ui.horizontal(|ui| {
            let a = ui.add(DragValue::new(&mut x).speed(1.0)).changed();
            let b = ui.add(DragValue::new(&mut y).speed(1.0)).changed();
            if a || b {
                app.queue_merge(Edit::SetTransform { scene: scene_id, instance: id, x: Some(x), y: Some(y), angle: None, scale_x: None, scale_y: None }, key.clone());
            }
        });
        ui.end_row();

        ui.label(theme::muted("Угол"));
        if ui.add(DragValue::new(&mut angle).speed(1.0).suffix("°")).changed() {
            app.queue_merge(Edit::SetTransform { scene: scene_id, instance: id, x: None, y: None, angle: Some(angle), scale_x: None, scale_y: None }, key.clone());
        }
        ui.end_row();

        ui.label(theme::muted("Масштаб"));
        ui.horizontal(|ui| {
            let a = ui.add(DragValue::new(&mut sx).speed(0.01)).changed();
            let b = ui.add(DragValue::new(&mut sy).speed(0.01)).changed();
            if a || b {
                app.queue_merge(Edit::SetTransform { scene: scene_id, instance: id, x: None, y: None, angle: None, scale_x: Some(sx), scale_y: Some(sy) }, key.clone());
            }
        });
        ui.end_row();
    });

    if let Some(ty) = &ty {
        if !ty.variables.is_empty() {
            theme::section(ui, "Переменные этого экземпляра");
            for var in &ty.variables {
                let overridden = inst.variables.get(&var.name).cloned();
                let mut v = overridden.clone().unwrap_or_else(|| var.default.clone());
                ui.horizontal(|ui| {
                    ui.label(var.name.as_str());
                    if value_editor(ui, &mut v) {
                        app.queue_merge(
                            Edit::SetInstanceVar { scene: scene_id, instance: id, name: var.name.clone(), value: Some(v.clone()) },
                            format!("{key}:var:{}", var.name),
                        );
                    }
                    if overridden.is_some()
                        && ui.small_button("↺").on_hover_text("Вернуть значение типа").clicked()
                    {
                        app.queue(Edit::SetInstanceVar { scene: scene_id, instance: id, name: var.name.clone(), value: None });
                    }
                });
            }
        }
    }

    ui.add_space(16.0);
    ui.horizontal(|ui| {
        if ui.button("Дублировать").clicked() {
            if let Ok(Some(new_id)) = app.apply_now(Edit::DuplicateInstance { scene: scene_id, instance: id }, None) {
                app.selection = Selection::Instance(new_id);
            }
        }
        if ui.button(RichText::new("Удалить").color(theme::BAD)).clicked() {
            app.queue(Edit::DeleteInstance { scene: scene_id, instance: id });
        }
    });
}

fn object_type(app: &mut EditorApp, ui: &mut egui::Ui, id: Id) {
    let Some(t) = app.project.object_type(id).cloned() else { return };
    let key = format!("type:{id}");

    let mut name = t.name.clone();
    let resp = ui.add(
        egui::TextEdit::singleline(&mut name)
            .font(egui::TextStyle::Heading)
            .frame(false)
            .desired_width(f32::INFINITY),
    );
    if resp.changed() && !name.trim().is_empty() {
        app.queue_merge(Edit::UpdateObjectType { id, name: Some(name), visual: None, size: None }, format!("{key}:name"));
    }
    ui.label(theme::muted("Тип объекта. Изменения касаются всех его экземпляров.").size(12.0));

    // ---------- Вид ----------
    theme::section(ui, "Вид");
    let mut visual = t.visual.clone();
    let mut visual_changed = false;
    ui.horizontal(|ui| {
        egui::ComboBox::from_id_salt(("visual-kind", id))
            .selected_text(visual.kind_title())
            .show_ui(ui, |ui| {
                let color = visual.color();
                let options = [
                    Visual::Rect { color },
                    Visual::Ellipse { color },
                    Visual::Sprite { path: "assets/sprite.png".into(), tint: color },
                    Visual::Text { text: t.name.clone(), size: 28.0, color },
                ];
                for opt in options {
                    let same = std::mem::discriminant(&opt) == std::mem::discriminant(&visual);
                    if ui.selectable_label(same, opt.kind_title()).clicked() && !same {
                        visual = opt;
                        visual_changed = true;
                    }
                }
            });
        let mut c = color32(visual.color());
        if egui::color_picker::color_edit_button_srgba(ui, &mut c, egui::color_picker::Alpha::OnlyBlend).changed() {
            visual.set_color(from_color32(c));
            visual_changed = true;
        }
    });
    match &mut visual {
        Visual::Sprite { path, .. } => {
            ui.horizontal(|ui| {
                ui.label(theme::muted("Файл"));
                visual_changed |= ui.text_edit_singleline(path).changed();
                if ui.small_button("…").on_hover_text("Выбрать картинку").clicked() {
                    if let Some(root) = app.root() {
                        if let Some(file) = rfd::FileDialog::new()
                            .add_filter("Картинки", &["png", "jpg", "jpeg"])
                            .set_directory(&root)
                            .pick_file()
                        {
                            let rel = file.strip_prefix(&root).map(|p| p.to_path_buf()).unwrap_or(file);
                            *path = rel.to_string_lossy().replace('\\', "/");
                            visual_changed = true;
                            app.textures.clear();
                        }
                    } else {
                        app.notify("Сначала сохраните проект в папку");
                    }
                }
            });
        }
        Visual::Text { text, size, .. } => {
            visual_changed |= ui.text_edit_multiline(text).changed();
            ui.horizontal(|ui| {
                ui.label(theme::muted("Кегль"));
                visual_changed |= ui.add(DragValue::new(size).range(4.0..=400.0)).changed();
            });
        }
        _ => {}
    }
    if visual_changed {
        app.queue_merge(Edit::UpdateObjectType { id, name: None, visual: Some(visual), size: None }, format!("{key}:visual"));
    }

    let mut size = t.size;
    ui.horizontal(|ui| {
        ui.label(theme::muted("Размер"));
        let a = ui.add(DragValue::new(&mut size.x).range(1.0..=8192.0)).changed();
        let b = ui.add(DragValue::new(&mut size.y).range(1.0..=8192.0)).changed();
        if a || b {
            app.queue_merge(Edit::UpdateObjectType { id, name: None, visual: None, size: Some(size) }, format!("{key}:size"));
        }
    });

    if matches!(t.visual, Visual::Sprite { .. }) {
        animations(app, ui, id, &t.animations, &key);
    }

    // ---------- Поведения ----------
    theme::section(ui, "Поведения");
    for (index, b) in t.behaviors.iter().enumerate() {
        theme::card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(RichText::new(b.title()).strong());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.add(egui::Button::new(theme::muted("×")).frame(false)).on_hover_text("Убрать поведение").clicked() {
                        app.queue(Edit::RemoveBehavior { object: id, index });
                    }
                });
            });
            let mut edited = b.clone();
            if behavior_params(ui, &mut edited) {
                app.queue_merge(Edit::UpdateBehavior { object: id, index, behavior: edited }, format!("{key}:beh:{index}"));
            }
        });
        ui.add_space(4.0);
    }
    ui.menu_button("+ Поведение", |ui| {
        ui.set_min_width(200.0);
        for b in Behavior::catalog() {
            let has = t.behaviors.iter().any(|x| x.same_kind(&b));
            if ui.add_enabled(!has, egui::Button::new(b.title())).clicked() {
                app.queue(Edit::AddBehavior { object: id, behavior: b });
                ui.close_menu();
            }
        }
    });

    // ---------- Переменные ----------
    theme::section(ui, "Переменные");
    for var in &t.variables {
        ui.horizontal(|ui| {
            if let Some(vname) = commit_text(ui, ("var-name", id, var.name.as_str()), &var.name, 90.0) {
                app.queue(Edit::RenameVariable { object: id, from: var.name.clone(), to: vname });
            }
            let mut v = var.default.clone();
            if value_editor(ui, &mut v) {
                app.queue_merge(Edit::SetVariable { object: id, name: var.name.clone(), default: v }, format!("{key}:var:{}", var.name));
            }
            if ui.add(egui::Button::new(theme::muted("×")).frame(false)).clicked() {
                app.queue(Edit::RemoveVariable { object: id, name: var.name.clone() });
            }
        });
    }
    if ui.button("+ Переменная").clicked() {
        let mut n = t.variables.len() + 1;
        let mut name = format!("переменная{n}");
        while t.variable(&name).is_some() {
            n += 1;
            name = format!("переменная{n}");
        }
        app.queue(Edit::SetVariable { object: id, name, default: Value::Number(0.0) });
    }

    ui.add_space(20.0);
    if ui.button(RichText::new("Удалить тип").color(theme::BAD)).clicked() {
        app.queue(Edit::DeleteObjectType { id });
    }
}

/// Выбор картинок в папке проекта. Пути возвращаются относительными
/// и отсортированными по имени, чтобы кадры «run_01, run_02…» встали по порядку.
fn pick_images(app: &mut EditorApp, many: bool) -> Vec<String> {
    let Some(root) = app.root() else {
        app.notify("Сначала сохраните проект в папку");
        return Vec::new();
    };
    let dialog = rfd::FileDialog::new()
        .add_filter("Картинки", &["png", "jpg", "jpeg"])
        .set_directory(&root);
    let mut files = if many {
        dialog.pick_files().unwrap_or_default()
    } else {
        dialog.pick_file().into_iter().collect()
    };
    files.sort();
    app.textures.clear();
    files
        .into_iter()
        .map(|f| {
            let rel = f.strip_prefix(&root).map(|p| p.to_path_buf()).unwrap_or(f);
            rel.to_string_lossy().replace('\\', "/")
        })
        .collect()
}

/// Маленькое живое превью анимации прямо в карточке.
fn animation_preview(app: &mut EditorApp, ui: &mut egui::Ui, anim: &Animation) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(44.0, 44.0), egui::Sense::hover());
    ui.painter().rect_filled(rect, 6.0, theme::BG);
    if anim.frames.is_empty() {
        ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, "нет\nкадров", egui::FontId::proportional(9.0), theme::MUTED);
        return;
    }
    let time = ui.input(|i| i.time);
    let count = anim.frames.len();
    let step = (time * anim.fps.max(0.1) as f64) as usize;
    // Неповторяющуюся анимацию в превью всё равно крутим, но с паузой на
    // последнем кадре, чтобы было видно, чем она заканчивается.
    let index = if anim.looping { step % count } else { (step % (count + 4)).min(count - 1) };
    let ctx = ui.ctx().clone();
    if let Some(tex) = app.textures.get(&ctx, &anim.frames[index]) {
        let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
        ui.painter().image(tex, rect.shrink(3.0), uv, egui::Color32::WHITE);
    }
    if anim.frames.len() > 1 {
        ctx.request_repaint_after(std::time::Duration::from_millis(30));
    }
}

/// Раздел «Анимации» у спрайтов. Весь список уходит одной правкой:
/// так проще и отмене, и ИИ-агенту, который видит те же данные.
fn animations(app: &mut EditorApp, ui: &mut egui::Ui, id: Id, current: &[Animation], key: &str) {
    theme::section(ui, "Анимации");
    let mut list = current.to_vec();
    // Мелкие правки вроде скорости склеиваются в один шаг отмены,
    // а добавление и удаление идут отдельными шагами.
    let mut tweaked = false;
    let mut reshaped = false;
    let mut remove: Option<usize> = None;

    if list.is_empty() {
        ui.label(theme::muted("Сейчас у спрайта одна картинка. Добавьте анимацию, и он оживёт: бег, прыжок, взрыв.").size(12.0));
    }
    for (i, anim) in list.iter_mut().enumerate() {
        theme::card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                animation_preview(app, ui, anim);
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        if let Some(name) = commit_text(ui, ("anim-name", id, i), &anim.name, 110.0) {
                            anim.name = name;
                            reshaped = true;
                        }
                        if i == 0 {
                            ui.label(theme::muted("основная").size(11.0))
                                .on_hover_text("С неё объект начинает игру, её первый кадр виден в редакторе");
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.add(egui::Button::new(theme::muted("×")).frame(false)).on_hover_text("Удалить анимацию").clicked() {
                                remove = Some(i);
                            }
                        });
                    });
                    ui.horizontal(|ui| {
                        ui.label(theme::muted("Кадров/с"));
                        tweaked |= ui.add(DragValue::new(&mut anim.fps).range(0.5..=60.0).speed(0.2)).changed();
                        tweaked |= ui.checkbox(&mut anim.looping, "по кругу").changed();
                    });
                });
            });

            let mut drop_frame: Option<usize> = None;
            for (fi, frame) in anim.frames.iter_mut().enumerate() {
                ui.horizontal(|ui| {
                    ui.label(theme::muted(format!("{:>2}", fi + 1)).size(11.0).monospace());
                    tweaked |= ui.add(egui::TextEdit::singleline(frame).desired_width(170.0)).changed();
                    if ui.add(egui::Button::new(theme::muted("×")).frame(false)).on_hover_text("Убрать кадр").clicked() {
                        drop_frame = Some(fi);
                    }
                });
            }
            if let Some(fi) = drop_frame {
                anim.frames.remove(fi);
                reshaped = true;
            }
            if ui.small_button("+ кадры…").on_hover_text("Можно выбрать сразу несколько картинок").clicked() {
                let picked = pick_images(app, true);
                if !picked.is_empty() {
                    anim.frames.extend(picked);
                    reshaped = true;
                }
            }
        });
        ui.add_space(4.0);
    }
    if let Some(i) = remove {
        list.remove(i);
        reshaped = true;
    }
    if ui.button("+ Анимация").clicked() {
        let base = if list.is_empty() { "Стоит" } else { "Анимация" };
        let mut name = base.to_string();
        let mut n = 2;
        while list.iter().any(|a| a.name.to_lowercase() == name.to_lowercase()) {
            name = format!("{base} {n}");
            n += 1;
        }
        list.push(Animation::new(&name));
        reshaped = true;
    }

    if reshaped {
        app.queue(Edit::SetAnimations { object: id, animations: list });
    } else if tweaked {
        app.queue_merge(Edit::SetAnimations { object: id, animations: list }, format!("{key}:anims"));
    }
}

/// Параметры поведения. Возвращает true, если что-то поменяли.
fn behavior_params(ui: &mut egui::Ui, b: &mut Behavior) -> bool {
    let mut changed = false;
    let mut row = |ui: &mut egui::Ui, label: &str, v: &mut f32, speed: f64| {
        ui.horizontal(|ui| {
            ui.label(theme::muted(label));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                changed |= ui.add(DragValue::new(v).speed(speed)).changed();
            });
        });
    };
    match b {
        Behavior::Platform { max_speed, acceleration, jump_strength, gravity } => {
            row(ui, "Скорость", max_speed, 2.0);
            row(ui, "Разгон", acceleration, 10.0);
            row(ui, "Сила прыжка", jump_strength, 5.0);
            row(ui, "Гравитация", gravity, 10.0);
        }
        Behavior::EightDirection { max_speed } => row(ui, "Скорость", max_speed, 2.0),
        Behavior::Bullet { speed } => row(ui, "Скорость", speed, 2.0),
        Behavior::Rotate { speed } => row(ui, "Градусов в секунду", speed, 1.0),
        Behavior::Solid => {
            ui.label(theme::muted("Сквозь него не пройти.").size(12.0));
        }
        Behavior::BoundToScene => {
            ui.label(theme::muted("Не выходит за края сцены.").size(12.0));
        }
        Behavior::DestroyOutside => {
            ui.label(theme::muted("Удаляется, улетев за сцену.").size(12.0));
        }
        Behavior::ScrollTo { lag } => {
            row(ui, "Плавность, с", lag, 0.01);
            *lag = lag.clamp(0.0, 2.0);
            ui.label(theme::muted("Камера едет за объектом и не выходит за края сцены. 0 значит без задержки.").size(12.0));
        }
    }
    changed
}

fn scene(app: &mut EditorApp, ui: &mut egui::Ui) {
    let Some(s) = app.project.scene(app.scene).cloned() else { return };
    let scene_id = s.id;
    let key = format!("scene:{scene_id}");

    let mut name = s.name.clone();
    if ui
        .add(egui::TextEdit::singleline(&mut name).font(egui::TextStyle::Heading).frame(false).desired_width(f32::INFINITY))
        .changed()
    {
        app.queue_merge(Edit::UpdateScene { scene: scene_id, name: Some(name), size: None, background: None }, format!("{key}:name"));
    }
    let is_start = app.project.start_scene_id() == Some(scene_id);
    ui.horizontal(|ui| {
        ui.label(theme::muted(if is_start { "Сцена · стартовая" } else { "Сцена" }).size(12.0));
        if !is_start && ui.small_button("сделать стартовой").clicked() {
            app.queue(Edit::SetStartScene { scene: scene_id });
        }
    });

    theme::section(ui, "Поле");
    let mut size: Vec2 = s.size;
    ui.horizontal(|ui| {
        ui.label(theme::muted("Размер"));
        let a = ui.add(DragValue::new(&mut size.x).range(16.0..=100000.0)).changed();
        let b = ui.add(DragValue::new(&mut size.y).range(16.0..=100000.0)).changed();
        if a || b {
            app.queue_merge(Edit::UpdateScene { scene: scene_id, name: None, size: Some(size), background: None }, format!("{key}:size"));
        }
    });
    ui.horizontal(|ui| {
        ui.label(theme::muted("Фон"));
        let mut c = color32(s.background);
        if egui::color_picker::color_edit_button_srgba(ui, &mut c, egui::color_picker::Alpha::Opaque).changed() {
            app.queue_merge(Edit::UpdateScene { scene: scene_id, name: None, size: None, background: Some(from_color32(c)) }, format!("{key}:bg"));
        }
    });

    // Окно одно на весь проект, но живёт здесь: так его видно рядом с размером поля.
    let window = app.project.settings.window;
    let (mut w, mut h) = (window[0], window[1]);
    ui.horizontal(|ui| {
        ui.label(theme::muted("Окно игры")).on_hover_text(
            "Сколько сцены видно за раз. Если поле больше окна, камера ездит по нему, например за объектом с поведением «Камера следит».",
        );
        let a = ui.add(DragValue::new(&mut w).range(64..=8192)).changed();
        let b = ui.add(DragValue::new(&mut h).range(64..=8192)).changed();
        if a || b {
            app.queue_merge(Edit::SetWindowSize { width: w, height: h }, "window-size".to_string());
        }
    });

    theme::section(ui, "Rust-скрипты сцены");
    if s.scripts.is_empty() {
        ui.label(theme::muted("Не подключено ни одного.").size(12.0));
    }
    for name in &s.scripts {
        ui.horizontal(|ui| {
            ui.label(RichText::new(name).monospace());
            if ui.add(egui::Button::new(theme::muted("×")).frame(false)).clicked() {
                app.queue(Edit::DetachScript { scene: scene_id, name: name.clone() });
            }
        });
    }
    let available: Vec<String> = app
        .root()
        .map(|r| scaffold::script_names(&r))
        .unwrap_or_default()
        .into_iter()
        .filter(|n| !s.scripts.contains(n))
        .collect();
    if app.root().is_none() {
        ui.label(theme::muted("Скрипты появятся, когда проект будет сохранён в папку.").size(12.0));
    } else if !available.is_empty() {
        ui.menu_button("+ Подключить скрипт", |ui| {
            for n in available {
                if ui.button(n.as_str()).clicked() {
                    app.queue(Edit::AttachScript { scene: scene_id, name: n.clone() });
                    ui.close_menu();
                }
            }
        });
    }

    theme::section(ui, "Сводка");
    ui.label(theme::muted(format!(
        "Экземпляров: {}\nСобытий: {}\nТипов в проекте: {}",
        s.instances.len(),
        s.events.count(),
        app.project.object_types.len()
    )));

    ui.add_space(16.0);
    ui.label(theme::muted("Подсказка: Ctrl K открывает палитру команд, двойной клик по объекту на сцене ведёт к его типу.").size(12.0));
}
