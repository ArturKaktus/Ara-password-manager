//! # ara-cli - консольный клиент ядра
//!
//! Тестовый исполняемый файл для проверки бизнес-логики **без UI**:
//! те же [`ara-core`] и [`ara-kakadu`], что и за мостом `ara-bridge`,
//! но доступные напрямую из терминала.
//!
//! Режимы:
//! - **разовые команды** (`generate`, `strength`, `ports`, `scan`, `ping`,
//!   `raw`, `sync-read`, `sync-write`) - выполнил и вышел;
//! - **интерактивный режим** (`open` / `new`) - REPL с командами над
//!   хранилищем (`group …`, `record …`, `save`, `quit`).

use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};

use clap::{Parser, Subcommand};
use serde::{Deserialize, Serialize};

use ara_core::{
    crypto,
    device_sync::{build_device_rows, parse_device_rows},
    error::CoreError,
    generator::{generate, strength, GeneratorOptions},
    models::{native_backup_json, Group, Record, TrailingSymbol},
    vault::{RecordPatch, Vault},
};
use ara_kakadu::{scanner, serial, KakaduDevice};

/// Корень командной строки.
#[derive(Parser)]
#[command(name = "ara-cli", version, about = "Консольный клиент ядра Ara PM (без UI)")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Создать новое хранилище и записать его под паролем.
    New {
        /// Путь файла хранилища (обычно .kkd).
        file: PathBuf,
        /// Пароль (без флага будет скрытый запрос в терминале).
        #[arg(short, long)]
        password: Option<String>,
    },
    /// Открыть хранилище в интерактивном режиме (REPL).
    Open {
        file: PathBuf,
        #[arg(short, long)]
        password: Option<String>,
    },
    /// Сгенерировать пароль (разовая команда).
    Generate {
        /// Длина (4..=128).
        #[arg(short, long, default_value_t = 16)]
        length: usize,
        /// Не использовать строчные буквы.
        #[arg(long)]
        no_lower: bool,
        /// Не использовать заглавные буквы.
        #[arg(long)]
        no_upper: bool,
        /// Не использовать цифры.
        #[arg(long)]
        no_digits: bool,
        /// Не использовать символы.
        #[arg(long)]
        no_symbols: bool,
        /// Исключить неоднозначные символы (0O1lI и т.п.).
        #[arg(long)]
        exclude_ambiguous: bool,
    },
    /// Оценить стойкость пароля (разовая команда).
    Strength { value: String },
    /// Показать все доступные последовательные порты.
    Ports,
    /// Найти устройство Kakadu (обход всех портов).
    Scan,
    /// Пингнуть конкретный порт: отвечает ли на нём Kakadu.
    Ping { port: String },
    /// Отправить произвольную команду устройству на порту.
    Raw {
        port: String,
        /// Слово-команда и её аргументы (например: cREAD).
        command: Vec<String>,
    },
    /// Прочитать с устройства папки и записи и замещать ими хранилище.
    SyncRead {
        file: PathBuf,
        #[arg(short, long)]
        password: Option<String>,
        /// 4-значный PIN синхронизации устройства (не пароль .kkd).
        #[arg(long)]
        pin: String,
    },
    /// Записать папки и записи хранилища на устройство.
    SyncWrite {
        file: PathBuf,
        #[arg(short, long)]
        password: Option<String>,
        /// 4-значный PIN синхронизации устройства (не пароль .kkd).
        #[arg(long)]
        pin: String,
    },
    ExportNative {
        /// Исходный файл хранилища (.kkd).
        file: PathBuf,
        /// Целевой файл в нативном формате (не должен существовать).
        out: PathBuf,
        /// Пароль исходного файла (без флага - скрытый запрос в терминале).
        #[arg(short, long)]
        password: Option<String>,
        /// Пароль целевого файла (по умолчанию - как у исходного).
        #[arg(long)]
        target_password: Option<String>,
    },
}

/// Форма JSON файла хранилища - та же wire-структура, что использует мост.
#[derive(Serialize, Deserialize)]
struct VaultFile {
    groups: Vec<Group>,
    records: Vec<Record>,
}

fn main() {
    // Журнал диагностики: файл ara.log в текущем каталоге (или ARA_LOG_FILE)
    // + stderr (уровень - из RUST_LOG, по умолчанию info).
    ara_core::logging::init();
    let cli = Cli::parse();
    // Любая ошибка печатается человекочитаемо; код выхода 1 - для скриптов.
    if let Err(err) = run(cli.command) {
        eprintln!("ошибка: [{}] {err}", err.code());
        std::process::exit(1);
    }
}

/// Диспетчер команд. Ошибки - только через [`CoreError`], без паник.
fn run(command: Command) -> Result<(), CoreError> {
    match command {
        Command::New { file, password } => {
            // Новый файл не должен затирать существующий - проверяем.
            if file.exists() {
                return Err(CoreError::InvalidInput(format!(
                    "file already exists: {}",
                    file.display()
                )));
            }
            let pw = read_password(password, "Новый пароль хранилища: ")?;
            let vault = Vault::new();
            save_vault(&vault, &file, &pw)?;
            println!("Хранилище создано: {}", file.display());
            Ok(())
        }
        Command::Open { file, password } => {
            let pw = read_password(password, "Пароль хранилища: ")?;
            let mut vault = load_vault(&file, &pw)?;
            println!(
                "Хранилище открыто: {} (групп: {}, записей: {})",
                file.display(),
                vault.groups().count(),
                vault.records().count()
            );
            println!("Команды: help | quit");
            // Пароль держим в памяти сессии, чтобы `save` работал без
            // повторного ввода.
            repl(&mut vault, Some(file), Some(pw))
        }
        Command::Generate {
            length,
            no_lower,
            no_upper,
            no_digits,
            no_symbols,
            exclude_ambiguous,
        } => {
            let options = GeneratorOptions {
                length,
                lower: !no_lower,
                upper: !no_upper,
                digits: !no_digits,
                symbols: !no_symbols,
                exclude_ambiguous,
            };
            // Границы длины (MIN..=MAX) валидирует само ядро.
            let value = generate(&options)?;
            println!("{value}");
            Ok(())
        }
        Command::Strength { value } => {
            let report = strength(&value);
            println!("длина:        {}", report.length);
            println!("энтропия:     {:.1} бит", report.entropy_bits);
            println!(
                "классы:       {}{}{}{}",
                if report.has_lower { "lower " } else { "" },
                if report.has_upper { "upper " } else { "" },
                if report.has_digit { "digits " } else { "" },
                if report.has_symbol { "symbols" } else { "" }
            );
            println!("вердикт:      {}", report.verdict.as_str());
            Ok(())
        }
        Command::Ports => {
            let ports = serial::list_ports()?;
            if ports.is_empty() {
                println!("Портов не найдено.");
            }
            for name in ports {
                println!("{name}");
            }
            Ok(())
        }
        Command::Scan => match scanner::scan_once()? {
            Some(device) => {
                println!("Устройство Kakadu найдено на {}", device.port_name().unwrap_or("?"));
                // Порт закрываем явно: устройство больше не нужно
                // (drop тоже закрыл бы, но явное действие читаемее).
                drop(device);
                println!("Готово.");
                Ok(())
            }
            None => {
                println!("Устройство Kakadu не найдено.");
                Ok(())
            }
        },
        Command::Ping { port } => {
            let alive = KakaduDevice::ping(&port);
            println!(
                "порт {port}: {}",
                if alive { "Kakadu отвечает" } else { "не Kakadu / тишина" }
            );
            Ok(())
        }
        Command::Raw { port, command } => {
            if command.is_empty() {
                return Err(CoreError::InvalidInput("пустая команда".into()));
            }
            let mut device = KakaduDevice::new();
            device.initialize(&port)?;
            let answer = device.send_command(&command.join(" "))?;
            println!("ответ устройства:\n{answer}");
            Ok(())
        }
        Command::SyncRead { file, password, pin } => {
            let pw = read_password(password, "Пароль хранилища: ")?;

            // Ищем устройство; без него синхронизация невозможна.
            let Some(mut device) = scanner::scan_once()? else {
                return Err(CoreError::DeviceNotFound);
            };

            let rows = device.download_rows(&pin)?;
            let (groups, records) = parse_device_rows(&rows)?;
            // replace_with забирает коллекции по значению - счётчики печатаем до.
            let (n_groups, n_records) = (groups.len(), records.len());

            // Прочитанное замещает и папки, и записи хранилища.
            let mut vault = load_vault(&file, &pw)?;
            vault.replace_with(groups, records);

            save_vault(&vault, &file, &pw)?;
            println!("Прочитано с устройства: записей - {n_records}, папок - {n_groups}");
            println!("Хранилище обновлено: {}", file.display());
            Ok(())
        }
        Command::SyncWrite { file, password, pin } => {
            let pw = read_password(password, "Пароль хранилища: ")?;
            let vault = load_vault(&file, &pw)?;

            let groups: Vec<Group> = vault.groups().cloned().collect();
            let records: Vec<Record> = vault.records().cloned().collect();

            // Корень всегда входит в строки, поэтому выгружать есть что
            // даже без записей; блокировка - только когда нечего писать вовсе.
            let rows = build_device_rows(&groups, &records)?;
            if rows.is_empty() {
                println!("В хранилище нет ни папок, ни записей - нечего записывать.");
                return Ok(());
            }

            let Some(mut device) = scanner::scan_once()? else {
                return Err(CoreError::DeviceNotFound);
            };

            device.upload_rows(&pin, &rows)?;
            println!("Записано на устройство строк: {}", rows.len());
            Ok(())
        }
        Command::ExportNative { file, out, password, target_password } => {
            let pw = read_password(password, "Пароль хранилища: ")?;
            // Целевой пароль по умолчанию совпадает с исходным.
            let target_pw = target_password.unwrap_or(pw.clone());
            // Целевой файл не должен существовать - экспорт не затирает
            // чужие бэкапы (то же правило, что у команды `new`).
            if out.exists() {
                return Err(CoreError::InvalidInput(format!(
                    "file already exists: {}",
                    out.display()
                )));
            }
            let vault = load_vault(&file, &pw)?;
            export_native(&vault, &out, &target_pw)?;
            println!("Экспорт готов (нативный формат): {}", out.display());
            Ok(())
        }
    }
}

// ----- хранилище

fn save_vault(vault: &Vault, path: &Path, password: &str) -> Result<(), CoreError> {
    let groups: Vec<Group> = vault.groups().cloned().collect();
    let records: Vec<Record> = vault.records().cloned().collect();
    let bytes = native_backup_json(&groups, &records)?;
    crypto::export_to_file(path, &bytes, password)
}

/// Экспорт в нативный формат: та же схема JSON и шифрование, что у
/// сохранения, - отдельная команда оставлена для совместимости имён.
fn export_native(vault: &Vault, path: &Path, password: &str) -> Result<(), CoreError> {
    save_vault(vault, path, password)
}

/// Читает файл, расшифровывает (новый формат или легаси) и грузит в память.
fn load_vault(path: &Path, password: &str) -> Result<Vault, CoreError> {
    let plaintext = crypto::decrypt_file(path, password)?;
    let file: VaultFile = serde_json::from_slice(&plaintext)
        .map_err(|e| CoreError::InvalidJson(e.to_string()))?;
    let mut vault = Vault::new();
    // replace_with дедуплицирует id и гарантирует наличие корня.
    vault.replace_with(file.groups, file.records);
    Ok(vault)
}

/// Пароль из флага `--password` либо скрытый запрос в терминале.
fn read_password(arg: Option<String>, prompt: &str) -> Result<String, CoreError> {
    match arg {
        Some(value) => Ok(value),
        None => rpassword::prompt_password(prompt).map_err(|e| {
            // Без терминала скрытый ввод невозможен - подсказываем путь.
            CoreError::InvalidInput(format!("ввод пароля невозможен: {e}; используйте --password"))
        }),
    }
}

// ----- REPL

/// Интерактивная сессия над открытым хранилищем.
///
/// Цикл: прочитал строку → распарсил команду → применил к [`Vault`].
/// Ошибки отдельных команд печатаются и не прерывают сессию; выход -
/// по команде `quit` или по EOF на stdin.
fn repl(vault: &mut Vault, file: Option<PathBuf>, password: Option<String>) -> Result<(), CoreError> {
    let stdin = std::io::stdin();
    let mut lines = stdin.lock().lines();

    loop {
        print!("ara> ");
        let _ = std::io::stdout().flush();

        let Some(Ok(line)) = lines.next() else {
            // Конец ввода (EOF) - корректный выход из сессии.
            println!();
            return Ok(());
        };
        let line = line.trim();
        if line.is_empty() {
            continue;
        }

        let mut words = line.split_whitespace();
        let cmd = words.next().unwrap_or("");

        // Явный выход обрабатываем до диспетчера - так не нужно
        // тащить «сигнал выхода» через Result.
        if matches!(cmd, "quit" | "exit" | "q") {
            println!("Пока!");
            return Ok(());
        }

        // Собираем аргументы один раз; временный Vec живёт до конца
        // выражения - этого достаточно для вызова.
        let args: Vec<&str> = words.collect();
        if let Err(err) = handle_command(vault, file.as_ref(), password.as_deref(), cmd, &args) {
            eprintln!("ошибка: [{}] {err}", err.code());
        }
    }
}

/// Разбор и выполнение одной REPL-команды.
fn handle_command(
    vault: &mut Vault,
    file: Option<&PathBuf>,
    password: Option<&str>,
    cmd: &str,
    args: &[&str],
) -> Result<(), CoreError> {
    match cmd {
        "help" | "h" => {
            println!(
                "Команды:
  groups                              - список папок (деревом)
  group add <pid> <title>             - создать папку (pid=0 - корень)
  group rename <id> <title>           - переименовать
  group rm <id>                       - удалить с поддеревом
  records [pid]                       - список записей (pid=0 - все)
  record add <pid> <title>            - создать запись
  record set <id> <поле> <значение>   - поле: title|login|password|url|
                                        after-login|after-password|after-url
  record rm <id>                      - удалить запись
  gen [длина] [флаги]                 - сгенерировать пароль
  strength <пароль>                   - оценка стойкости
  save                                - сохранить в текущий файл
  save-as <файл>                      - сохранить в новый файл (спросит пароль)
  save-native <файл>                  - копия в нативном формате
                                          (спросит пароль)
  quit | exit                         - выход"
            );
            Ok(())
        }
        "groups" | "gs" => {
            // Печатаем дерево, начиная с корня (pid=0).
            print_group_tree(vault, 0, 0);
            Ok(())
        }
        "group" | "g" => {
            let Some(action) = args.first() else {
                return Err(CoreError::InvalidInput("нужно: add|rename|rm".into()));
            };
            // Парсеры работают с хвостом: action-слово уже съедено.
            let rest = &args[1..];
            match *action {
                "add" => {
                    let (pid, title) = parse_id_and_title(rest)?;
                    let group = vault.add_group(pid, &title)?;
                    println!("папка #{} «{title}» создана", group.id);
                    Ok(())
                }
                "rename" | "mv" => {
                    let (id, title) = parse_id_and_title(rest)?;
                    vault.rename_group(id, &title)?;
                    println!("папка #{id} переименована в «{title}»");
                    Ok(())
                }
                "rm" | "remove" | "del" => {
                    let id = parse_one_id(rest)?;
                    let removed = vault.remove_group(id)?;
                    println!("папка #{id} удалена, записей удалено: {removed}");
                    Ok(())
                }
                other => Err(CoreError::InvalidInput(format!("неизвестное действие: {other}"))),
            }
        }
        "records" | "rs" => {
            // `records` - все записи; `records <pid>` - только из папки.
            let filter = args.first().and_then(|a| a.parse::<u32>().ok());
            print_records(vault, filter);
            Ok(())
        }
        "record" | "rec" => {
            let Some(action) = args.first() else {
                return Err(CoreError::InvalidInput("нужно: add|set|rm".into()));
            };
            // Хвост после action-слова: <id> <поле> <значение> …
            let rest = &args[1..];
            match *action {
                "add" => {
                    let (pid, title) = parse_id_and_title(rest)?;
                    let record = vault.add_record(pid, &title)?;
                    println!("запись #{} «{title}» создана", record.id);
                    Ok(())
                }
                "set" | "edit" => {
                    let id = parse_one_id(rest)?;
                    // Минимум три слова: id, поле, значение (значение может
                    // содержать пробелы - берём остаток целиком).
                    if rest.len() < 3 {
                        return Err(CoreError::InvalidInput(
                            "нужно: set <id> <поле> <значение>".into(),
                        ));
                    }
                    let field = rest[1];
                    let value = rest[2..].join(" ");
                    let patch = match field {
                        "title" => RecordPatch { title: Some(value), ..Default::default() },
                        "login" => RecordPatch { login: Some(value), ..Default::default() },
                        "password" => RecordPatch { password: Some(value), ..Default::default() },
                        "url" => RecordPatch { url: Some(value), ..Default::default() },
                        // Символы-разделители парсятся лояльно: none/tab/enter.
                        "after-login" => RecordPatch {
                            after_login: Some(TrailingSymbol::parse(&value)?),
                            ..Default::default()
                        },
                        "after-password" => RecordPatch {
                            after_password: Some(TrailingSymbol::parse(&value)?),
                            ..Default::default()
                        },
                        "after-url" => RecordPatch {
                            after_url: Some(TrailingSymbol::parse(&value)?),
                            ..Default::default()
                        },
                        other => {
                            return Err(CoreError::InvalidInput(format!("неизвестное поле: {other}")))
                        }
                    };
                    let updated = vault.update_record(id, patch)?;
                    println!("запись #{} обновлена: «{}»", updated.id, updated.title);
                    Ok(())
                }
                "rm" | "remove" | "del" => {
                    let id = parse_one_id(args)?;
                    vault.remove_record(id)?;
                    println!("запись #{id} удалена");
                    Ok(())
                }
                other => Err(CoreError::InvalidInput(format!("неизвестное действие: {other}"))),
            }
        }
        "gen" | "generate" => {
            // Короткая форма: `gen 20 --no-digits` - те же опции, что в CLI.
            let mut opts = GeneratorOptions::default();
            let mut length = opts.length;
            for arg in args {
                if let Ok(value) = arg.parse::<usize>() {
                    length = value;
                } else {
                    match *arg {
                        "--no-lower" => opts.lower = false,
                        "--no-upper" => opts.upper = false,
                        "--no-digits" => opts.digits = false,
                        "--no-symbols" => opts.symbols = false,
                        "--exclude-ambiguous" => opts.exclude_ambiguous = true,
                        other => {
                            return Err(CoreError::InvalidInput(format!("неизвестный флаг: {other}")))
                        }
                    }
                }
            }
            opts.length = length; // границы проверит ядро
            let value = generate(&opts)?;
            println!("{value}");
            Ok(())
        }
        "strength" => {
            let value = args.join(" ");
            if value.is_empty() {
                return Err(CoreError::InvalidInput("нужен пароль".into()));
            }
            let report = strength(&value);
            println!(
                "длина {}, энтропия {:.1} бит, вердикт {}",
                report.length,
                report.entropy_bits,
                report.verdict.as_str()
            );
            Ok(())
        }
        "save" => match (file, password) {
            (Some(path), Some(pw)) => {
                save_vault(vault, path, pw)?;
                println!("Сохранено: {}", path.display());
                Ok(())
            }
            _ => Err(
                CoreError::InvalidInput("нет файла/пароля для сохранения - используйте save-as".into())
            ),
        },
        "save-as" => {
            let Some(path) = args.first() else {
                return Err(CoreError::InvalidInput("нужен путь файла".into()));
            };
            // Пароль нового файла может отличаться - спрашиваем.
            let pw = read_password(None, "Пароль нового файла: ")?;
            save_vault(vault, Path::new(path), &pw)?;
            println!("Сохранено: {path}");
            Ok(())
        }
        "save-native" => {
            let Some(path) = args.first() else {
                return Err(CoreError::InvalidInput("нужен путь файла".into()));
            };
            // Пароль нативного файла может отличаться - спрашиваем.
            let pw = read_password(None, "Пароль нативного файла: ")?;
            export_native(vault, Path::new(path), &pw)?;
            println!("Экспорт готов (нативный формат): {path}");
            Ok(())
        }
        other => Err(CoreError::InvalidInput(format!("неизвестная команда: {other}"))),
    }
}

// ----- вывод

/// Печатает папки деревом по link'ам `pid` (0 - корень).
fn print_group_tree(vault: &Vault, parent: u32, depth: usize) {
    for group in vault.groups_in(parent) {
        let indent = "  ".repeat(depth);
        println!("{indent}#{} «{}»", group.id, group.title);
        // Рекурсия вглубь: порядок детей стабилен (BTreeMap по id).
        print_group_tree(vault, group.id, depth + 1);
    }
}

/// Печатает записи: пароль открытым текстом (тестовый режим).
fn print_records(vault: &Vault, pid: Option<u32>) {
    let rows: Vec<&Record> = match pid {
        Some(pid) => vault.records_in(pid),
        None => vault.records().collect(),
    };
    if rows.is_empty() {
        println!("Записей нет.");
        return;
    }
    for record in rows {
        println!(
            "#{:<4} в #{:<4} «{}» | login={} | pwd={} | url={} | sym={}/{}/{}",
            record.id,
            record.pid,
            record.title,
            record.login,
            record.password,
            record.url,
            record.after_login.to_wire(),
            record.after_password.to_wire(),
            record.after_url.to_wire()
        );
    }
}

// ----- парсеры

/// Ровно один аргумент - числовой id.
fn parse_one_id(args: &[&str]) -> Result<u32, CoreError> {
    match args.first() {
        Some(value) => value
            .parse()
            .map_err(|_| CoreError::InvalidInput(format!("ожидался id: {value}"))),
        None => Err(CoreError::InvalidInput("ожидался id".into())),
    }
}

/// `<id|pid>` + заголовок (остальные слова склеиваются, пробелы сохраняются).
fn parse_id_and_title(args: &[&str]) -> Result<(u32, String), CoreError> {
    let id = parse_one_id(args)?;
    let title = args.get(1..).map(|rest| rest.join(" ")).unwrap_or_default();
    if title.trim().is_empty() {
        return Err(CoreError::InvalidInput("пустой заголовок".into()));
    }
    Ok((id, title))
}