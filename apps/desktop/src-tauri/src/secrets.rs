//! API keys in the OS keychain (macOS Keychain, Windows Credential Manager, Secret Service).
//! Keys never go to project files, logs, settings.json or the webview.

const SERVICE: &str = "com.l2techlabs.l10nkit";

fn entry(profile_id: &str) -> Result<keyring::Entry, String> {
    keyring::Entry::new(SERVICE, &format!("ai-profile:{profile_id}"))
        .map_err(|e| format!("keychain unavailable: {e}"))
}

pub fn set_key(profile_id: &str, key: &str) -> Result<(), String> {
    entry(profile_id)?
        .set_password(key)
        .map_err(|e| format!("could not save the key: {e}"))
}

/// The key, or `None` when none is stored.
pub fn get_key(profile_id: &str) -> Result<Option<String>, String> {
    match entry(profile_id)?.get_password() {
        Ok(k) => Ok(Some(k)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(e) => Err(format!("could not read the key: {e}")),
    }
}

pub fn delete_key(profile_id: &str) -> Result<(), String> {
    match entry(profile_id)?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(e) => Err(format!("could not delete the key: {e}")),
    }
}
