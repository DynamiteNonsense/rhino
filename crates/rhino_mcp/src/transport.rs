//! Транспорты. По спецификации MCP каждое сообщение это одна строка JSON.

use std::io::{self, BufRead, BufReader, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::thread;

use crate::backend::Backend;
use crate::server::McpServer;

pub const DEFAULT_PORT: u16 = 7878;

/// Классический stdio: клиент запускает нас как процесс.
/// В stdout пишем только ответы протокола, всё остальное в stderr.
pub fn serve_stdio<B: Backend>(backend: B) -> io::Result<()> {
    let stdin = io::stdin();
    let mut stdout = io::stdout();
    let mut server = McpServer::new(backend);
    for line in stdin.lock().lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        if let Some(reply) = server.handle_line(&line) {
            writeln!(stdout, "{reply}")?;
            stdout.flush()?;
        }
    }
    Ok(())
}

/// TCP на localhost. Его поднимает редактор, а мост `rhino-mcp` соединяет
/// с ним клиентов, которые умеют только stdio. Каждое подключение получает
/// свой поток и свой бэкенд.
pub fn start_tcp<B, F>(addr: &str, make_backend: F) -> io::Result<SocketAddr>
where
    B: Backend + 'static,
    F: Fn() -> B + Send + 'static,
{
    let listener = TcpListener::bind(addr)?;
    let local = listener.local_addr()?;
    thread::Builder::new()
        .name("rhino-mcp-accept".into())
        .spawn(move || {
            for stream in listener.incoming().flatten() {
                let backend = make_backend();
                let _ = thread::Builder::new()
                    .name("rhino-mcp-conn".into())
                    .spawn(move || {
                        if let Err(e) = serve_stream(stream, backend) {
                            eprintln!("MCP: соединение закрыто с ошибкой: {e}");
                        }
                    });
            }
        })?;
    Ok(local)
}

fn serve_stream<B: Backend>(stream: TcpStream, backend: B) -> io::Result<()> {
    let reader = BufReader::new(stream.try_clone()?);
    let mut writer = stream;
    let mut server = McpServer::new(backend);
    for line in reader.lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        if let Some(reply) = server.handle_line(&line) {
            writeln!(writer, "{reply}")?;
            writer.flush()?;
        }
    }
    Ok(())
}
