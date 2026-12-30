//! Store credentials in the login keychain. Config files only contain references.

use security_framework::passwords::{delete_generic_password, get_generic_password, set_generic_password};

const SERVICE: &str = "local.yamusic-rs";

pub fn seal(name: &str, plain: &str) -> Option<String> {
    set_generic_password(SERVICE, name, plain.as_bytes()).ok()?;
    Some(format!("keychain:{name}"))
}

pub fn open(sealed: &str) -> Option<String> {
    let name = sealed.strip_prefix("keychain:")?;
    String::from_utf8(get_generic_password(SERVICE, name).ok()?).ok()
}

pub fn forget(name: &str) {
    let _ = delete_generic_password(SERVICE, name);
}
