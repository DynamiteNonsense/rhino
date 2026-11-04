//! Отмена и повтор на снимках проекта. Для 2D-проектов разумного размера
//! копия занимает доли миллисекунды, а код получается тривиальным и надёжным.

use rhino_core::Project;

const LIMIT: usize = 200;

#[derive(Default)]
pub struct History {
    undo: Vec<Project>,
    redo: Vec<Project>,
    last_key: Option<String>,
    last_time: f64,
}

impl History {
    /// Запоминает состояние до правки. Правки с одинаковым ключом, идущие
    /// подряд в течение секунды, склеиваются: перетаскивание объекта
    /// отменяется одним шагом, а не сотней.
    pub fn record(&mut self, before: Project, merge_key: Option<String>, now: f64) {
        let merge = merge_key.is_some() && merge_key == self.last_key && now - self.last_time < 1.0;
        if !merge {
            self.undo.push(before);
            if self.undo.len() > LIMIT {
                self.undo.remove(0);
            }
        }
        self.redo.clear();
        self.last_key = merge_key;
        self.last_time = now;
    }

    /// Разрывает склейку, например когда пользователь отпустил мышь.
    pub fn seal(&mut self) {
        self.last_key = None;
    }

    pub fn undo(&mut self, current: &mut Project) -> bool {
        match self.undo.pop() {
            Some(prev) => {
                self.redo.push(std::mem::replace(current, prev));
                self.seal();
                true
            }
            None => false,
        }
    }

    pub fn redo(&mut self, current: &mut Project) -> bool {
        match self.redo.pop() {
            Some(next) => {
                self.undo.push(std::mem::replace(current, next));
                self.seal();
                true
            }
            None => false,
        }
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn clear(&mut self) {
        self.undo.clear();
        self.redo.clear();
        self.seal();
    }
}
