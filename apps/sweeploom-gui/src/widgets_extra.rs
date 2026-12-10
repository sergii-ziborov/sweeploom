//! Shared widget families of Add-on M0, declared here so `widgets.rs` needs two lines:
//! `cells` (grids), `series` (time charts) and `modal` (metric modal tokens).

#[path = "widgets_cells.rs"]
pub mod cells;
#[path = "widgets_modal.rs"]
pub mod modal;
#[path = "widgets_series.rs"]
pub mod series;
