//! Лист событий. Слева палитра блоков, справа события.
//!
//! Блок можно перетащить в событие или просто кликнуть: тогда он добавится
//! в последнее событие, с которым вы работали, или создаст новое.
//! Клик по блоку внутри события раскрывает его настройки прямо на месте,
//! без всплывающих окон.

use egui::{Color32, RichText, Sense};
use rhino_core::{Action, CompareOp, Condition, Edit, Event, Id, Key, Project, Scene};

use crate::app::EditorApp;
use crate::inspector::value_editor;
use crate::theme;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BlockRef {
    Cond(usize),
    Act(usize),
}

#[derive(Default)]
pub struct EventsState {
    pub editing: Option<(Id, BlockRef)>,
    pub focused: Option<Id>,
    pub filter: String,
}

/// Что тащим по листу.
#[derive(Clone, Debug)]
pub enum BlockDrag {
    NewCondition(Condition),
    NewAction(Action),
    MoveEvent(Id),
}

#[derive(Default)]
struct Out {
    edits: Vec<(Edit, Option<String>)>,
}

impl Out {
    fn push(&mut self, e: Edit) {
        self.edits.push((e, None));
    }
}

pub fn show(app: &mut EditorApp, ui: &mut egui::Ui) {
    let scene_id = app.scene;
    let mut out = Out::default();
    {
        let project = &app.project;
        let state = &mut app.events;
        let Some(scene) = project.scene(scene_id) else { return };
        let first_type = project.object_types.first().map(|t| t.id).unwrap_or_default();

        ui.horizontal_top(|ui| {
            let h = ui.available_height();
            ui.allocate_ui_with_layout(
                egui::vec2(220.0, h),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    ui.set_width(220.0);
                    palette(ui, scene, state, first_type, &mut out);
                },
            );
            ui.add_space(8.0);
            ui.vertical(|ui| sheet(ui, project, scene, state, &mut out));
        });
    }
    for (edit, key) in out.edits {
        match key {
            Some(k) => app.queue_merge(edit, k),
            None => app.queue(edit),
        }
    }
}

// ---------- Палитра ----------

fn palette(ui: &mut egui::Ui, scene: &Scene, st: &mut EventsState, first: Id, out: &mut Out) {
    ui.add(egui::TextEdit::singleline(&mut st.filter).hint_text("Найти блок…").desired_width(f32::INFINITY));
    let filter = st.filter.to_lowercase();
    let fits = |title: &str| filter.is_empty() || title.to_lowercase().contains(&filter);

    egui::ScrollArea::vertical()
        .id_salt("event-blocks")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            theme::section(ui, "Условия");
            for c in Condition::templates(first) {
                if !fits(c.title()) {
                    continue;
                }
                if palette_chip(ui, c.title(), theme::COND, BlockDrag::NewCondition(c.clone())) {
                    quick_add(scene, st, out, Some(c), None);
                }
            }
            theme::section(ui, "Действия");
            for a in Action::templates(first, scene.id) {
                if !fits(a.title()) {
                    continue;
                }
                if palette_chip(ui, a.title(), theme::ACT, BlockDrag::NewAction(a.clone())) {
                    quick_add(scene, st, out, None, Some(a));
                }
            }
        });
}

/// Перетаскиваемый блок палитры. Возвращает true при клике.
fn palette_chip(ui: &mut egui::Ui, title: &str, fill: Color32, payload: BlockDrag) -> bool {
    let id = egui::Id::new(("block", title));
    let drag = ui.dnd_drag_source(id, payload, |ui| {
        let frame = egui::Frame::none()
            .fill(fill)
            .rounding(8.0)
            .inner_margin(egui::Margin::symmetric(10.0, 5.0))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(title);
            });
        ui.interact(frame.response.rect, id.with("click"), Sense::click())
    });
    ui.add_space(2.0);
    drag.inner.clicked()
}

fn quick_add(scene: &Scene, st: &mut EventsState, out: &mut Out, c: Option<Condition>, a: Option<Action>) {
    if let Some(ev) = st.focused.and_then(|id| scene.events.find(id)) {
        let mut ev = ev.clone();
        ev.conditions.extend(c);
        ev.actions.extend(a);
        out.push(Edit::ReplaceEvent { scene: scene.id, event: ev });
    } else {
        out.push(Edit::AddEvent {
            scene: scene.id,
            parent: None,
            conditions: c.into_iter().collect(),
            actions: a.into_iter().collect(),
            comment: None,
        });
    }
}

// ---------- Сам лист ----------

fn sheet(ui: &mut egui::Ui, p: &Project, scene: &Scene, st: &mut EventsState, out: &mut Out) {
    egui::ScrollArea::vertical()
        .id_salt("event-sheet")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            if scene.events.events.is_empty() {
                ui.add_space(8.0);
                ui.label(theme::muted(
                    "Событие читается так: если выполнены условия слева, сделать действия справа.\n\
                     Перетащите блок из палитры сюда или просто кликните по нему.",
                ));
                ui.add_space(8.0);
            }
            for (i, ev) in scene.events.events.iter().enumerate() {
                event_card(ui, p, scene.id, ev, 0, Some(i), st, out);
            }
            new_event_zone(ui, scene.id, out);
            ui.add_space(24.0);
        });
}

fn zone_frame(fill: Color32, focused: bool) -> egui::Frame {
    egui::Frame::none()
        .fill(fill)
        .rounding(8.0)
        .inner_margin(egui::Margin::same(6.0))
        .stroke(if focused {
            egui::Stroke::new(1.0_f32, theme::ACCENT.linear_multiply(0.6))
        } else {
            egui::Stroke::NONE
        })
}

#[allow(clippy::too_many_arguments)]
fn event_card(
    ui: &mut egui::Ui,
    p: &Project,
    scene: Id,
    ev: &Event,
    depth: usize,
    top: Option<usize>,
    st: &mut EventsState,
    out: &mut Out,
) {
    let names = |id: Id| p.type_name(id);
    let scenes = |id: Id| p.scene_name(id);
    let mut edited = ev.clone();
    let mut changed = false;
    // Структурные изменения (добавили блок, удалили) отменяются отдельным шагом,
    // а правка чисел в полях склеивается в один.
    let mut structural = false;
    let mut delete = false;
    let focused = st.focused == Some(ev.id);
    let indent = depth as f32 * 26.0;

    ui.push_id(ev.id, |ui| {
        if let Some(comment) = edited.comment.as_mut() {
            ui.horizontal(|ui| {
                ui.add_space(indent + 26.0);
                changed |= ui
                    .add(
                        egui::TextEdit::singleline(comment)
                            .frame(false)
                            .text_color(theme::MUTED)
                            .hint_text("комментарий")
                            .desired_width(f32::INFINITY),
                    )
                    .changed();
            });
        }

        ui.horizontal_top(|ui| {
            ui.add_space(indent);
            if top.is_some() {
                ui.dnd_drag_source(egui::Id::new(("move-event", ev.id)), BlockDrag::MoveEvent(ev.id), |ui| {
                    ui.label(RichText::new("⠿").color(theme::MUTED).size(16.0));
                })
                .response
                .on_hover_text("Потяните на другое событие, чтобы переставить");
            } else {
                ui.label(RichText::new("↳").color(theme::MUTED));
            }

            let avail = ui.available_width() - 40.0;
            let cond_w = (avail * 0.4).max(170.0);
            let act_w = (avail - cond_w - 10.0).max(170.0);
            // Флаг копируем заранее: иначе замыкание держит ссылку на `edited`,
            // и его нельзя будет менять при сбросе блока в зону.
            let enabled = edited.enabled;
            let dim = move |c: Color32| if enabled { c } else { c.linear_multiply(0.45) };

            // Условия
            let (_, dropped) = ui.dnd_drop_zone::<BlockDrag, ()>(zone_frame(dim(theme::COND), focused), |ui| {
                ui.set_width(cond_w);
                if edited.conditions.is_empty() {
                    ui.label(theme::muted("всегда").italics());
                }
                let mut remove = None;
                for i in 0..edited.conditions.len() {
                    let me = (ev.id, BlockRef::Cond(i));
                    let open = st.editing == Some(me);
                    let text = edited.conditions[i].describe(&names);
                    if ui.add(egui::SelectableLabel::new(open, text)).clicked() {
                        st.editing = if open { None } else { Some(me) };
                        st.focused = Some(ev.id);
                    }
                    if open {
                        block_editor_frame().show(ui, |ui| {
                            ui.push_id(("cond", i), |ui| {
                                changed |= condition_editor(ui, &mut edited.conditions[i], p);
                            });
                            ui.horizontal(|ui| {
                                if ui.button("Готово").clicked() {
                                    st.editing = None;
                                }
                                if ui.button(RichText::new("Удалить").color(theme::BAD)).clicked() {
                                    remove = Some(i);
                                }
                            });
                        });
                    }
                }
                if let Some(i) = remove {
                    edited.conditions.remove(i);
                    st.editing = None;
                    changed = true;
                    structural = true;
                }
            });
            if let Some(d) = dropped {
                handle_drop(&d, ev.id, scene, top, &mut edited, out, &mut changed, &mut structural);
                st.focused = Some(ev.id);
            }

            // Действия
            let (_, dropped) = ui.dnd_drop_zone::<BlockDrag, ()>(zone_frame(dim(theme::ACT), focused), |ui| {
                ui.set_width(act_w);
                if edited.actions.is_empty() {
                    ui.label(theme::muted("перетащите действие").italics());
                }
                let mut remove = None;
                for i in 0..edited.actions.len() {
                    let me = (ev.id, BlockRef::Act(i));
                    let open = st.editing == Some(me);
                    let text = edited.actions[i].describe(&names, &scenes);
                    if ui.add(egui::SelectableLabel::new(open, text)).clicked() {
                        st.editing = if open { None } else { Some(me) };
                        st.focused = Some(ev.id);
                    }
                    if open {
                        block_editor_frame().show(ui, |ui| {
                            ui.push_id(("act", i), |ui| {
                                changed |= action_editor(ui, &mut edited.actions[i], p);
                            });
                            ui.horizontal(|ui| {
                                if ui.button("Готово").clicked() {
                                    st.editing = None;
                                }
                                if ui.button(RichText::new("Удалить").color(theme::BAD)).clicked() {
                                    remove = Some(i);
                                }
                            });
                        });
                    }
                }
                if let Some(i) = remove {
                    edited.actions.remove(i);
                    st.editing = None;
                    changed = true;
                    structural = true;
                }
            });
            if let Some(d) = dropped {
                handle_drop(&d, ev.id, scene, top, &mut edited, out, &mut changed, &mut structural);
                st.focused = Some(ev.id);
            }

            ui.menu_button(RichText::new("⋯").color(theme::MUTED), |ui| {
                ui.set_min_width(200.0);
                if ui.button("Добавить подсобытие").clicked() {
                    edited.children.push(Event::new(Id::NONE));
                    changed = true;
                    structural = true;
                    ui.close_menu();
                }
                let comment_label = if edited.comment.is_some() { "Убрать комментарий" } else { "Добавить комментарий" };
                if ui.button(comment_label).clicked() {
                    edited.comment = if edited.comment.is_some() { None } else { Some(String::new()) };
                    changed = true;
                    structural = true;
                    ui.close_menu();
                }
                if ui.button(if edited.enabled { "Выключить" } else { "Включить" }).clicked() {
                    edited.enabled = !edited.enabled;
                    changed = true;
                    structural = true;
                    ui.close_menu();
                }
                if top.is_some() && ui.button("Дублировать").clicked() {
                    out.push(Edit::AddEvent {
                        scene,
                        parent: None,
                        conditions: edited.conditions.clone(),
                        actions: edited.actions.clone(),
                        comment: edited.comment.clone(),
                    });
                    ui.close_menu();
                }
                ui.separator();
                if ui.button(RichText::new("Удалить событие").color(theme::BAD)).clicked() {
                    delete = true;
                    ui.close_menu();
                }
            });
        });
        ui.add_space(6.0);
    });

    if delete {
        out.push(Edit::DeleteEvent { scene, event: ev.id });
        return;
    }
    if changed {
        let key = (!structural).then(|| format!("event:{}", ev.id));
        out.edits.push((Edit::ReplaceEvent { scene, event: edited }, key));
    }
    for child in &ev.children {
        event_card(ui, p, scene, child, depth + 1, None, st, out);
    }
}

#[allow(clippy::too_many_arguments)]
fn handle_drop(
    d: &BlockDrag,
    event_id: Id,
    scene: Id,
    top: Option<usize>,
    edited: &mut Event,
    out: &mut Out,
    changed: &mut bool,
    structural: &mut bool,
) {
    match d {
        BlockDrag::NewCondition(c) => {
            edited.conditions.push(c.clone());
            *changed = true;
            *structural = true;
        }
        BlockDrag::NewAction(a) => {
            edited.actions.push(a.clone());
            *changed = true;
            *structural = true;
        }
        BlockDrag::MoveEvent(src) => {
            if let Some(index) = top {
                if *src != event_id {
                    out.push(Edit::MoveEvent { scene, event: *src, to_index: index });
                }
            }
        }
    }
}

fn new_event_zone(ui: &mut egui::Ui, scene: Id, out: &mut Out) {
    ui.add_space(4.0);
    let frame = egui::Frame::none()
        .stroke(egui::Stroke::new(1.0_f32, theme::LINE))
        .rounding(10.0)
        .inner_margin(egui::Margin::same(14.0));
    let (_, dropped) = ui.dnd_drop_zone::<BlockDrag, ()>(frame, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.label(theme::muted("Перетащите блок сюда, чтобы создать событие, или"));
            if ui.button("+ пустое событие").clicked() {
                out.push(Edit::AddEvent { scene, parent: None, conditions: vec![], actions: vec![], comment: None });
            }
        });
    });
    if let Some(d) = dropped {
        match &*d {
            BlockDrag::NewCondition(c) => out.push(Edit::AddEvent {
                scene,
                parent: None,
                conditions: vec![c.clone()],
                actions: vec![],
                comment: None,
            }),
            BlockDrag::NewAction(a) => out.push(Edit::AddEvent {
                scene,
                parent: None,
                conditions: vec![],
                actions: vec![a.clone()],
                comment: None,
            }),
            BlockDrag::MoveEvent(id) => out.push(Edit::MoveEvent { scene, event: *id, to_index: usize::MAX }),
        }
    }
}

fn block_editor_frame() -> egui::Frame {
    egui::Frame::none()
        .fill(theme::BG.linear_multiply(0.9))
        .rounding(8.0)
        .inner_margin(egui::Margin::same(10.0))
}

// ---------- Поля настроек блоков ----------

fn object_picker(ui: &mut egui::Ui, label: &str, salt: &str, p: &Project, v: &mut Id) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.label(theme::muted(label));
        egui::ComboBox::from_id_salt(salt)
            .selected_text(p.type_name(*v))
            .width(140.0)
            .show_ui(ui, |ui| {
                for t in &p.object_types {
                    changed |= ui.selectable_value(v, t.id, t.name.as_str()).changed();
                }
            });
    });
    changed
}

fn scene_picker(ui: &mut egui::Ui, p: &Project, v: &mut Id) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.label(theme::muted("Сцена"));
        egui::ComboBox::from_id_salt("scene")
            .selected_text(p.scene_name(*v))
            .show_ui(ui, |ui| {
                for s in &p.scenes {
                    changed |= ui.selectable_value(v, s.id, s.name.as_str()).changed();
                }
            });
    });
    changed
}

fn key_picker(ui: &mut egui::Ui, v: &mut Key) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.label(theme::muted("Клавиша"));
        egui::ComboBox::from_id_salt("key")
            .selected_text(v.label())
            .show_ui(ui, |ui| {
                for k in Key::ALL {
                    changed |= ui.selectable_value(v, k, k.label()).changed();
                }
            });
    });
    changed
}

fn op_picker(ui: &mut egui::Ui, v: &mut CompareOp) -> bool {
    let mut changed = false;
    egui::ComboBox::from_id_salt("op")
        .selected_text(v.symbol())
        .width(48.0)
        .show_ui(ui, |ui| {
            for o in CompareOp::ALL {
                changed |= ui.selectable_value(v, o, o.symbol()).changed();
            }
        });
    changed
}

fn num(ui: &mut egui::Ui, label: &str, v: &mut f32, speed: f64) -> bool {
    ui.horizontal(|ui| {
        ui.label(theme::muted(label));
        ui.add(egui::DragValue::new(v).speed(speed)).changed()
    })
    .inner
}

fn text(ui: &mut egui::Ui, label: &str, v: &mut String) -> bool {
    ui.horizontal(|ui| {
        ui.label(theme::muted(label));
        ui.add(egui::TextEdit::singleline(v).desired_width(160.0)).changed()
    })
    .inner
}

/// Имя переменной: можно вписать руками или выбрать из переменных типа.
fn var_field(ui: &mut egui::Ui, p: &Project, object: Id, v: &mut String) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.label(theme::muted("Переменная"));
        changed |= ui.add(egui::TextEdit::singleline(v).desired_width(110.0)).changed();
        if let Some(t) = p.object_type(object) {
            if !t.variables.is_empty() {
                ui.menu_button("▾", |ui| {
                    for var in &t.variables {
                        if ui.button(var.name.as_str()).clicked() {
                            *v = var.name.clone();
                            changed = true;
                            ui.close_menu();
                        }
                    }
                });
            }
        }
    });
    changed
}

/// Имя анимации: вписать руками или выбрать из анимаций типа.
fn anim_field(ui: &mut egui::Ui, p: &Project, object: Id, v: &mut String, allow_any: bool) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.label(theme::muted("Анимация"));
        let hint = if allow_any { "любая" } else { "имя" };
        changed |= ui.add(egui::TextEdit::singleline(v).hint_text(hint).desired_width(110.0)).changed();
        if let Some(t) = p.object_type(object) {
            if !t.animations.is_empty() {
                ui.menu_button("▾", |ui| {
                    if allow_any && ui.button(theme::muted("любая")).clicked() {
                        v.clear();
                        changed = true;
                        ui.close_menu();
                    }
                    for a in &t.animations {
                        if ui.button(a.name.as_str()).clicked() {
                            *v = a.name.clone();
                            changed = true;
                            ui.close_menu();
                        }
                    }
                });
            }
        }
    });
    if let Some(t) = p.object_type(object) {
        if t.animations.is_empty() {
            ui.label(theme::muted("У этого типа пока нет анимаций. Их добавляют в инспекторе спрайта.").size(12.0));
        } else if !v.trim().is_empty() && t.animation(v).is_none() {
            ui.label(egui::RichText::new("Такой анимации у типа нет").size(12.0).color(theme::WARN));
        }
    }
    changed
}

pub fn condition_editor(ui: &mut egui::Ui, c: &mut Condition, p: &Project) -> bool {
    let mut ch = false;
    match c {
        Condition::OnStart | Condition::EveryTick | Condition::MouseClicked => {
            ui.label(theme::muted("Настроек нет."));
        }
        Condition::Every { seconds } => ch |= num(ui, "Секунд", seconds, 0.05),
        Condition::KeyDown { key } | Condition::KeyPressed { key } => ch |= key_picker(ui, key),
        Condition::ClickedOn { object } => ch |= object_picker(ui, "Объект", "obj", p, object),
        Condition::Collides { object, other } => {
            ch |= object_picker(ui, "Кто", "obj", p, object);
            ch |= object_picker(ui, "С кем", "other", p, other);
        }
        Condition::CompareVar { object, var, op, value } => {
            ch |= object_picker(ui, "Объект", "obj", p, object);
            ch |= var_field(ui, p, *object, var);
            ui.horizontal(|ui| {
                ch |= op_picker(ui, op);
                ch |= value_editor(ui, value);
            });
        }
        Condition::CountIs { object, op, value } => {
            ch |= object_picker(ui, "Объект", "obj", p, object);
            ui.horizontal(|ui| {
                ch |= op_picker(ui, op);
                ch |= ui.add(egui::DragValue::new(value).speed(1.0)).changed();
            });
        }
        Condition::IsPlaying { object, animation } => {
            ch |= object_picker(ui, "Объект", "obj", p, object);
            ch |= anim_field(ui, p, *object, animation, false);
        }
        Condition::AnimationFinished { object, animation } => {
            ch |= object_picker(ui, "Объект", "obj", p, object);
            ch |= anim_field(ui, p, *object, animation, true);
            ui.label(theme::muted("Срабатывает, когда анимация без повтора доиграла до последнего кадра.").size(12.0));
        }
    }
    ch
}

pub fn action_editor(ui: &mut egui::Ui, a: &mut Action, p: &Project) -> bool {
    let mut ch = false;
    match a {
        Action::MoveBy { object, dx, dy } => {
            ch |= object_picker(ui, "Объект", "obj", p, object);
            ch |= num(ui, "По X", dx, 1.0);
            ch |= num(ui, "По Y", dy, 1.0);
        }
        Action::SetPosition { object, x, y } => {
            ch |= object_picker(ui, "Объект", "obj", p, object);
            ch |= num(ui, "X", x, 1.0);
            ch |= num(ui, "Y", y, 1.0);
        }
        Action::RotateBy { object, degrees } | Action::SetAngle { object, degrees } => {
            ch |= object_picker(ui, "Объект", "obj", p, object);
            ch |= num(ui, "Градусы", degrees, 1.0);
        }
        Action::SetVar { object, var, value } => {
            ch |= object_picker(ui, "Объект", "obj", p, object);
            ch |= var_field(ui, p, *object, var);
            ui.horizontal(|ui| {
                ui.label(theme::muted("Значение"));
                ch |= value_editor(ui, value);
            });
        }
        Action::AddVar { object, var, amount } => {
            ch |= object_picker(ui, "Объект", "obj", p, object);
            ch |= var_field(ui, p, *object, var);
            ch |= num(ui, "Прибавить", amount, 0.1);
        }
        Action::Spawn { object, x, y } => {
            ch |= object_picker(ui, "Что", "obj", p, object);
            ch |= num(ui, "X", x, 1.0);
            ch |= num(ui, "Y", y, 1.0);
        }
        Action::SpawnAt { object, at } => {
            ch |= object_picker(ui, "Что", "obj", p, object);
            ch |= object_picker(ui, "У кого", "at", p, at);
        }
        Action::Destroy { object } => ch |= object_picker(ui, "Объект", "obj", p, object),
        Action::RestartScene => {
            ui.label(theme::muted("Настроек нет."));
        }
        Action::GoToScene { scene } => ch |= scene_picker(ui, p, scene),
        Action::Log { text: t } => ch |= text(ui, "Текст", t),
        Action::RunScript { script, function } => {
            ch |= text(ui, "Скрипт", script);
            ch |= text(ui, "Функция", function);
            ui.label(theme::muted("Работает в собранной игре: скрипт должен быть подключён к сцене.").size(12.0));
        }
        Action::SetAnimation { object, animation } => {
            ch |= object_picker(ui, "Объект", "obj", p, object);
            ch |= anim_field(ui, p, *object, animation, false);
        }
        Action::ScrollTo { x, y } => {
            ch |= num(ui, "X", x, 1.0);
            ch |= num(ui, "Y", y, 1.0);
            ui.label(theme::muted("Центр камеры в координатах сцены. За края сцены камера не выйдет.").size(12.0));
        }
        Action::SetMirrored { object, mirrored } => {
            ch |= object_picker(ui, "Объект", "obj", p, object);
            ui.horizontal(|ui| {
                ui.label(theme::muted("Смотрит"));
                ch |= ui.selectable_value(mirrored, false, "вправо").changed();
                ch |= ui.selectable_value(mirrored, true, "влево").changed();
            });
        }
    }
    ch
}
