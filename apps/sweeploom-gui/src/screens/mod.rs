//! One module per primary surface.

mod advisories;
mod ai;
mod ai_rows;
mod browser;
mod browser_later;
mod browser_state;
mod browser_tabs;
mod browser_tree_detail;
mod browser_trees;
mod disk_map;
mod disk_map_layout;
mod disk_map_paint;
mod explorer_actions;
mod explorer_cells;
mod explorer_chips;
mod explorer_cols;
pub(crate) mod explorer_filter;
mod explorer_flat;
mod explorer_rows;
mod explorer_summary;
mod explorer_table;
mod explorer_toolbar;
mod history;
mod history_board;
mod history_rows;
mod network;
mod network_tabs;
mod overview;
mod project_facts;
mod project_rows;
mod projects;
mod review;
mod session_actions;
mod session_board;
mod session_detail;
mod session_fills;
mod session_git;
mod session_inspect;
mod session_label;
mod session_lookup;
mod session_members;
mod session_members_table;
mod session_memory;
mod session_observe;
mod session_plan;
mod session_pressure;
mod session_raw;
mod session_roles;
mod session_rows;
mod session_tabs;
mod sessions;
mod sessions_tabs;
mod settings;
mod settings_about;
mod settings_tabs;
mod settings_vault;
#[path = "../cleanup_ios_session.rs"]
mod simulator;
mod storage;
mod vault;
mod vault_clip;
mod vault_logins;
mod vault_tabs;
mod vault_work;

pub use advisories::{AdvisoryState, ui_advisories};
pub use ai::ui_ai;
pub use ai_rows::AiGroup;
pub use browser::ui_browser;
pub use browser_state::BrowserUi;
#[cfg(debug_assertions)]
pub(crate) use explorer_rows::path_key;
#[cfg(test)]
pub(crate) use explorer_table::{apply_toggle, lines as explorer_lines_for_tests, toggle_for};
pub use history::{HistoryView, ui_history};
pub(crate) use history_board::HistoryBoard;
pub use network::ui_network;
pub use overview::ui_overview;
pub(crate) use project_rows::ProjectCard;
pub use project_rows::ProjectGroup;
pub use projects::ui_projects;
pub(crate) use review::review_bytes;
pub use review::ui_review;
pub(crate) use session_board::SessionBoard;
pub use sessions::ui_sessions;
pub use settings::ui_settings;
pub(crate) use settings_vault::settings_vault;
pub use storage::ui_storage;
pub use vault::ui_vault;
pub(crate) use vault_clip::ClipHold;
pub(crate) use vault_tabs::{vault_pick_tab, vault_top_tabs};
pub use vault_work::VaultScreen;
#[allow(unused_imports)]
pub(crate) use {
    browser::{pick_tab as browser_pick_tab, top_tabs as browser_top_tabs},
    browser_state::BrowserPane,
    history::{pick_tab as history_pick_tab, top_tabs as history_top_tabs},
    network_tabs::{pick_tab as network_pick_tab, top_tabs as network_top_tabs},
    session_actions::apply_stop,
    session_inspect::{
        draw as draw_session_overview, draw_frozen as draw_session_frozen, head as session_head,
    },
    sessions_tabs::{pick_tab as sessions_pick_tab, top_tabs as sessions_top_tabs},
    settings_tabs::{pick_tab as settings_pick_tab, top_tabs as settings_top_tabs},
    vault_work::{LockReason, UnreadableKind, VaultFake, VaultStatus},
};

#[cfg(test)]
mod history_board_tests;
#[cfg(test)]
mod history_rows_tests;
#[cfg(test)]
mod project_rows_tests;
#[cfg(test)]
mod session_board_tests;
#[cfg(test)]
mod session_rows_tests;
