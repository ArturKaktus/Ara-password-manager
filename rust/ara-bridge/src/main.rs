//! Протокол: JSON-RPC 2.0 построчно через stdin/stdout (newline-delimited).
//! UI запускает процесс и общается с ним; все секреты остаются в этом
//! процессе и не попадают в адресное пространство UI.
//!
//! Потоки:
//! 1. **main** - читает stdin построчно, диспетчеризует запросы;
//! 2. **writer** - единственный writer в stdout (сериализация через канал,
//!    чтобы main и менеджер устройств не делили BufWriter);
//! 3. **device manager** - единственный владелец порта Kakadu, шлёт
//!    ответы и нотификации `device.event` в тот же исходящий канал.
//!
//! Завершение: `core.shutdown` или EOF на stdin → команда `Shutdown`
//! менеджеру → дожидаемся writer'а (он закрывается, когда закрываются
//! все отправители канала).

mod device_manager;
mod rpc;
mod state;

use std::io::{BufRead, BufReader, Write};
use std::sync::mpsc;
use std::thread;

use device_manager::DeviceCommand;

fn main() {
    // Журнал обмена с устройством: файл ara.log (или ARA_LOG_FILE) + stderr.
    // stderr моста в UI не виден, поэтому основной приёмник - файл.
    ara_core::logging::init();
    let state = state::new_shared();

    // ----- исходящий канал
    // Все ответы и нотификации идут в stdout через один writer-поток.
    let (out_tx, out_rx) = mpsc::channel::<String>();
    let writer = thread::spawn(move || {
        use std::io::BufWriter;
        let stdout = std::io::stdout();
        let mut writer = BufWriter::new(stdout.lock());
        for line in out_rx {
            let _ = writeln!(writer, "{line}");
            let _ = writer.flush();
        }
    });

    // ----- менеджер устройств
    let (device_tx, device_rx) = mpsc::channel::<DeviceCommand>();
    // Клоним Arc и Sender до захвата в замыкание потока менеджера.
    let device_state = state.clone();
    let device_out = out_tx.clone();
    thread::spawn(move || device_manager::run(device_state, device_out, device_rx));

    // ----- основной цикл stdin
    let stdin = std::io::stdin();
    let mut reader = BufReader::new(stdin.lock());
    let mut line = String::new();
    loop {
        line.clear();
        match reader.read_line(&mut line) {
            Ok(0) => break,
            Ok(_) => {
                let trimmed = line.trim();
                if trimmed.is_empty() {
                    continue;
                }
                match serde_json::from_str::<rpc::Request>(trimmed) {
                    Ok(req) => {
                        // device.* методы ответят позже из менеджера устройств,
                        // поэтому dispatch может вернуть None.
                        if let Some(response) = rpc::dispatch(&req, &state, &device_tx) {
                            let _ = out_tx.send(response);
                        }
                    }
                    Err(e) => {
                        let _ = out_tx.send(rpc::parse_error_response(&format!("parse error: {e}")));
                    }
                }
            }
            Err(e) => {
                eprintln!("ara-bridge: stdin error: {e}");
                break;
            }
        }
    }

    // ----- graceful shutdown
    let _ = device_tx.send(DeviceCommand::Shutdown);
    drop(device_tx); // закрываем канал команд для менеджера
    drop(out_tx);    // остаётся только клон менеджера - он умрёт после Shutdown
    let _ = writer.join(); // дожждаемся, пока всё дописано в stdout
}
