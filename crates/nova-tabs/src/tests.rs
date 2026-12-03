use super::*;

fn p() -> Uuid {
    Uuid::from_u128(1)
}

fn strip(n: usize) -> (TabStrip, Vec<TabId>) {
    let mut s = TabStrip::new();
    let ids = (0..n).map(|i| s.open(p(), &format!("https://t{i}.example/"), Placement::End, true)).collect();
    (s, ids)
}

fn order(s: &TabStrip) -> Vec<TabId> {
    s.tabs().iter().map(|t| t.id).collect()
}

/// Executes a plan like the app does, inventing view ids.
fn run(s: &mut TabStrip, max_live: usize, hide: bool, next_view: &mut ViewId) -> Vec<Op> {
    let ops = s.plan(max_live, hide);
    for op in &ops {
        if let Op::Create { tab, visible, .. } = op {
            *next_view += 1;
            s.created(*tab, *next_view, *visible);
        }
    }
    ops
}

#[test]
fn open_at_end_and_after_opener_with_siblings() {
    let (mut s, ids) = strip(3);
    s.activate(ids[0]);
    let a = s.open(p(), "https://a/", Placement::AfterOpener(ids[0]), false);
    let b = s.open(p(), "https://b/", Placement::AfterOpener(ids[0]), false);
    assert_eq!(order(&s), vec![ids[0], a, b, ids[1], ids[2]], "children keep opening order after the opener");
    assert_eq!(s.active(), Some(ids[0]), "background open keeps the active tab");
    let c = s.open(p(), "", Placement::End, true);
    assert_eq!(*order(&s).last().unwrap(), c);
    assert_eq!(s.active(), Some(c));
}

#[test]
fn first_tab_is_always_activated() {
    let mut s = TabStrip::new();
    let a = s.open(p(), "https://a/", Placement::End, false);
    assert_eq!(s.active(), Some(a));
}

#[test]
fn close_returns_to_opener_until_user_switches() {
    let (mut s, ids) = strip(3);
    s.activate(ids[0]);
    let child = s.open(p(), "https://c/", Placement::AfterOpener(ids[0]), true);
    assert_eq!(s.close(child), Some(ids[0]), "closing a fresh child goes back to its opener");

    let child = s.open(p(), "https://c/", Placement::AfterOpener(ids[0]), true);
    s.activate(ids[2]);
    s.activate(child);
    assert_eq!(s.close(child), Some(ids[1]), "after switching away, closing picks the right neighbour");
}

#[test]
fn close_picks_right_then_left_neighbour() {
    let (mut s, ids) = strip(3);
    s.activate(ids[1]);
    assert_eq!(s.close(ids[1]), Some(ids[2]));
    assert_eq!(s.close(ids[2]), Some(ids[0]));
    assert_eq!(s.close(ids[0]), None);
    assert!(s.tabs().is_empty());
}

#[test]
fn closing_inactive_tab_keeps_active() {
    let (mut s, ids) = strip(3);
    assert_eq!(s.close(ids[0]), Some(ids[2]));
}

#[test]
fn reopen_restores_position_and_content() {
    let (mut s, ids) = strip(3);
    s.get_mut(ids[1]).unwrap().title = "One".into();
    s.close(ids[1]);
    let r = s.reopen_closed().unwrap();
    assert_eq!(s.index_of(r), Some(1));
    assert_eq!(s.get(r).unwrap().title, "One");
    assert_eq!(s.active(), Some(r));
    assert!(!s.can_reopen());
    assert_eq!(s.reopen_closed(), None);
}

#[test]
fn blank_tabs_are_not_kept_in_closed_stack_or_session() {
    let mut s = TabStrip::new();
    let blank = s.open(p(), "", Placement::End, true);
    s.open(p(), "https://a/", Placement::End, true);
    let (saved, active) = s.session();
    assert_eq!(saved.len(), 1);
    assert_eq!(active, Some(0));
    s.close(blank);
    assert!(!s.can_reopen());
}

#[test]
fn closed_stack_is_bounded() {
    let (mut s, ids) = strip(CLOSED_STACK + 5);
    for id in ids {
        s.close(id);
    }
    let mut n = 0;
    while s.reopen_closed().is_some() {
        n += 1;
    }
    assert_eq!(n, CLOSED_STACK);
}

#[test]
fn pinned_tabs_stay_first() {
    let (mut s, ids) = strip(4);
    s.set_pinned(ids[2], true);
    s.set_pinned(ids[3], true);
    assert_eq!(order(&s), vec![ids[2], ids[3], ids[0], ids[1]]);
    s.move_to(ids[0], 0);
    assert_eq!(order(&s)[2], ids[0], "an unpinned tab cannot move into the pinned group");
    s.move_to(ids[3], 10);
    assert_eq!(order(&s)[1], ids[3], "a pinned tab cannot leave the pinned group by moving");
    s.move_to(ids[3], 0);
    assert_eq!(order(&s), vec![ids[3], ids[2], ids[0], ids[1]]);
    s.set_pinned(ids[3], false);
    assert_eq!(order(&s), vec![ids[2], ids[3], ids[0], ids[1]], "unpinned goes to the start of the others");
    s.activate(ids[2]);
    let child = s.open(p(), "https://c/", Placement::AfterOpener(ids[2]), false);
    assert_eq!(
        s.index_of(child),
        Some(1).max(Some(s.pinned_count())),
        "children of a pinned tab land after the pinned group"
    );
    assert!(!s.get(child).unwrap().pinned);
}

#[test]
fn move_reorders() {
    let (mut s, ids) = strip(4);
    s.move_to(ids[0], 3);
    assert_eq!(order(&s), vec![ids[1], ids[2], ids[3], ids[0]]);
    s.move_to(ids[0], 1);
    assert_eq!(order(&s), vec![ids[1], ids[0], ids[2], ids[3]]);
    assert!(!s.move_to(999, 0));
}

#[test]
fn cycle_and_numbers() {
    let (mut s, ids) = strip(3);
    assert_eq!(s.cycle(true), Some(ids[0]), "wraps forward");
    assert_eq!(s.cycle(false), Some(ids[2]), "wraps backward");
    assert_eq!(s.select_number(2), Some(ids[1]));
    assert_eq!(s.select_number(9), None);
    assert_eq!(s.select_number(0), None);
    assert_eq!(s.select_last(), Some(ids[2]));
}

#[test]
fn restore_is_lazy_and_only_active_loads() {
    let saved = |u: &str, pinned| SavedTab { profile: p(), url: u.into(), title: u.into(), favicon: None, pinned };
    let mut s = TabStrip::restore(
        vec![saved("https://a/", false), saved("https://b/", true), saved("https://c/", false)],
        Some(2),
    );
    assert_eq!(s.tabs()[0].url, "https://b/", "pinned first even if the saved order was damaged");
    assert_eq!(s.active_tab().unwrap().url, "https://c/");
    assert!(s.tabs().iter().all(|t| t.view.is_none()));
    let ops = s.plan(4, false);
    assert_eq!(ops.len(), 1);
    assert!(matches!(&ops[0], Op::Create { url, visible: true, .. } if url == "https://c/"));
}

#[test]
fn restore_with_bad_active_index_falls_back_to_first() {
    let t = SavedTab { profile: p(), url: "https://a/".into(), title: String::new(), favicon: None, pinned: false };
    let s = TabStrip::restore(vec![t], Some(7));
    assert_eq!(s.active_tab().unwrap().url, "https://a/");
    assert_eq!(TabStrip::restore(vec![], Some(0)).active(), None);
}

#[test]
fn plan_switching_hides_old_shows_new_and_creates_lazily() {
    let (mut s, ids) = strip(3);
    let mut v = 0;
    let ops = run(&mut s, 4, false, &mut v);
    assert_eq!(ops, vec![Op::Create { tab: ids[2], profile: p(), url: "https://t2.example/".into(), visible: true }]);
    assert!(run(&mut s, 4, false, &mut v).is_empty(), "plan is idempotent");

    s.activate(ids[0]);
    let ops = run(&mut s, 4, false, &mut v);
    assert_eq!(ops[0], Op::Hide(1));
    assert!(matches!(ops[1], Op::Create { tab, visible: true, .. } if tab == ids[0]));

    s.activate(ids[2]);
    assert_eq!(run(&mut s, 4, false, &mut v), vec![Op::Hide(2), Op::Show(1)], "existing view is reused");
}

#[test]
fn plan_discards_least_recently_used_beyond_budget() {
    let (mut s, ids) = strip(4);
    let mut v = 0;
    for id in &ids {
        s.activate(*id);
        run(&mut s, 3, false, &mut v);
    }
    // Views: t0=1, t1=2, t2=3, t3=4 (active). Budget 3 → t0 (least recent) discarded when t3 got its view.
    let live = s.live_views();
    assert_eq!(live.len(), 3);
    assert!(!live.contains_key(&ids[0]));
    // Reactivating the discarded tab recreates it and discards the next least recent (t1).
    s.activate(ids[0]);
    let ops = run(&mut s, 3, false, &mut v);
    assert!(ops.contains(&Op::Close(2)), "{ops:?}");
    assert!(ops.iter().any(|o| matches!(o, Op::Create { tab, .. } if *tab == ids[0])));
}

#[test]
fn plan_hide_all_for_overlays() {
    let (mut s, _) = strip(1);
    let mut v = 0;
    run(&mut s, 4, false, &mut v);
    assert_eq!(run(&mut s, 4, true, &mut v), vec![Op::Hide(1)]);
    assert_eq!(run(&mut s, 4, true, &mut v), vec![]);
    assert_eq!(run(&mut s, 4, false, &mut v), vec![Op::Show(1)]);
}

#[test]
fn plan_closes_views_of_closed_tabs_and_late_views() {
    let (mut s, ids) = strip(2);
    let mut v = 0;
    run(&mut s, 4, false, &mut v);
    s.close(ids[1]);
    let ops = run(&mut s, 4, false, &mut v);
    assert_eq!(ops[0], Op::Close(1));
    // A view that finishes creation after its tab was closed is closed too.
    s.attach_view(999, 77);
    assert_eq!(s.plan(4, false), vec![Op::Close(77)]);
}

#[test]
fn blank_active_tab_creates_no_view_until_it_has_a_url() {
    let mut s = TabStrip::new();
    let t = s.open(p(), "", Placement::End, true);
    assert!(s.plan(4, false).is_empty());
    s.get_mut(t).unwrap().url = "https://a/".into();
    assert!(matches!(s.plan(4, false)[0], Op::Create { .. }));
}

#[test]
fn detached_view_is_recreated_on_next_plan() {
    let (mut s, ids) = strip(1);
    let mut v = 0;
    run(&mut s, 4, false, &mut v);
    assert_eq!(s.detach_view(1), Some(ids[0]));
    assert!(matches!(run(&mut s, 4, false, &mut v)[0], Op::Create { .. }));
}
