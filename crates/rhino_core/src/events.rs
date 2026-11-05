//! Листы событий в духе Construct: «если выполнены условия, сделай действия».
//!
//! Главная идея, которую стоит держать в голове: условия не просто
//! отвечают да или нет, они ещё отбирают экземпляры. Если условие
//! «Игрок касается Монеты» выполнилось, то действие «Удалить Монету»
//! удалит только ту монету, которой коснулись, а не все сразу.

use serde::{Deserialize, Serialize};

use crate::id::Id;
use crate::value::Value;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Key {
    Left,
    Right,
    Up,
    Down,
    Space,
    Enter,
    Escape,
    W,
    A,
    S,
    D,
    Z,
    X,
}

impl Key {
    pub const ALL: [Key; 13] = [
        Key::Left,
        Key::Right,
        Key::Up,
        Key::Down,
        Key::Space,
        Key::Enter,
        Key::Escape,
        Key::W,
        Key::A,
        Key::S,
        Key::D,
        Key::Z,
        Key::X,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Key::Left => "←",
            Key::Right => "→",
            Key::Up => "↑",
            Key::Down => "↓",
            Key::Space => "Пробел",
            Key::Enter => "Enter",
            Key::Escape => "Esc",
            Key::W => "W",
            Key::A => "A",
            Key::S => "S",
            Key::D => "D",
            Key::Z => "Z",
            Key::X => "X",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CompareOp {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

impl CompareOp {
    pub const ALL: [CompareOp; 6] = [
        CompareOp::Eq,
        CompareOp::Ne,
        CompareOp::Lt,
        CompareOp::Le,
        CompareOp::Gt,
        CompareOp::Ge,
    ];

    pub fn symbol(self) -> &'static str {
        match self {
            CompareOp::Eq => "=",
            CompareOp::Ne => "≠",
            CompareOp::Lt => "<",
            CompareOp::Le => "≤",
            CompareOp::Gt => ">",
            CompareOp::Ge => "≥",
        }
    }

    pub fn test_f64(self, a: f64, b: f64) -> bool {
        match self {
            CompareOp::Eq => (a - b).abs() < 1e-9,
            CompareOp::Ne => (a - b).abs() >= 1e-9,
            CompareOp::Lt => a < b,
            CompareOp::Le => a <= b,
            CompareOp::Gt => a > b,
            CompareOp::Ge => a >= b,
        }
    }

    /// Числа сравниваются как числа. Если хотя бы одна сторона не число,
    /// работают только «равно» и «не равно», и сравнивается текст.
    pub fn test(self, a: &Value, b: &Value) -> bool {
        if let (Some(x), Some(y)) = (a.as_f64(), b.as_f64()) {
            return self.test_f64(x, y);
        }
        let (x, y) = (a.to_string(), b.to_string());
        match self {
            CompareOp::Eq => x == y,
            CompareOp::Ne => x != y,
            _ => false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Condition {
    /// Срабатывает один раз, на первом кадре сцены.
    OnStart,
    EveryTick,
    Every {
        seconds: f32,
    },
    KeyDown {
        key: Key,
    },
    KeyPressed {
        key: Key,
    },
    MouseClicked,
    ClickedOn {
        object: Id,
    },
    Collides {
        object: Id,
        other: Id,
    },
    CompareVar {
        object: Id,
        var: String,
        op: CompareOp,
        value: Value,
    },
    CountIs {
        object: Id,
        op: CompareOp,
        value: f32,
    },
    /// Отбирает экземпляры, у которых сейчас играет указанная анимация.
    IsPlaying {
        object: Id,
        animation: String,
    },
    /// Срабатывает в кадре, когда неповторяющаяся анимация дошла до конца.
    /// Пустое имя значит «любая анимация».
    AnimationFinished {
        object: Id,
        #[serde(default)]
        animation: String,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Action {
    MoveBy {
        object: Id,
        dx: f32,
        dy: f32,
    },
    SetPosition {
        object: Id,
        x: f32,
        y: f32,
    },
    RotateBy {
        object: Id,
        degrees: f32,
    },
    SetAngle {
        object: Id,
        degrees: f32,
    },
    SetVar {
        object: Id,
        var: String,
        value: Value,
    },
    AddVar {
        object: Id,
        var: String,
        amount: f32,
    },
    Spawn {
        object: Id,
        x: f32,
        y: f32,
    },
    /// Создаёт объект в точке каждого отобранного экземпляра `at`.
    /// Классика: игрок стреляет, пуля появляется там, где игрок.
    SpawnAt {
        object: Id,
        at: Id,
    },
    Destroy {
        object: Id,
    },
    RestartScene,
    GoToScene {
        scene: Id,
    },
    Log {
        text: String,
    },
    /// Вызывает функцию Rust-скрипта. Так события и код работают вместе.
    RunScript {
        script: String,
        function: String,
    },
    /// Включает анимацию. Если она уже играет, ничего не происходит,
    /// поэтому действие можно спокойно ставить в «Каждый кадр».
    SetAnimation {
        object: Id,
        animation: String,
    },
    /// Отражает объект по горизонтали. Нужно, чтобы персонаж смотрел туда, куда бежит.
    SetMirrored {
        object: Id,
        mirrored: bool,
    },
    /// Ставит центр камеры в точку сцены. Камера не выходит за края сцены.
    ScrollTo {
        x: f32,
        y: f32,
    },
}

fn default_true() -> bool {
    true
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Event {
    #[serde(default)]
    pub id: Id,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub comment: Option<String>,
    #[serde(default)]
    pub conditions: Vec<Condition>,
    #[serde(default)]
    pub actions: Vec<Action>,
    /// Подсобытия проверяются только если родитель сработал,
    /// и видят уже отобранные им экземпляры.
    #[serde(default)]
    pub children: Vec<Event>,
}

impl Event {
    pub fn new(id: Id) -> Self {
        Self {
            id,
            enabled: true,
            comment: None,
            conditions: Vec::new(),
            actions: Vec::new(),
            children: Vec::new(),
        }
    }

    /// Всем событиям без номера (id = 0) выдаёт свежие номера.
    pub fn assign_ids(&mut self, next: &mut dyn FnMut() -> Id) {
        if self.id.is_none() {
            self.id = next();
        }
        for child in &mut self.children {
            child.assign_ids(next);
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct EventSheet {
    pub events: Vec<Event>,
}

impl EventSheet {
    pub fn find(&self, id: Id) -> Option<&Event> {
        fn walk(list: &[Event], id: Id) -> Option<&Event> {
            for ev in list {
                if ev.id == id {
                    return Some(ev);
                }
                if let Some(found) = walk(&ev.children, id) {
                    return Some(found);
                }
            }
            None
        }
        walk(&self.events, id)
    }

    pub fn find_mut(&mut self, id: Id) -> Option<&mut Event> {
        fn walk(list: &mut [Event], id: Id) -> Option<&mut Event> {
            for ev in list.iter_mut() {
                if ev.id == id {
                    return Some(ev);
                }
                if let Some(found) = walk(&mut ev.children, id) {
                    return Some(found);
                }
            }
            None
        }
        walk(&mut self.events, id)
    }

    pub fn remove(&mut self, id: Id) -> Option<Event> {
        fn walk(list: &mut Vec<Event>, id: Id) -> Option<Event> {
            if let Some(pos) = list.iter().position(|e| e.id == id) {
                return Some(list.remove(pos));
            }
            for ev in list.iter_mut() {
                if let Some(found) = walk(&mut ev.children, id) {
                    return Some(found);
                }
            }
            None
        }
        walk(&mut self.events, id)
    }

    pub fn count(&self) -> usize {
        fn walk(list: &[Event]) -> usize {
            list.iter().map(|e| 1 + walk(&e.children)).sum()
        }
        walk(&self.events)
    }
}

impl Condition {
    /// Заготовки для палитры. `first` подставляется туда, где нужен тип объекта.
    pub fn templates(first: Id) -> Vec<Condition> {
        vec![
            Condition::OnStart,
            Condition::EveryTick,
            Condition::Every { seconds: 1.0 },
            Condition::KeyDown { key: Key::Right },
            Condition::KeyPressed { key: Key::Space },
            Condition::MouseClicked,
            Condition::ClickedOn { object: first },
            Condition::Collides {
                object: first,
                other: first,
            },
            Condition::CompareVar {
                object: first,
                var: String::new(),
                op: CompareOp::Ge,
                value: Value::Number(0.0),
            },
            Condition::CountIs {
                object: first,
                op: CompareOp::Eq,
                value: 0.0,
            },
            Condition::IsPlaying {
                object: first,
                animation: String::new(),
            },
            Condition::AnimationFinished {
                object: first,
                animation: String::new(),
            },
        ]
    }

    pub fn title(&self) -> &'static str {
        match self {
            Condition::OnStart => "При старте сцены",
            Condition::EveryTick => "Каждый кадр",
            Condition::Every { .. } => "Каждые N секунд",
            Condition::KeyDown { .. } => "Клавиша зажата",
            Condition::KeyPressed { .. } => "Клавиша нажата",
            Condition::MouseClicked => "Клик мышью",
            Condition::ClickedOn { .. } => "Клик по объекту",
            Condition::Collides { .. } => "Столкновение",
            Condition::CompareVar { .. } => "Сравнить переменную",
            Condition::CountIs { .. } => "Количество объектов",
            Condition::IsPlaying { .. } => "Играет анимация",
            Condition::AnimationFinished { .. } => "Анимация закончилась",
        }
    }

    /// Человеческое описание для листа событий и для ИИ.
    pub fn describe(&self, name: &dyn Fn(Id) -> String) -> String {
        match self {
            Condition::OnStart => "При старте сцены".into(),
            Condition::EveryTick => "Каждый кадр".into(),
            Condition::Every { seconds } => format!("Каждые {seconds} с"),
            Condition::KeyDown { key } => format!("Зажата {}", key.label()),
            Condition::KeyPressed { key } => format!("Нажата {}", key.label()),
            Condition::MouseClicked => "Клик мышью".into(),
            Condition::ClickedOn { object } => format!("Клик по {}", name(*object)),
            Condition::Collides { object, other } => {
                format!("{} касается {}", name(*object), name(*other))
            }
            Condition::CompareVar {
                object,
                var,
                op,
                value,
            } => format!("{}.{} {} {}", name(*object), var, op.symbol(), value),
            Condition::CountIs { object, op, value } => {
                format!("Количество {} {} {}", name(*object), op.symbol(), value)
            }
            Condition::IsPlaying { object, animation } => {
                format!("У {} играет «{}»", name(*object), animation)
            }
            Condition::AnimationFinished { object, animation } => {
                if animation.trim().is_empty() {
                    format!("У {} закончилась анимация", name(*object))
                } else {
                    format!("У {} закончилась «{}»", name(*object), animation)
                }
            }
        }
    }
}

impl Action {
    pub fn templates(first: Id, scene: Id) -> Vec<Action> {
        vec![
            Action::MoveBy {
                object: first,
                dx: 10.0,
                dy: 0.0,
            },
            Action::SetPosition {
                object: first,
                x: 0.0,
                y: 0.0,
            },
            Action::RotateBy {
                object: first,
                degrees: 15.0,
            },
            Action::SetAngle {
                object: first,
                degrees: 0.0,
            },
            Action::SetVar {
                object: first,
                var: String::new(),
                value: Value::Number(0.0),
            },
            Action::AddVar {
                object: first,
                var: String::new(),
                amount: 1.0,
            },
            Action::Spawn {
                object: first,
                x: 100.0,
                y: 100.0,
            },
            Action::SpawnAt {
                object: first,
                at: first,
            },
            Action::Destroy { object: first },
            Action::RestartScene,
            Action::GoToScene { scene },
            Action::Log {
                text: "Привет".into(),
            },
            Action::RunScript {
                script: "example".into(),
                function: "hello".into(),
            },
            Action::SetAnimation {
                object: first,
                animation: String::new(),
            },
            Action::SetMirrored {
                object: first,
                mirrored: true,
            },
            Action::ScrollTo { x: 0.0, y: 0.0 },
        ]
    }

    pub fn title(&self) -> &'static str {
        match self {
            Action::MoveBy { .. } => "Сдвинуть",
            Action::SetPosition { .. } => "Поставить в точку",
            Action::RotateBy { .. } => "Повернуть на угол",
            Action::SetAngle { .. } => "Задать угол",
            Action::SetVar { .. } => "Задать переменную",
            Action::AddVar { .. } => "Прибавить к переменной",
            Action::Spawn { .. } => "Создать объект",
            Action::SpawnAt { .. } => "Создать у объекта",
            Action::Destroy { .. } => "Удалить",
            Action::RestartScene => "Перезапустить сцену",
            Action::GoToScene { .. } => "Перейти на сцену",
            Action::Log { .. } => "Написать в консоль",
            Action::RunScript { .. } => "Вызвать Rust-скрипт",
            Action::SetAnimation { .. } => "Включить анимацию",
            Action::SetMirrored { .. } => "Отразить",
            Action::ScrollTo { .. } => "Камеру в точку",
        }
    }

    pub fn describe(&self, name: &dyn Fn(Id) -> String, scene: &dyn Fn(Id) -> String) -> String {
        match self {
            Action::MoveBy { object, dx, dy } => format!("{}: сдвинуть на ({dx}, {dy})", name(*object)),
            Action::SetPosition { object, x, y } => format!("{}: поставить в ({x}, {y})", name(*object)),
            Action::RotateBy { object, degrees } => format!("{}: повернуть на {degrees}°", name(*object)),
            Action::SetAngle { object, degrees } => format!("{}: угол {degrees}°", name(*object)),
            Action::SetVar { object, var, value } => format!("{}.{var} = {value}", name(*object)),
            Action::AddVar { object, var, amount } => format!("{}.{var} += {amount}", name(*object)),
            Action::Spawn { object, x, y } => format!("Создать {} в ({x}, {y})", name(*object)),
            Action::SpawnAt { object, at } => format!("Создать {} у {}", name(*object), name(*at)),
            Action::Destroy { object } => format!("Удалить {}", name(*object)),
            Action::RestartScene => "Перезапустить сцену".into(),
            Action::GoToScene { scene: s } => format!("Перейти на «{}»", scene(*s)),
            Action::Log { text } => format!("В консоль: {text}"),
            Action::RunScript { script, function } => format!("Rust: {script}::{function}()"),
            Action::SetAnimation { object, animation } => format!("{}: анимация «{animation}»", name(*object)),
            Action::ScrollTo { x, y } => format!("Камеру в ({x}, {y})"),
            Action::SetMirrored { object, mirrored } => {
                if *mirrored {
                    format!("{}: смотреть влево", name(*object))
                } else {
                    format!("{}: смотреть вправо", name(*object))
                }
            }
        }
    }
}
