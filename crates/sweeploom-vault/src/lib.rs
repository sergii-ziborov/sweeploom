//! Local encrypted vault. The folder holds ciphertext. A token leaves only
//! after a person approves on this machine. A passkey private key never does.
//!
//! Unlocking writes the data key into the app-data session file (mode `0600`).
//! That file is the unlocked state. The vault folder itself stays encrypted.
//! A platform passkey PRF output can unwrap the same data key. Pinned repo
//! files are stored as ciphertext and move only by fast-forward.

#![cfg_attr(not(test), warn(missing_docs))]

mod consent;
mod consent_answer;
mod consent_check;
mod consent_wire;
mod crypto;
mod drive_copy;
mod files;
mod generate;
mod hello_slot;
mod import_csv;
mod items;
mod items_ops;
mod login;
mod passkey;
mod pins;
mod prf_sheet;
mod seal;
mod session;
mod session_v2;
mod snap;
mod snap_plan;
mod snap_tree;
mod store;
mod strength;
mod totp;

pub use consent::{ConsentChannel, Pending, clean_pending, pending, record, submit, wait};
pub use consent_answer::{
    ControlOutcome, ControlRow, decode_ok, decode_rows, encode_ok, encode_rows,
};
pub use consent_check::{MAX_HOST, has_control, shown_host, shown_text, valid_host};
pub use consent_wire::{ControlRequest, GUI_MISSING, WIRE_VERSION};
pub use crypto::KdfParams;
pub use drive_copy::{drive_copy, has_hello};
pub use generate::{GenSpec, WordSpec, generate, passphrase};
pub use hello_slot::{HelloView, bind_hello, hello_slot, unbind_hello, unlock_hello};
pub use import_csv::{ColumnMap, CsvSource, ImportRow, RowStatus, classify, import, parse_csv};
pub use items::{
    Category, Field, FieldKind, FieldMeta, Health, Item, ItemDraft, ItemSummary, PastSecret, Saved,
};
pub use items_ops::{
    Rotated, change_passphrase, check_structure, field_secret, item, purge_item, purge_trash,
    restore_item, save_item, set_favorite, summaries, trash_item, vault_id, verify_opens_bytes,
};
pub use login::{
    Login, LoginInput, LoginView, add_login_target, login, logins, put_login, remove_item,
};
pub use pins::{PinView, SyncBatch, format_report, list_pins, store_pin, sync_pins};
pub use prf_sheet::{PrfOverride, bind_platform_prf, set_prf_override, unlock_platform_prf};
pub use seal::{PlainSeal, SessionSeal};
pub use session::{Layout, default_seal, set_app_data_override, set_default_seal};
pub use session_v2::SessionInfo;
pub use snap::{SyncReport, drain_outbox, enqueue, set_pin, sync_repo};
pub use store::{
    Dek, ItemView, PasskeyCreated, PrfView, UNLOCK_RP, bind_prf, create, create_passkey,
    create_with, items, new_prf_salt, prf_view, put_token, sign_passkey, token, unlock, unlock_prf,
    vault_file,
};
pub use strength::{Strength, strength};
pub use totp::{TotpAlgo, TotpSpec, parse_totp, totp_code, totp_now};

/// Vault error. Decrypt failures share one message.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// No vault file in the folder.
    #[error("vault file is missing")]
    Missing,
    /// Passphrase did not open the vault.
    #[error("passphrase refused")]
    Passphrase,
    /// No unlocked session on this machine.
    #[error("vault is locked")]
    Locked,
    /// Name is not in the vault.
    #[error("unknown item {0}")]
    Unknown(String),
    /// The named item is not a token.
    #[error("item {0} is not a token")]
    NotToken(String),
    /// The named item is not a login.
    #[error("item {0} is not a login")]
    NotLogin(String),
    /// The named item is not a passkey.
    #[error("item {0} is not a passkey")]
    NotPasskey(String),
    /// Name already stored.
    #[error("item already exists")]
    Exists,
    /// Person denied the pending call.
    #[error("approval denied")]
    Denied,
    /// Nobody approved before the wait ended.
    #[error("approval timed out")]
    Timeout,
    /// Caller input or vault bytes are unusable.
    #[error("{0}")]
    Bad(String),
    /// Filesystem failure.
    #[error("{0}")]
    Io(#[from] std::io::Error),
    /// The vault was saved by a newer SweepLoom.
    #[error("This vault was saved by a newer SweepLoom. Update SweepLoom to open it.")]
    Newer,
    /// The item or the file changed since it was read; nothing was written.
    #[error("This item changed elsewhere. Your edits are kept; review and save again.")]
    Changed,
    /// Another SweepLoom process holds the vault lock.
    #[error("The vault is being saved by another SweepLoom process. Try again.")]
    Busy,
    /// The session ran past its idle limit.
    #[error("vault session expired")]
    Expired,
    /// The decrypted body did not parse. Only the position is reported, never the content.
    #[error("vault body format error at line {line}, column {column}")]
    BodyFormat {
        /// Line in the body, 1-based.
        line: usize,
        /// Column in the line, 1-based.
        column: usize,
    },
}

/// Result alias.
pub type Result<T> = std::result::Result<T, Error>;
