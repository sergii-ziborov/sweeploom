//! `vault login-put` and `vault rm`. The password comes from stdin, never argv.

use sweeploom_vault::{LoginInput, put_login, remove_item};
use zeroize::Zeroizing;

use super::{open_session, read_secret};

/// `login-put <name> <username> [target...]`.
pub(super) fn put(args: &[String]) -> sweeploom_vault::Result<()> {
    let (Some(name), Some(username)) = (args.first(), args.get(1)) else {
        return Err(sweeploom_vault::Error::Bad(
            "usage: vault login-put <name> <username> [target...]".to_owned(),
        ));
    };
    let (folder, dek) = open_session()?;
    let input = LoginInput {
        username: username.clone(),
        password: Zeroizing::new(read_secret()),
        targets: args[2..].to_vec(),
        sequence: None,
    };
    put_login(&folder, &dek, name, &input, true)?;
    println!("login stored");
    Ok(())
}

/// `rm <name>` for any item kind.
pub(super) fn rm(name: Option<&String>) -> sweeploom_vault::Result<()> {
    let name = name.ok_or_else(|| sweeploom_vault::Error::Bad("name required".to_owned()))?;
    let (folder, dek) = open_session()?;
    remove_item(&folder, &dek, name)?;
    println!("removed {name}");
    Ok(())
}
