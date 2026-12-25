//! Хранилище паролей: иерархия папок и записи.
//!
//! `Vault` - единственный источник правды об объектах в памяти. Все мутации
//! валидируются (существование родителя, запрет удаления корня, каскадное
//! удаление поддеревьев) и возвращают [`CoreError`] вместо паники.
//!
//! Идентификаторы выдаются монотонно (`next_group_id` / `next_record_id`) и
//! не переиспользуются - это исключает путаницу UI после удаления объектов.

use std::collections::BTreeMap;

use crate::error::CoreError;
use crate::models::{Group, Record, TrailingSymbol};

/// Идентификатор корневой папки (закреплён за форматом файла).
pub const ROOT_GROUP_ID: u32 = 1;

/// Хранилище в памяти.
#[derive(Debug, Clone, Default)]
pub struct Vault {
    /// `BTreeMap` даёт стабильный порядок обхода по возрастанию id.
    groups: BTreeMap<u32, Group>,
    records: BTreeMap<u32, Record>,
    next_group_id: u32,
    next_record_id: u32,
}

/// Частичное обновление записи: `None` - поле не трогаем.
///
/// Такой паттерн (patch-структура с `Option`) позволяет RPC-мосту принимать
/// только изменённые поля и не слать лишнего.
#[derive(Debug, Clone, Default)]
pub struct RecordPatch {
    pub title: Option<String>,
    pub login: Option<String>,
    pub password: Option<String>,
    pub url: Option<String>,
    pub after_login: Option<TrailingSymbol>,
    pub after_password: Option<TrailingSymbol>,
    pub after_url: Option<TrailingSymbol>,
}

impl Vault {
    /// Пустое хранилище с корневой папкой.
    pub fn new() -> Self {
        let mut groups = BTreeMap::new();
        groups.insert(
            ROOT_GROUP_ID,
            Group {
                id: ROOT_GROUP_ID,
                pid: 0,
                title: "Root".to_string(),
            },
        );
        Self {
            groups,
            records: BTreeMap::new(),
            next_group_id: ROOT_GROUP_ID + 1,
            next_record_id: 1,
        }
    }

    // ------------------------------------------------------------------ запросы

    pub fn group(&self, id: u32) -> Result<&Group, CoreError> {
        self.groups
            .get(&id)
            .ok_or(CoreError::NotFound { id })
    }

    pub fn record(&self, id: u32) -> Result<&Record, CoreError> {
        self.records
            .get(&id)
            .ok_or(CoreError::NotFound { id })
    }

    pub fn groups(&self) -> impl Iterator<Item = &Group> {
        self.groups.values()
    }

    pub fn records(&self) -> impl Iterator<Item = &Record> {
        self.records.values()
    }

    /// Прямые дети указанной папки (`pid == 0` - корневые папки).
    pub fn groups_in(&self, pid: u32) -> Vec<&Group> {
        self.groups.values().filter(|g| g.pid == pid).collect()
    }

    /// Записи, лежащие непосредственно в папке.
    pub fn records_in(&self, pid: u32) -> Vec<&Record> {
        self.records.values().filter(|r| r.pid == pid).collect()
    }

    // ----------------------------------------------------------------мутации

    /// Создаёт дочернюю папку. Родитель либо корень (`pid == 0`), либо
    /// существующая группа.
    pub fn add_group(&mut self, pid: u32, title: &str) -> Result<Group, CoreError> {
        let title = title.trim();
        if title.is_empty() {
            return Err(CoreError::InvalidInput("group title is empty".into()));
        }
        // Валидируем родителя: для непустого pid группа обязана существовать.
        if pid != 0 {
            self.group(pid)?;
        }
        let id = self.next_group_id;
        self.next_group_id += 1;
        let group = Group {
            id,
            pid,
            title: title.to_string(),
        };
        self.groups.insert(id, group.clone());
        Ok(group)
    }

    /// Переименование папки.
    pub fn rename_group(&mut self, id: u32, title: &str) -> Result<(), CoreError> {
        let title = title.trim();
        if title.is_empty() {
            return Err(CoreError::InvalidInput("group title is empty".into()));
        }
        let group = self.groups.get_mut(&id).ok_or(CoreError::NotFound { id })?;
        group.title = title.to_string();
        Ok(())
    }

    /// Удаляет папку **вместе со всем поддеревом** (группы и записи).
    ///
    /// Возвращает количество удалённых записей - это нужно UI для отчёта.
    pub fn remove_group(&mut self, id: u32) -> Result<u32, CoreError> {
        if id == ROOT_GROUP_ID {
            return Err(CoreError::CannotRemoveRoot);
        }
        self.group(id)?; // проверяем существование

        // Собираем все id поддерева обходом в ширину по link'ам pid.
        let mut subtree = vec![id];
        let mut index = 0;
        while index < subtree.len() {
            let current = subtree[index];
            index += 1;
            for (gid, group) in &self.groups {
                if group.pid == current {
                    subtree.push(*gid);
                }
            }
        }

        // Удаляем записи поддерева.
        let mut removed_records = 0u32;
        self.records.retain(|_, record| {
            let keep = !subtree.contains(&record.pid);
            if !keep {
                removed_records += 1;
            }
            keep
        });

        // Удаляем сами группы.
        self.groups.retain(|gid, _| !subtree.contains(gid));
        Ok(removed_records)
    }

    /// Создаёт пустую запись в указанной папке.
    pub fn add_record(&mut self, pid: u32, title: &str) -> Result<Record, CoreError> {
        let title = title.trim();
        if title.is_empty() {
            return Err(CoreError::InvalidInput("record title is empty".into()));
        }
        // Запись может лежать и в корне (pid == 0), как и папки.
        if pid != 0 {
            self.group(pid)?;
        }
        let id = self.next_record_id;
        self.next_record_id += 1;
        let record = Record {
            id,
            pid,
            title: title.to_string(),
            login: String::new(),
            password: String::new(),
            url: String::new(),
            after_login: TrailingSymbol::default(),
            after_password: TrailingSymbol::default(),
            after_url: TrailingSymbol::default(),
        };
        self.records.insert(id, record.clone());
        Ok(record)
    }

    /// Точечное обновление записи по [`RecordPatch`].
    pub fn update_record(&mut self, id: u32, patch: RecordPatch) -> Result<Record, CoreError> {
        let record = self.records.get_mut(&id).ok_or(CoreError::NotFound { id })?;
        if let Some(title) = patch.title {
            let title = title.trim().to_string();
            if title.is_empty() {
                return Err(CoreError::InvalidInput("record title is empty".into()));
            }
            record.title = title;
        }
        if let Some(login) = patch.login {
            record.login = login;
        }
        if let Some(password) = patch.password {
            record.password = password;
        }
        if let Some(url) = patch.url {
            record.url = url;
        }
        if let Some(symbol) = patch.after_login {
            record.after_login = symbol;
        }
        if let Some(symbol) = patch.after_password {
            record.after_password = symbol;
        }
        if let Some(symbol) = patch.after_url {
            record.after_url = symbol;
        }
        Ok(record.clone())
    }

    pub fn remove_record(&mut self, id: u32) -> Result<(), CoreError> {
        if self.records.remove(&id).is_none() {
            return Err(CoreError::NotFound { id });
        }
        Ok(())
    }

    /// Полная замена содержимого (загрузка из файла или с устройства).
    ///
    /// Дубликаты id отбрасываются, счётчики следующего id выставляются
    /// от максимального встреченного - инвариант «id уникальны» держится
    /// всегда.
    pub fn replace_with(&mut self, groups: Vec<Group>, records: Vec<Record>) {
        self.groups.clear();
        self.records.clear();
        self.next_group_id = 1;
        self.next_record_id = 1;

        for group in groups {
            // Корень всегда принадлежит нам: чиним pid, если приехал мусор.
            let mut group = group;
            if group.id == ROOT_GROUP_ID {
                group.pid = 0;
            }
            let id = group.id;
            if self.groups.insert(id, group).is_some() {
                // дубликат - пропускаем
                continue;
            }
            self.next_group_id = self.next_group_id.max(id + 1);
        }
        // Корня может не быть в файле - гарантируем его наличие.
        self.groups.entry(ROOT_GROUP_ID).or_insert_with(|| Group {
            id: ROOT_GROUP_ID,
            pid: 0,
            title: "Root".to_string(),
        });
        // ВАЖНО: корень вставлен ПОСЛЕ цикла, поэтому счётчик следующего id
        // обязан его учитывать. Иначе при пустом списке next_group_id остался
        // бы равным 1 и первая же новая папка получила бы id=1, затрав
        // (перезаписав) корень - тот самый баг «Root исчезает при создании
        // первой папки».
        self.next_group_id = self.next_group_id.max(ROOT_GROUP_ID + 1);

        for record in records {
            let id = record.id;
            if self.records.insert(id, record).is_some() {
                continue;
            }
            self.next_record_id = self.next_record_id.max(id + 1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_vault_has_root() {
        let vault = Vault::new();
        assert!(vault.group(ROOT_GROUP_ID).is_ok());
        assert_eq!(vault.groups_in(0).len(), 1);
    }

    #[test]
    fn add_group_validates_parent() {
        let mut vault = Vault::new();
        assert!(vault.add_group(999, "x").is_err()); // родителя нет
        let child = vault.add_group(ROOT_GROUP_ID, "Work").unwrap();
        assert!(vault.add_group(child.id, "Inner").is_ok());
        assert!(vault.add_group(ROOT_GROUP_ID, "  ").is_err()); // пустой заголовок
    }

    #[test]
    fn remove_group_cascades() {
        let mut vault = Vault::new();
        let work = vault.add_group(ROOT_GROUP_ID, "Work").unwrap();
        let inner = vault.add_group(work.id, "Secrets").unwrap();
        vault.add_record(work.id, "r1").unwrap();
        vault.add_record(inner.id, "r2").unwrap();
        let removed = vault.remove_group(work.id).unwrap();
        assert_eq!(removed, 2); // обе записи в поддереве
        assert!(vault.group(work.id).is_err());
        assert!(vault.group(inner.id).is_err());
    }

    #[test]
    fn root_cannot_be_removed() {
        let mut vault = Vault::new();
        assert!(matches!(
            vault.remove_group(ROOT_GROUP_ID),
            Err(CoreError::CannotRemoveRoot)
        ));
    }

    #[test]
    fn patch_updates_only_given_fields() {
        let mut vault = Vault::new();
        let record = vault.add_record(ROOT_GROUP_ID, "Site").unwrap();
        let updated = vault
            .update_record(
                record.id,
                RecordPatch {
                    login: Some("admin".into()),
                    password: None,
                    ..Default::default()
                },
            )
            .unwrap();
        assert_eq!(updated.login, "admin");
        assert_eq!(updated.title, "Site");
        assert!(updated.password.is_empty());
    }

    #[test]
    fn replace_with_empty_input_keeps_root_and_counters_safe() {
        // Регрессия: пустой вход не должен ломать id-счётчик - первая
        // добавленная папка обязана получить id=2, а не затравить корень.
        let mut vault = Vault::default();
        vault.replace_with(vec![], vec![]);
        let group = vault.add_group(ROOT_GROUP_ID, "Новая папка").unwrap();
        assert_eq!(group.id, ROOT_GROUP_ID + 1);
        assert!(vault.group(ROOT_GROUP_ID).is_ok());
        assert_eq!(vault.group(ROOT_GROUP_ID).unwrap().title, "Root");
    }

    #[test]
    fn replace_with_deduplicates_and_keeps_root() {
        let mut vault = Vault::new();
        let groups = vec![
            Group { id: 1, pid: 0, title: "Root".into() },
            Group { id: 1, pid: 0, title: "Duplicate".into() },
        ];
        vault.replace_with(groups, vec![]);
        assert_eq!(vault.groups().count(), 1);
        assert_eq!(vault.next_group_id, 2);
    }
}
