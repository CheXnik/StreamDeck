// ================================================ // СЕКРЕТЫ ПЛАГИНОВ
// Пароли и ключи плагинов (поля secret в их настройках, sd.secrets) и токены входа OAuth - в Связке ключей macOS
// (Credential Manager на Windows), а не в config.json. Служба - local.streamdeck.host.plugin.<id>, учётная запись -
// ключ поля (токены входа - oauth:<ключ>), как в ../../sdk/PLUGINS.md, «Inside the app».
// Пишут и читают их и программа (окно: «Сохранить», «Войти»), и процесс плагина (sd.secrets, sd.oauth.token):
// это один и тот же подписанный файл программы, поэтому Связка ключей не спрашивает разрешения у второго.
// В тестах - память процесса: настоящую Связку ключей тесты не трогают
type R<T = ()> = Result<T, String>;

/// Служба в Связке ключей для плагина
pub fn service(plugin: &str) -> String {
    format!("local.streamdeck.host.plugin.{plugin}")
}

/// Учётная запись токенов входа поля oauth с этим ключом
pub fn oauth_account(key: &str) -> String {
    format!("oauth:{key}")
}

/// Значение или None, если его нет
pub fn get(plugin: &str, account: &str) -> R<Option<String>> {
    imp::get(&service(plugin), account)
}

pub fn set(plugin: &str, account: &str, value: &str) -> R {
    imp::set(&service(plugin), account, value)
}

/// Удалить; нет такого - не ошибка
pub fn delete(plugin: &str, account: &str) -> R {
    imp::delete(&service(plugin), account)
}

pub fn has(plugin: &str, account: &str) -> bool {
    get(plugin, account).ok().flatten().is_some()
}

#[cfg(all(target_os = "macos", not(test)))]
mod imp {
    use security_framework::passwords;
    const NOT_FOUND: i32 = -25300; // errSecItemNotFound

    pub fn get(service: &str, account: &str) -> super::R<Option<String>> {
        match passwords::get_generic_password(service, account) {
            Ok(b) => Ok(Some(String::from_utf8_lossy(&b).into_owned())),
            Err(e) if e.code() == NOT_FOUND => Ok(None),
            Err(e) => Err(format!("Связка ключей: {e}")),
        }
    }

    pub fn set(service: &str, account: &str, value: &str) -> super::R {
        passwords::set_generic_password(service, account, value.as_bytes()).map_err(|e| format!("Связка ключей: {e}"))
    }

    pub fn delete(service: &str, account: &str) -> super::R {
        match passwords::delete_generic_password(service, account) {
            Err(e) if e.code() != NOT_FOUND => Err(format!("Связка ключей: {e}")),
            _ => Ok(()),
        }
    }
}

// Windows: Credential Manager, общие учётные данные «служба/учётная запись» (как их показывает «Диспетчер учётных данных»)
#[cfg(all(windows, not(test)))]
mod imp {
    use windows::core::PWSTR;
    use windows::Win32::Foundation::{ERROR_NOT_FOUND, FILETIME};
    use windows::Win32::Security::Credentials::{
        CredDeleteW, CredFree, CredReadW, CredWriteW, CREDENTIALW, CRED_FLAGS, CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC,
    };

    fn target(service: &str, account: &str) -> Vec<u16> {
        format!("{service}/{account}").encode_utf16().chain(Some(0)).collect()
    }

    fn not_found(e: &windows::core::Error) -> bool {
        e.code() == ERROR_NOT_FOUND.to_hresult()
    }

    pub fn get(service: &str, account: &str) -> super::R<Option<String>> {
        let t = target(service, account);
        let mut cred: *mut CREDENTIALW = std::ptr::null_mut();
        match unsafe { CredReadW(windows::core::PCWSTR(t.as_ptr()), CRED_TYPE_GENERIC, None, &mut cred) } {
            Err(e) if not_found(&e) => Ok(None),
            Err(e) => Err(format!("Диспетчер учётных данных: {e}")),
            Ok(()) => unsafe {
                let c = &*cred;
                let bytes = std::slice::from_raw_parts(c.CredentialBlob, c.CredentialBlobSize as usize).to_vec();
                CredFree(cred as *const _);
                Ok(Some(String::from_utf8_lossy(&bytes).into_owned()))
            },
        }
    }

    pub fn set(service: &str, account: &str, value: &str) -> super::R {
        let mut t = target(service, account);
        let mut user: Vec<u16> = account.encode_utf16().chain(Some(0)).collect();
        let mut blob = value.as_bytes().to_vec();
        let cred = CREDENTIALW {
            Flags: CRED_FLAGS(0),
            Type: CRED_TYPE_GENERIC,
            TargetName: PWSTR(t.as_mut_ptr()),
            Comment: PWSTR::null(),
            LastWritten: FILETIME::default(),
            CredentialBlobSize: blob.len() as u32,
            CredentialBlob: blob.as_mut_ptr(),
            Persist: CRED_PERSIST_LOCAL_MACHINE,
            AttributeCount: 0,
            Attributes: std::ptr::null_mut(),
            TargetAlias: PWSTR::null(),
            UserName: PWSTR(user.as_mut_ptr()),
        };
        unsafe { CredWriteW(&cred, 0) }.map_err(|e| format!("Диспетчер учётных данных: {e}"))
    }

    pub fn delete(service: &str, account: &str) -> super::R {
        let t = target(service, account);
        match unsafe { CredDeleteW(windows::core::PCWSTR(t.as_ptr()), CRED_TYPE_GENERIC, None) } {
            Err(e) if !not_found(&e) => Err(format!("Диспетчер учётных данных: {e}")),
            _ => Ok(()),
        }
    }
}

// Тесты и прочие ОС: в памяти процесса
#[cfg(any(test, not(any(target_os = "macos", windows))))]
mod imp {
    use std::collections::BTreeMap;
    use std::sync::{Mutex, OnceLock};

    fn store() -> std::sync::MutexGuard<'static, BTreeMap<(String, String), String>> {
        static S: OnceLock<Mutex<BTreeMap<(String, String), String>>> = OnceLock::new();
        S.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn get(service: &str, account: &str) -> super::R<Option<String>> {
        Ok(store().get(&(service.to_string(), account.to_string())).cloned())
    }

    pub fn set(service: &str, account: &str, value: &str) -> super::R {
        store().insert((service.to_string(), account.to_string()), value.to_string());
        Ok(())
    }

    pub fn delete(service: &str, account: &str) -> super::R {
        store().remove(&(service.to_string(), account.to_string()));
        Ok(())
    }
}
