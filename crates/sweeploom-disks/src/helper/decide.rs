//! The helper's own decision, before anything is touched. Pure: the caller hands in a
//! fresh snapshot, the clock and (for Resize) the exact bounds Windows reported.

use crate::model::{Disk, DiskSnapshot, Partition};
use crate::model_more::Analysis;
use crate::model_ops::{Block, OpKind, Rule};
use crate::model_plan::{OpRequest, Plan};
use crate::protocol::{self, exit};
use crate::{fingerprint, plan};

/// A request that passed every check, with what it acts on as the helper read it.
#[derive(Clone, Debug, PartialEq)]
pub struct Prepared {
    /// The request as the GUI sent it.
    pub request: OpRequest,
    /// The target disk in the helper's fresh read.
    pub disk: Disk,
    /// The target partition, when the operation has one.
    pub part: Option<Partition>,
    /// The plan rebuilt from the fresh read.
    pub plan: Plan,
    /// Every disk of the fresh read, for guards that look beyond the target.
    pub disks: Vec<Disk>,
}

fn refused(rule: Rule, text: impl Into<String>) -> Block {
    Block {
        rule,
        text: text.into(),
    }
}

/// The exit code for a refusal: 4 when the layout changed, else 3.
#[must_use]
pub fn exit_for(block: &Block) -> i32 {
    if block.rule == Rule::LayoutChanged {
        exit::CHANGED
    } else {
        exit::BLOCKED
    }
}

/// Re-check `request` against the helper's own read: format and age, the layout
/// fingerprint, the target by `(disk.unique, extent)`, the safety table, the parameters,
/// the typed token and the bounds. Any failure is a refusal; nothing has run yet.
pub fn decide(
    request: &OpRequest,
    snapshot: &DiskSnapshot,
    now_ms: u64,
    analysis: Option<&Analysis>,
) -> Result<Prepared, Block> {
    protocol::validate(request)
        .and_then(|()| protocol::check_time(request, now_ms))
        .map_err(|error| refused(Rule::Unsupported, format!("Refused: {error}")))?;
    let disk = plan::find_disk(&snapshot.disks, &request.target.disk).ok_or_else(|| {
        refused(
            Rule::LayoutChanged,
            "The disk is gone or changed; nothing was done.",
        )
    })?;
    if fingerprint::of_disk(disk) != request.fingerprint {
        return Err(refused(
            Rule::LayoutChanged,
            "The disk layout changed; nothing was done.",
        ));
    }
    let plan = plan::plan(snapshot, &request.op, &request.target, analysis)?;
    if plan.op != request.op {
        return Err(refused(
            Rule::Unsupported,
            "The request does not match a valid plan; nothing was done.",
        ));
    }
    if let Some(failure) = plan::first_failure(&plan) {
        return Err(failure);
    }
    if let Some(token) = &plan.token
        && !plan::token_matches(token, &request.token)
    {
        return Err(refused(
            Rule::BadToken,
            format!("The typed text does not match {token}; nothing was done."),
        ));
    }
    let part = match request.op {
        OpKind::Analyze | OpKind::NewVolume { .. } | OpKind::Clone { .. } => None,
        _ => disk
            .partitions
            .iter()
            .find(|p| p.extent == request.target.extent)
            .cloned(),
    };
    Ok(Prepared {
        request: request.clone(),
        disk: disk.clone(),
        part,
        plan,
        disks: snapshot.disks.clone(),
    })
}
