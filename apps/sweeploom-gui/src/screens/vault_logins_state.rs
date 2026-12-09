//! Login items on the Vault screen: form state, saving and deleting.
//! Passwords go into the job and the vault only. They are never listed.

use sweeploom_vault::{LoginInput, LoginView, put_login, remove_item};
use zeroize::Zeroizing;

use super::jobs::{finish, session};
use super::{Job, Snap, VaultScreen, clip};

/// Sequence that also presses Enter after the password.
pub(crate) const ENTER_SEQUENCE: &str = "{USERNAME}{TAB}{PASSWORD}{ENTER}";

/// The add and edit form. A stored password is never loaded back into it.
#[derive(Default)]
pub(crate) struct LoginForm {
    pub name: String,
    pub username: String,
    pub password: String,
    /// Match rules separated by commas or spaces.
    pub used_in: String,
    pub press_enter: bool,
    /// Name of the login being edited. Its name stays fixed.
    pub editing: Option<String>,
    /// A typing recipe set elsewhere. Kept unless Enter is ticked.
    custom_sequence: Option<String>,
}

/// Logins listed on the Vault screen, no passwords.
#[derive(Default)]
pub(crate) struct LoginsState {
    pub views: Vec<LoginView>,
    pub form: LoginForm,
    /// Login waiting for a second click to delete.
    pub confirm: Option<String>,
}

/// One save, passed to the worker thread.
pub(super) struct Save {
    name: String,
    username: String,
    password: Zeroizing<String>,
    targets: Vec<String>,
    sequence: Option<String>,
    /// Editing with an empty password field: keep the stored password.
    keep_password: bool,
    /// Editing a login. A new login must not overwrite one with the same name.
    replace: bool,
}

/// Split the "Used in" field on commas and whitespace.
#[must_use]
pub(crate) fn split_targets(text: &str) -> Vec<String> {
    text.split(|ch: char| ch == ',' || ch.is_whitespace())
        .filter(|part| !part.is_empty())
        .map(str::to_owned)
        .collect()
}

impl LoginsState {
    /// Forget everything shown, including a typed password.
    pub(super) fn clear(&mut self) {
        self.views.clear();
        self.form = LoginForm::default();
        self.confirm = None;
    }
}

impl VaultScreen {
    /// Load a login into the form for editing. The password stays blank.
    pub(crate) fn edit_login(&mut self, view: &LoginView) {
        let sequence = view.sequence.as_deref();
        self.logins.form = LoginForm {
            name: view.name.clone(),
            username: view.username.clone(),
            password: String::new(),
            used_in: view.targets.join(" "),
            press_enter: sequence == Some(ENTER_SEQUENCE),
            editing: Some(view.name.clone()),
            custom_sequence: sequence
                .filter(|text| *text != ENTER_SEQUENCE)
                .map(str::to_owned),
        };
    }

    /// Drop the form without saving.
    pub(crate) fn cancel_login_edit(&mut self) {
        self.logins.form = LoginForm::default();
    }

    /// Store the form as a login. An empty password on edit keeps the old one.
    pub(crate) fn save_login(&mut self) {
        let form = &self.logins.form;
        let editing = form.editing.is_some();
        let name = form.name.trim().to_owned();
        if name.is_empty() || (form.password.is_empty() && !editing) {
            self.error = Some("A login needs a name and a password.".to_owned());
            return;
        }
        let sequence = if form.press_enter {
            Some(ENTER_SEQUENCE.to_owned())
        } else {
            form.custom_sequence.clone()
        };
        let save = Save {
            name,
            username: form.username.clone(),
            password: Zeroizing::new(form.password.clone()),
            targets: split_targets(&form.used_in),
            sequence,
            keep_password: editing && form.password.is_empty(),
            replace: editing,
        };
        super::jobs::launch(self, Job::Login(save));
    }

    /// Delete an item of any kind.
    pub(crate) fn remove_item(&mut self, name: &str) {
        let name = name.to_owned();
        super::jobs::launch(self, Job::Remove { name });
    }

    /// Copy one login password to the clipboard.
    pub(crate) fn copy_login(&mut self, name: &str) {
        clip::copy_login(self, name);
    }
}

pub(super) fn save(save: Save) -> sweeploom_vault::Result<Snap> {
    let (folder, dek) = session()?;
    let password = if save.keep_password {
        sweeploom_vault::login(&folder, &dek, &save.name)?.password
    } else {
        save.password
    };
    let input = LoginInput {
        username: save.username,
        password,
        targets: save.targets,
        sequence: save.sequence,
    };
    put_login(&folder, &dek, &save.name, &input, save.replace)?;
    let mut snap = finish("Login stored.", false, false)?;
    snap.clear_login = true;
    Ok(snap)
}

pub(super) fn remove(name: &str) -> sweeploom_vault::Result<Snap> {
    let (folder, dek) = session()?;
    remove_item(&folder, &dek, name)?;
    finish("Item deleted.", false, false)
}

#[cfg(test)]
mod tests {
    use super::split_targets;

    #[test]
    fn targets_split_on_commas_and_spaces() {
        assert_eq!(
            split_targets("app:FortiClient.exe, site:github.com\n  gist "),
            ["app:FortiClient.exe", "site:github.com", "gist"]
        );
        assert!(split_targets(" , ,").is_empty());
    }
}
