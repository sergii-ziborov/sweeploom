//! Test probe: where the flows table drew each cell in its last pass, so a
//! test can click a row without guessing the layout.

use eframe::egui::{Context, Id, Rect};

use super::flow_history::FlowKey;
use super::flow_rows::FlowCol;

/// One drawn row: its flow and the rect of each cell.
pub(super) type Cells = Vec<(FlowKey, Vec<(FlowCol, Rect)>)>;

#[derive(Clone, Default)]
struct Pass {
    nr: u64,
    rows: Cells,
}

/// Note one drawn row of `table`.
pub(super) fn record(ctx: Context, table: &str, key: FlowKey, cells: &[(FlowCol, Rect)]) {
    let id = Id::new(("flows-probe", table));
    let nr = ctx.cumulative_pass_nr();
    ctx.data_mut(|data| {
        let pass = data.get_temp_mut_or_default::<Pass>(id);
        if pass.nr != nr {
            pass.nr = nr;
            pass.rows.clear();
        }
        pass.rows.push((key, cells.to_vec()));
    });
}

/// The rows of the last pass, top to bottom.
pub(super) fn rows(ctx: &Context, table: &str) -> Cells {
    let id = Id::new(("flows-probe", table));
    ctx.data(|data| data.get_temp::<Pass>(id))
        .map(|pass| pass.rows)
        .unwrap_or_default()
}

/// The centre of the `col` cell of one row.
pub(super) fn cell(cells: &[(FlowCol, Rect)], col: FlowCol) -> Rect {
    cells
        .iter()
        .find(|(found, _)| *found == col)
        .map(|(_, rect)| *rect)
        .expect("the column is shown")
}
