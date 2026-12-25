//! Криптография файла хранилища `.kkd`.
//!
//! Формат единственный: AES-256-ECB + PKCS#7, ключ - SHA-256(password),
//! содержимое - UTF-8 JSON `{ "groups": [...], "records": [...] }`
//! в схеме нативного менеджера (`name`, символы `NONE/TAB/ENTER`).
//! Такой .kkd открывается оригинальной программой «Crypto Kakadu».

use std::fs;
use std::path::Path;

// AES-256: «честный» AES-ECB + PKCS#7 собран из поблочного API crate
// `cipher` (у `aes` нет режима ECB).
use aes::Aes256;
use cipher::{block_padding::Pkcs7, BlockDecrypt, BlockEncrypt, KeyInit};
use sha2::{Digest, Sha256};

use crate::error::CoreError;

const KEY_LEN: usize = 32;

/// Шифрует `plaintext` паролем и атомарно записывает в `path`.
pub fn export_to_file(path: &Path, plaintext: &[u8], password: &str) -> Result<(), CoreError> {
    let mut key = [0u8; KEY_LEN];
    key.copy_from_slice(&Sha256::digest(password.as_bytes()));

    let cipher = Aes256::new_from_slice(&key)
        .map_err(|e| CoreError::Crypto(format!("cipher init: {e}")))?;
    // Поблочно-совместимо со стандартными реализациями AES-ECB.
    let ciphertext = cipher.encrypt_padded_vec::<Pkcs7>(plaintext);

    // Атомарная запись: tmp-файл в той же директории, затем rename.
    let tmp = tmp_path(path);
    write_atomic(&tmp, path, &ciphertext)?;
    Ok(())
}

/// Читает и расшифровывает .kkd: ключ = SHA-256(password),
/// AES-256-ECB, PKCS#7. Невалидный padding (например, при чужом
/// пароле) детектируется и превращается в `DecryptFailed`.
pub fn decrypt_file(path: &Path, password: &str) -> Result<Vec<u8>, CoreError> {
    let bytes = fs::read(path)?;
    if bytes.is_empty() || !bytes.len().is_multiple_of(16) {
        return Err(CoreError::DecryptFailed);
    }
    let mut key = [0u8; KEY_LEN];
    key.copy_from_slice(&Sha256::digest(password.as_bytes()));

    let cipher = Aes256::new_from_slice(&key)
        .map_err(|e| CoreError::Crypto(format!("cipher init: {e}")))?;
    let plaintext = cipher
        .decrypt_padded_vec::<Pkcs7>(&bytes)
        .map_err(|_| CoreError::DecryptFailed)?;

    // Содержимое - UTF-8 JSON; проверяем, что это действительно JSON.
    let text = String::from_utf8(plaintext.clone()).map_err(|_| CoreError::DecryptFailed)?;
    serde_json::from_str::<serde_json::Value>(&text).map_err(|_| CoreError::DecryptFailed)?;
    Ok(plaintext)
}

fn tmp_path(path: &Path) -> std::path::PathBuf {
    let mut name = path.file_name().map(|n| n.to_os_string()).unwrap_or_default();
    name.push(".tmp");
    path.with_file_name(name)
}

/// Пишет данные во временный файл и атомарно подменяет им целевой.
fn write_atomic(tmp: &Path, target: &Path, data: &[u8]) -> Result<(), CoreError> {
    fs::write(tmp, data)?;
    fs::rename(tmp, target)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::env;

    fn temp_file(name: &str) -> std::path::PathBuf {
        let mut path = env::temp_dir();
        path.push(format!("ara_crypto_test_{name}_{}.kkd", std::process::id()));
        path
    }

    #[test]
    fn file_roundtrip() {
        let path = temp_file("roundtrip");
        let json = br#"{"groups":[{"id":1,"pid":0,"name":"Root"}],"records":[]}"#;
        let password = "test-pass";

        export_to_file(&path, json, password).unwrap();
        let bytes = fs::read(&path).unwrap();
        assert!(bytes.len().is_multiple_of(16));

        let decrypted = decrypt_file(&path, password).unwrap();
        assert_eq!(decrypted, json.to_vec());
        // Чужой пароль не подходит.
        assert!(decrypt_file(&path, "bad-pass").is_err());
        fs::remove_file(&path).ok();
    }

    #[test]
    fn native_program_file_is_readable() {
        // Схема нативного менеджера: JSON с полями `name` и
        // заглавными символами NONE/TAB/ENTER.
        use crate::models::{Group, Record, TrailingSymbol};

        let path = temp_file("native_schema");
        let json = br#"{"groups":[{"id":1,"pid":0,"name":"Root"}],"records":[{"id":1,"pid":1,"name":"Site","login":"user","password":"secret","url":"https://example.com","loginSymbol":"NONE","passwordSymbol":"TAB","urlSymbol":"ENTER"}]}"#;
        let password = "native-pass";

        let mut key = [0u8; 32];
        key.copy_from_slice(&Sha256::digest(password.as_bytes()));
        let encryptor = Aes256::new_from_slice(&key).unwrap();
        let ciphertext = encryptor.encrypt_padded_vec::<Pkcs7>(json);
        fs::write(&path, &ciphertext).unwrap();

        // Расшифровываем так же, как это делает CLI, и разбираем схему.
        let decrypted = decrypt_file(&path, password).unwrap();

        #[derive(serde::Deserialize)]
        struct File {
            groups: Vec<Group>,
            records: Vec<Record>,
        }
        let file: File = serde_json::from_slice(&decrypted).unwrap();
        assert_eq!(file.groups.len(), 1);
        assert_eq!(file.groups[0].title, "Root");
        assert_eq!(file.records.len(), 1);
        assert_eq!(file.records[0].title, "Site");
        assert_eq!(file.records[0].after_login, TrailingSymbol::None);
        assert_eq!(file.records[0].after_password, TrailingSymbol::Tab);
        assert_eq!(file.records[0].after_url, TrailingSymbol::Enter);
        fs::remove_file(&path).ok();
    }
}
