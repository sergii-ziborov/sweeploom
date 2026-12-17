use super::*;

#[test]
fn hovering_lists_the_events_of_the_bin_and_materializes_nothing() {
    let mut rig = Rig::new(620.0);
    let bins = rig.bins();
    let alert = bins
        .events
        .iter()
        .position(|event| matches!(event.kind, sweeploom_rewind::EventKind::Alert(_)))
        .expect("the story's Medium alert is on the bar");
    let col = bins
        .cols
        .iter()
        .position(|bin| bin.events.contains(&alert))
        .expect("its column");
    let facts = Facts {
        now: SystemTime::now(),
        total_memory: 32_000_000_000,
        fast_from: None,
        cut_by_cap: None,
        cap_label: "32 MB",
        tray: Default::default(),
    };
    let ms = bins.events[alert].at_ms;
    let shown = card(&bins, (ms, col), &facts);
    assert!(
        shown
            .events
            .iter()
            .any(|(_, text)| text.starts_with("Medium \u{b7} powershell.exe ran")),
        "{:?}",
        shown.events
    );
    assert!(shown.lines.iter().any(|line| line.starts_with("CPU ")));
    assert!(
        shown
            .lines
            .iter()
            .any(|line| line.starts_with("Memory ") && line.contains(" of "))
    );
    assert!(shown.title.contains(" ago"));
    let before = rig.app.rewind.seq;
    let at = Pos2::new(rig.x_at(1.0 - 134.0 / 600.0), rig.y());
    rig.frame(vec![Event::PointerMoved(at)]);
    rig.frame(Vec::new());
    assert_eq!(
        rig.app.rewind.seq, before,
        "hovering asks the worker for nothing"
    );
    assert!(!rig.app.rewind.is_rewound());
}

#[test]
fn out_of_the_window_forward_goes_to_the_oldest_frame_and_back_does_nothing() {
    let mut rig = Rig::new(620.0);
    rewind::pause(&mut rig.app);
    let old = rig.fake.now - Duration::from_secs(3 * 3600);
    if let rewind::Mode::Paused { at, shown_at, .. } = &mut rig.app.rewind.mode {
        *at = old;
        *shown_at = old;
    }
    assert!(rewind::out_of_window(&rig.app));
    let seq = rig.app.rewind.seq;
    let lay = rig.layout();
    rig.click(lay.left[0].center());
    assert_eq!(
        rig.app.rewind.seq, seq,
        "step back is off out of the window"
    );
    rig.click(lay.left[2].center());
    rig.settle();
    let oldest = rewind::oldest(&rig.app).expect("oldest");
    assert_eq!(rewind::shown_at(&rig.app), Some(oldest));
    assert!(!rewind::out_of_window(&rig.app));
}

#[test]
fn releasing_the_pointer_between_motion_events_seeks_to_the_release_position() {
    let mut rig = Rig::new(620.0);
    let start = rig.pos(0.7);
    let middle = rig.pos(0.6);
    let target = rig.pos(0.4);
    let expected = rig.bins().ms_at(0.4);
    rig.press(start);
    rig.move_to(middle);
    rig.release(target);
    rig.settle();
    let shown = sweeploom_rewind::unix_ms(rewind::shown_at(&rig.app).expect("paused"));
    assert!(shown.abs_diff(expected) < 6_000, "{shown} vs {expected}");
}
