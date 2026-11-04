//! Мост для MCP-клиентов (Claude Desktop, Claude Code, Cursor и других).
//!
//! Если редактор Rhino открыт, мост просто пересылает строки между stdio
//! и редактором, и все правки агента сразу появляются на экране.
//! Если редактор закрыт, мост сам открывает файл проекта и работает с ним.
//!
//! Запуск:
//!   rhino-mcp --project путь/к/rhino.json [--port 7878]

use std::io::{self, BufRead, BufReader, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::thread;

use rhino_mcp::{serve_stdio, FileBackend, DEFAULT_PORT};

fn main() {
    let mut project: Option<PathBuf> = None;
    let mut port = DEFAULT_PORT;
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--project" => project = args.next().map(PathBuf::from),
            "--port" => port = args.next().and_then(|p| p.parse().ok()).unwrap_or(DEFAULT_PORT),
            "-h" | "--help" => {
                eprintln!("rhino-mcp --project путь/к/rhino.json [--port {DEFAULT_PORT}]");
                return;
            }
            other => eprintln!("rhino-mcp: не понял аргумент {other}, пропускаю"),
        }
    }

    match TcpStream::connect(("127.0.0.1", port)) {
        Ok(stream) => {
            eprintln!("rhino-mcp: подключился к редактору на порту {port}");
            if let Err(e) = proxy(stream) {
                eprintln!("rhino-mcp: связь с редактором прервалась: {e}");
            }
        }
        Err(_) => {
            let Some(path) = project else {
                eprintln!(
                    "rhino-mcp: редактор не запущен, а путь к проекту не указан. \
                     Откройте Rhino или передайте --project путь/к/rhino.json"
                );
                std::process::exit(1);
            };
            eprintln!("rhino-mcp: редактор не найден, работаю с файлом {}", path.display());
            if let Err(e) = serve_stdio(FileBackend::new(path)) {
                eprintln!("rhino-mcp: ошибка ввода-вывода: {e}");
            }
        }
    }
}

fn proxy(stream: TcpStream) -> io::Result<()> {
    let mut to_editor = stream.try_clone()?;
    let from_editor = BufReader::new(stream);

    // Из stdin в редактор. Когда клиент закрывает stdin, завершаем процесс.
    thread::spawn(move || {
        let stdin = io::stdin();
        for line in stdin.lock().lines().map_while(Result::ok) {
            if writeln!(to_editor, "{line}").and_then(|_| to_editor.flush()).is_err() {
                break;
            }
        }
        std::process::exit(0);
    });

    let mut stdout = io::stdout();
    for line in from_editor.lines() {
        writeln!(stdout, "{}", line?)?;
        stdout.flush()?;
    }
    Ok(())
}
