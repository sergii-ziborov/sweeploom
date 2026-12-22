use super::*;

/// A package or app cache folder, offered to the confirmed generated cleanup.
pub(super) fn cache_candidate(item: &Item, index: usize) -> Option<sweeploom_core::Candidate> {
    if item.kind != Kind::Cache || !item.usage.is_some_and(|usage| usage.complete) {
        return None;
    }
    Some(cache_candidate_from(
        item.path.clone()?,
        item.bytes,
        item.usage
            .map_or((0, 0), |usage| (usage.logical_bytes, usage.files)),
        index,
    ))
}

/// The same candidate for a folder of the saved scan. `None` unless the scan read it in full.
pub(crate) fn scanned_cache_candidate(
    node: &sweeploom_storage::DirectoryNode,
    index: usize,
) -> Option<sweeploom_core::Candidate> {
    (!node.incomplete).then(|| {
        cache_candidate_from(
            node.path.clone(),
            Some(node.disk_bytes()),
            (node.logical_bytes, node.files),
            index,
        )
    })
}

/// Path, allocated bytes, (logical bytes, files) and a number make a candidate.
fn cache_candidate_from(
    path: std::path::PathBuf,
    allocated: Option<u64>,
    (logical, files): (u64, u64),
    index: usize,
) -> sweeploom_core::Candidate {
    use sweeploom_core::*;
    Candidate {
        id: CandidateId(900_000 + index as u64),
        kind: CandidateKind::BuildArtifact,
        owner: CandidateOwner::User,
        path,
        logical_bytes: logical,
        allocated_bytes: allocated,
        file_count: files,
        activity: ActivityEvidence::default(),
        safety: SafetyAssessment::review(),
        rebuild: RebuildAssessment::default(),
        deletion: DeletionStrategy::PermanentGenerated,
        evidence: vec![],
        user_policy: UserPolicy::AskEveryTime,
    }
}
pub(super) fn apply_native(
    items: &[Item],
    processes: &[sweeploom_core::ProcessSnapshot],
) -> String {
    let mut done = 0;
    let mut errors = Vec::new();
    for item in items {
        if !valid_id(&item.id)
            && !(item.kind == Kind::Model
                && !item.id.starts_with('-')
                && item.id.chars().all(|ch| {
                    ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.' | ':' | '/')
                }))
        {
            errors.push(format!("Invalid object id: {}", item.id));
            continue;
        }
        let result = match item.kind {
            Kind::Model => models::remove(item),
            Kind::Toolchain => toolchains::remove(item, processes),
            Kind::Image => docker_command(item, &["image", "rm", &item.id]),
            Kind::Container => docker_command(item, &["container", "rm", &item.id]),
            Kind::Volume => docker_command(item, &["volume", "rm", &item.id]),
            Kind::BuildCache => docker_command(
                item,
                &["builder", "prune", "--filter", "until=168h", "--force"],
            ),
            Kind::Device => ios::remove_device(item),
            Kind::SimUnavailable => ios::remove_unavailable(item),
            Kind::SimFiles => ios::remove_files(item, processes),
            Kind::Runtime => ios::list(None).and_then(|value| {
                if parse_devices(&value).iter().any(|device| !device.enabled) {
                    return Err("A simulator is running; stop it before removing a runtime.".into());
                }
                ios::simctl(
                    None,
                    &["runtime", "delete", &item.id],
                    std::time::Duration::from_secs(300),
                )
            }),
            _ => Err("Use file cleanup for this item.".into()),
        };
        match result {
            Ok(_) => done += 1,
            Err(error) => errors.push(format!("{}: {error}", item.name)),
        }
    }
    format!("Cleaned {done} object(s). {}", errors.join("\n"))
}
