<p align="center">
  <img src="ui/AraPM.Desktop/Assets/ara-transparent.png" alt="Ara Password Manager" width="160">
</p>

<h1 align="center">Ara Password Manager</h1>

Менеджер паролей с поддержкой аппаратного устройства «Crypto Kakadu».
Хранит записи в зашифрованном файле `.kkd`.

<p align="center">
  <b>⬇️ Скачать: <a href="https://github.com/milovidovartur/Ara-password-manager/releases">Releases -> AraPM-Setup.exe</a></b>
</p>

## Технологии

- **Rust** — ядро: хранилище, шифрование (AES-256), генератор паролей,
  драйвер устройства (COM-порт, 115200 8N1)
- **C# / .NET + Avalonia** — кроссплатформенный интерфейс
- Ядро и UI общаются через изолированный процесс-мост (JSON-RPC) —
  пароли не попадают в память интерфейса

## Сборка из исходников

Нужны Rust toolchain и .NET SDK:

```powershell
.\scripts\build.ps1          # полная сборка
.\installer\build.ps1        # + установщик (Inno Setup)
```
