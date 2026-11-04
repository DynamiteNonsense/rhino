//! MCP-сервер внутри редактора. Слушает localhost и превращает запросы
//! агентов в правки, которые применяются в главном потоке интерфейса.

use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};

use rhino_mcp::{BridgeRequest, ChannelBackend};

pub struct McpHost {
    tx: Sender<BridgeRequest>,
    rx: Receiver<BridgeRequest>,
    waker: Arc<dyn Fn() + Send + Sync>,
    root: Arc<Mutex<Option<PathBuf>>>,
    pub status: String,
    pub listening: bool,
}

impl McpHost {
    pub fn new(ctx: egui::Context) -> Self {
        let (tx, rx) = channel();
        let waker: Arc<dyn Fn() + Send + Sync> = Arc::new(move || ctx.request_repaint());
        Self {
            tx,
            rx,
            waker,
            root: Arc::new(Mutex::new(None)),
            status: "MCP выключен".into(),
            listening: false,
        }
    }

    pub fn start(&mut self, port: u16) {
        if self.listening {
            return;
        }
        let make = {
            let tx = self.tx.clone();
            let waker = self.waker.clone();
            let root = self.root.clone();
            move || ChannelBackend::new(tx.clone(), waker.clone(), root.clone())
        };
        match rhino_mcp::start_tcp(&format!("127.0.0.1:{port}"), make) {
            Ok(addr) => {
                self.listening = true;
                self.status = format!("MCP слушает {addr}");
            }
            Err(e) => {
                self.status = format!("MCP не запустился на порту {port}: {e}");
            }
        }
    }

    /// Бэкенд для встроенного ассистента: тот же канал, что у внешних агентов.
    pub fn backend(&self) -> ChannelBackend {
        ChannelBackend::new(self.tx.clone(), self.waker.clone(), self.root.clone())
    }

    pub fn set_root(&self, root: Option<PathBuf>) {
        if let Ok(mut r) = self.root.lock() {
            *r = root;
        }
    }

    pub fn drain(&self) -> Vec<BridgeRequest> {
        self.rx.try_iter().collect()
    }
}
