<p align="center">
  <img src="ui/AraPM.Desktop/Assets/ara-transparent.png" alt="Ara Password Manager" width="160">
</p>

<h1 align="center">Ara Password Manager</h1>

Менеджер паролей с поддержкой аппаратного устройства «Crypto Kakadu».
Хранит записи в зашифрованном файле `.kkd`.

<p align="center">
  <b>⬇️ Скачать: <a href="https://github.com/ArturKaktus/Ara-password-manager/releases">Releases</a></b>
</p>

## Технологии

- **Rust** — ядро: хранилище, шифрование (AES-256), генератор паролей,
  драйвер устройства (COM-порт, 115200 8N1)
- **C# / .NET + Avalonia** — кроссплатформенный интерфейс
- Ядро и UI общаются через изолированный процесс-мост (JSON-RPC) —
  пароли не попадают в память интерфейса

## Сборка из исходников

[Сборщики под разные системы](https://github.com/ArturKaktus/Ara-password-manager/blob/master/installer/README.md)
