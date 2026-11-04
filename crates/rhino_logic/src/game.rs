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
}
