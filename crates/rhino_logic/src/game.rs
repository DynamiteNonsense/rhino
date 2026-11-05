use rhino_core::{Id, Project};

use crate::behaviors;
use crate::events::EventRunner;
use crate::script::{Script, ScriptRegistry};
use crate::world::{Request, World};

/// Запущенная игра: проект, текущая сцена, мир и скрипты.
/// Её одинаково используют режим игры в редакторе и собранная игра.
pub struct Game {
    project: Project,
    scene: Id,
    pub world: World,
    runner: EventRunner,
    scripts: Vec<(String, Box<dyn Script>)>,
    registry: ScriptRegistry,
    first_tick: bool,
}

impl Game {
    pub fn new(project: Project, scene: Option<Id>, registry: ScriptRegistry) -> Result<Self, String> {
        let scene = scene
            .filter(|id| project.scene(*id).is_some())
            .or_else(|| project.start_scene_id())
            .ok_or("В проекте нет ни одной сцены")?;
        let world = World::from_scene(&project, project.scene(scene).unwrap());
        let mut game = Game {
            project,
            scene,
            world,
            runner: EventRunner::default(),
            scripts: Vec::new(),
            registry,
            first_tick: true,
        };
        game.load_scene(scene);
        Ok(game)
    }

    pub fn project(&self) -> &Project {
        &self.project
    }

    pub fn scene_id(&self) -> Id {
        self.scene
    }

    pub fn load_scene(&mut self, id: Id) {
        let Some(scene) = self.project.scene(id) else {
            self.world.log(format!("Сцены {id} нет, остаёмся на текущей"));
            return;
        };
        // Ввод и накопленный лог переносим: игрок не должен отпускать клавиши
        // из-за смены уровня.
        let input = std::mem::take(&mut self.world.input);
        let log = std::mem::take(&mut self.world.log);
        self.world = World::from_scene(&self.project, scene);
        self.world.input = input;
        self.world.log = log;
        self.scene = id;
        self.runner.reset();
        self.first_tick = true;

        self.scripts.clear();
        for name in scene.scripts.clone() {
            match self.registry.create(&name) {
                Some(s) => self.scripts.push((name, s)),
                None => self.world.log(format!(
                    "Скрипт «{name}» не найден. В редакторе Rust-скрипты работают только в собранной игре."
                )),
            }
        }
        for (_, s) in self.scripts.iter_mut() {
            s.start(&mut self.world);
        }
    }

    pub fn step(&mut self, dt: f32) {
        // Если окно подвисло, не даём объектам пролететь сквозь стены.
        let dt = dt.clamp(0.0, 0.1);
        self.world.time += dt as f64;
        self.world.frame += 1;

        self.world.step_animations(dt);
        behaviors::step(&mut self.world, dt);

        for (_, s) in self.scripts.iter_mut() {
            s.update(&mut self.world, dt);
        }

        if let Some(scene) = self.project.scene(self.scene) {
            self.runner.run(&scene.events, &mut self.world, self.first_tick);
        }
        self.first_tick = false;

        for req in self.world.take_requests() {
            match req {
                Request::Restart => {
                    self.load_scene(self.scene);
                    return;
                }
                Request::GoTo(id) => {
                    self.load_scene(id);
                    return;
                }
                Request::RunScript { script, function } => {
                    match self.scripts.iter_mut().find(|(n, _)| *n == script) {
                        Some((_, s)) => s.call(&function, &mut self.world),
                        None => self
                            .world
                            .log(format!("Нельзя вызвать {script}::{function}: скрипт не подключён к сцене")),
                    }
                }
            }
        }

        self.world.sweep();
        self.world.clamp_camera();
        self.world.input.end_frame();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn example_runs_without_panics() {
        let mut game = Game::new(Project::example(), None, ScriptRegistry::new()).unwrap();
        for _ in 0..240 {
            game.step(1.0 / 60.0);
        }
        // Игрок должен стоять на земле, а не провалиться сквозь неё.
        let player = game.world.type_id("Игрок").unwrap();
        let id = game.world.ids_of(player)[0];
        let y = game.world.get(id).unwrap().transform.position.y;
        assert!(y < 700.0, "игрок провалился: y = {y}");
    }

    /// Проект со спрайтом «Взрыв»: два кадра, без повтора, и событие,
    /// которое удаляет взрыв, когда анимация доиграла.
    fn explosion_project() -> (Project, Id) {
        use rhino_core::{Action, Animation, Color, Condition, Edit, Vec2, Visual};
        let mut p = Project::empty("тест");
        let scene = p.start_scene.unwrap();
        let ty = p
            .apply(Edit::CreateObjectType {
                name: "Взрыв".into(),
                visual: Some(Visual::Sprite { path: "boom.png".into(), tint: Color::WHITE }),
                size: Some(Vec2::new(32.0, 32.0)),
            })
            .unwrap()
            .unwrap();
        let mut boom = Animation::new("Бах");
        boom.frames = vec!["boom1.png".into(), "boom2.png".into()];
        boom.fps = 10.0;
        boom.looping = false;
        p.apply(Edit::SetAnimations { object: ty, animations: vec![boom] }).unwrap();
        p.apply(Edit::PlaceInstance { scene, object: ty, x: 50.0, y: 50.0, layer: None }).unwrap();
        p.apply(Edit::AddEvent {
            scene,
            parent: None,
            conditions: vec![Condition::AnimationFinished { object: ty, animation: "бах".into() }],
            actions: vec![Action::Destroy { object: ty }],
            comment: None,
        })
        .unwrap();
        (p, ty)
    }

    #[test]
    fn animation_plays_and_finishes() {
        let (p, ty) = explosion_project();
        let mut game = Game::new(p, None, ScriptRegistry::new()).unwrap();
        let id = game.world.ids_of(ty)[0];
        assert_eq!(game.world.animation(id), "Бах");
        let first = game.world.get(id).map(|e| game.world.frame_image(e).map(String::from));
        assert_eq!(first, Some(Some("boom1.png".to_string())));

        // Десять кадров в секунду и два кадра: через 0,15 с виден второй.
        for _ in 0..9 {
            game.step(1.0 / 60.0);
        }
        let e = game.world.get(id).unwrap();
        assert_eq!(game.world.frame_image(e), Some("boom2.png"));

        // Ещё немного, и анимация заканчивается, а событие удаляет взрыв.
        for _ in 0..12 {
            game.step(1.0 / 60.0);
        }
        assert!(game.world.ids_of(ty).is_empty(), "взрыв должен был исчезнуть");
    }

    #[test]
    fn camera_follows_and_stays_inside_scene() {
        use rhino_core::{Behavior, Edit, Vec2};
        let mut p = Project::example();
        let scene = p.start_scene.unwrap();
        // Делаем уровень вдвое шире окна, чтобы камере было куда ехать.
        let size = p.scene(scene).unwrap().size;
        p.apply(Edit::UpdateScene {
            scene,
            name: None,
            size: Some(Vec2::new(size.x.max(1280.0) * 2.0, size.y)),
            background: None,
        })
        .unwrap();
        let player = p.object_types.iter().find(|t| t.name == "Игрок").unwrap().id;
        p.apply(Edit::AddBehavior { object: player, behavior: Behavior::ScrollTo { lag: 0.0 } }).unwrap();

        let mut game = Game::new(p, None, ScriptRegistry::new()).unwrap();
        let id = game.world.ids_of(player)[0];
        let far = Vec2::new(game.world.scene_size.x * 0.5, 300.0);
        game.world.get_mut(id).unwrap().transform.set_xy(far);
        game.step(1.0 / 60.0);
        let x = game.world.get(id).unwrap().transform.xy().x;
        assert!((game.world.camera.x - x).abs() < 1.0, "камера должна стоять на игроке");

        // У самого края камера упирается и дальше не едет.
        game.world.set_camera(Vec2::new(1.0e6, 1.0e6));
        let view = game.world.camera_view();
        assert!(view.max.x <= game.world.scene_size.x + 0.01);
    }

    #[test]
    fn mirroring_keeps_size() {
        let mut game = Game::new(Project::example(), None, ScriptRegistry::new()).unwrap();
        let player = game.world.type_id("Игрок").unwrap();
        let id = game.world.ids_of(player)[0];
        let before = game.world.size_of(game.world.get(id).unwrap());
        game.world.set_mirrored(id, true);
        assert!(game.world.is_mirrored(id));
        let after = game.world.size_of(game.world.get(id).unwrap());
        assert_eq!(before, after);
    }
}
