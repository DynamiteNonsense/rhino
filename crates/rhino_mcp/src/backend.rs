use std::path::PathBuf;
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use rhino_core::{Edit, Id, Project};

pub type EditReply = Result<Option<Id>, String>;

pub trait Backend: Send {
    fn project(&mut self) -> Result<Project, String>;
    fn apply(&mut self, edit: Edit) -> EditReply;
    /// Папка проекта. Нужна для работы с файлами кода. `None`, если проект
    /// ещё ни разу не сохраняли.
    fn root(&self) -> Option<PathBuf>;
}

/// Запрос к потоку редактора. Ответ приходит обратно по вложенному каналу.
pub enum BridgeRequest {
    Project(Sender<Project>),
    Apply(Edit, Sender<EditReply>),
}

#[derive(Clone)]
pub struct ChannelBackend {
    tx: Sender<BridgeRequest>,
    waker: Arc<dyn Fn() + Send + Sync>,
    root: Arc<Mutex<Option<PathBuf>>>,
}

impl ChannelBackend {
    /// `waker` будит интерфейс: egui перерисовывается только при событиях,
    /// и без этого запрос мог бы ждать, пока пользователь шевельнёт мышью.
    pub fn new(
        tx: Sender<BridgeRequest>,
        waker: Arc<dyn Fn() + Send + Sync>,
        root: Arc<Mutex<Option<PathBuf>>>,
    ) -> Self {
        Self { tx, waker, root }
    }

    fn ask<T>(&self, make: impl FnOnce(Sender<T>) -> BridgeRequest) -> Result<T, String> {
        let (reply_tx, reply_rx) = channel();
        self.tx
            .send(make(reply_tx))
            .map_err(|_| "Редактор закрыт".to_string())?;
        (self.waker)();
        reply_rx
            .recv_timeout(Duration::from_secs(15))
            .map_err(|_| "Редактор не ответил вовремя".to_string())
    }
}

impl Backend for ChannelBackend {
    fn project(&mut self) -> Result<Project, String> {
        self.ask(BridgeRequest::Project)
    }

    fn apply(&mut self, edit: Edit) -> EditReply {
        self.ask(|tx| BridgeRequest::Apply(edit, tx))?
    }

    fn root(&self) -> Option<PathBuf> {
        self.root.lock().ok().and_then(|r| r.clone())
    }
}

/// Работа прямо с файлом `rhino.json`, без редактора.
pub struct FileBackend {
    path: PathBuf,
}

impl FileBackend {
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }
}

impl Backend for FileBackend {
    fn project(&mut self) -> Result<Project, String> {
        Project::load(&self.path)
    }

    fn apply(&mut self, edit: Edit) -> EditReply {
        let mut p = Project::load(&self.path)?;
        let result = p.apply(edit)?;
        p.save(&self.path)?;
        Ok(result)
    }

    fn root(&self) -> Option<PathBuf> {
        self.path.parent().map(|p| p.to_path_buf())
    }
}
