use super::*;

fn p() -> Uuid {
    Uuid::from_u128(1)
}

/// Default workspace of the tests.
fn w() -> WorkspaceId {
    Uuid::from_u128(100)
}

fn w2() -> WorkspaceId {
    Uuid::from_u128(200)
}

fn saved(u: &str, pinned: bool, active: bool) -> SavedTab {
    SavedTab {
        workspace: w(),
        profile: p(),
        group: None,
        url: u.into(),
        title: u.into(),
        favicon: None,
        pinned,
        active,
        split: None,
    }
}

fn strip(n: usize) -> (TabStrip, Vec<TabId>) {
    let mut s = TabStrip::new(w());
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
    let mut s = TabStrip::new(w());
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
    let mut s = TabStrip::new(w());
    let blank = s.open(p(), "", Placement::End, true);
    s.open(p(), "https://a/", Placement::End, true);
    let (saved, _, _) = s.session();
    assert_eq!(saved.len(), 1);
    assert!(saved[0].active);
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
    s.move_to(ids[0], 0, None);
    assert_eq!(order(&s)[2], ids[0], "an unpinned tab cannot move into the pinned group");
    s.move_to(ids[3], 10, None);
    assert_eq!(order(&s)[1], ids[3], "a pinned tab cannot leave the pinned group by moving");
    s.move_to(ids[3], 0, None);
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
    s.move_to(ids[0], 3, None);
    assert_eq!(order(&s), vec![ids[1], ids[2], ids[3], ids[0]]);
    s.move_to(ids[0], 1, None);
    assert_eq!(order(&s), vec![ids[1], ids[0], ids[2], ids[3]]);
    assert!(!s.move_to(999, 0, None));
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
    let mut s = TabStrip::restore(
        w(),
        vec![saved("https://a/", false, false), saved("https://b/", true, false), saved("https://c/", false, true)],
        vec![],
        vec![],
    );
    assert_eq!(s.tabs()[0].url, "https://b/", "pinned first even if the saved order was damaged");
    assert_eq!(s.active_tab().unwrap().url, "https://c/");
    assert!(s.tabs().iter().all(|t| t.view.is_none()));
    let ops = s.plan(4, false);
    assert_eq!(ops.len(), 1);
    assert!(matches!(&ops[0], Op::Create { url, visible: true, .. } if url == "https://c/"));
}

#[test]
fn restore_without_active_flag_falls_back_to_first() {
    let s = TabStrip::restore(w(), vec![saved("https://a/", false, false)], vec![], vec![]);
    assert_eq!(s.active_tab().unwrap().url, "https://a/");
    assert_eq!(TabStrip::restore(w(), vec![], vec![], vec![]).active(), None);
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
    let mut s = TabStrip::new(w());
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

// ---- workspaces (D-017) ----

fn in_ws(s: &TabStrip, ws: WorkspaceId) -> Vec<TabId> {
    s.workspace_tabs(ws).iter().map(|t| t.id).collect()
}

#[test]
fn workspaces_keep_their_own_tabs_active_and_numbers() {
    let (mut s, a) = strip(2);
    assert_eq!(s.switch_workspace(w2()), None, "a new workspace has no tabs yet");
    let b0 = s.open(p(), "https://b0/", Placement::End, true);
    let b1 = s.open(p(), "https://b1/", Placement::End, true);
    assert_eq!(in_ws(&s, w2()), vec![b0, b1]);
    assert_eq!(s.visible().len(), 2);
    assert_eq!(s.select_number(1), Some(b0), "numbers count inside the current workspace");
    assert_eq!(s.cycle(true), Some(b1));
    assert_eq!(s.cycle(true), Some(b0), "cycling wraps inside the workspace");

    assert_eq!(s.switch_workspace(w()), Some(a[1]), "the old workspace remembers its active tab");
    assert_eq!(s.active(), Some(a[1]));
    assert_eq!(s.active_in(w2()), Some(b0));

    // Activating a tab of another workspace (tab search) switches to it.
    s.activate(b1);
    assert_eq!(s.current(), w2());
    assert_eq!(s.active(), Some(b1));
}

#[test]
fn plan_shows_only_the_current_workspace() {
    let (mut s, a) = strip(1);
    let mut v = 0;
    run(&mut s, 4, false, &mut v); // a0 → view 1
    s.switch_workspace(w2());
    let b = s.open(p(), "https://b/", Placement::End, true);
    let ops = run(&mut s, 4, false, &mut v);
    assert_eq!(ops[0], Op::Hide(1));
    assert!(matches!(ops[1], Op::Create { tab, .. } if tab == b));
    s.switch_workspace(w());
    assert_eq!(run(&mut s, 4, false, &mut v), vec![Op::Hide(2), Op::Show(1)]);
    assert_eq!(s.active(), Some(a[0]));
}

#[test]
fn move_to_workspace_keeps_the_view_and_fixes_both_actives() {
    let (mut s, a) = strip(3);
    let mut v = 0;
    run(&mut s, 4, false, &mut v); // a2 active with view 1
    assert!(s.move_to_workspace(a[2], w2()));
    assert_eq!(in_ws(&s, w()), vec![a[0], a[1]]);
    assert_eq!(s.active(), Some(a[1]), "source workspace picks the neighbour");
    assert_eq!(s.active_in(w2()), Some(a[2]), "an empty target makes the moved tab its active one");
    assert_eq!(s.get(a[2]).unwrap().view, Some(1), "same profile: the page survives");
    let ops = run(&mut s, 4, false, &mut v);
    assert_eq!(ops[0], Op::Hide(1));
}

#[test]
fn remove_workspace_closes_its_tabs_without_closed_stack() {
    let (mut s, _) = strip(1);
    let mut v = 0;
    s.switch_workspace(w2());
    s.open(p(), "https://b/", Placement::End, true);
    run(&mut s, 4, false, &mut v);
    let b = s.active().unwrap();
    let c = s.open(p(), "https://closed/", Placement::End, true);
    s.close(c);
    s.switch_workspace(w());
    s.remove_workspace(w2());
    assert!(s.get(b).is_none());
    assert!(s.tabs().iter().all(|t| t.workspace == w()));
    assert_eq!(s.plan(4, false).first(), Some(&Op::Close(1)));
    s.switch_workspace(w2());
    assert!(!s.can_reopen(), "closed tabs of a removed workspace are forgotten");
}

#[test]
fn reopen_is_per_workspace() {
    let (mut s, a) = strip(2);
    s.close(a[0]);
    s.switch_workspace(w2());
    s.open(p(), "https://b/", Placement::End, true);
    assert!(!s.can_reopen(), "nothing was closed in this workspace");
    s.switch_workspace(w());
    let r = s.reopen_closed().unwrap();
    assert_eq!(s.get(r).unwrap().url, "https://t0.example/");
    assert_eq!(s.index_of(r), Some(0));
}

#[test]
fn links_open_in_the_openers_workspace_even_in_background() {
    let (mut s, a) = strip(1);
    s.switch_workspace(w2());
    s.open(p(), "https://b/", Placement::End, true);
    // A page of the hidden workspace opens a popup.
    let child = s.open(p(), "https://child/", Placement::AfterOpener(a[0]), true);
    assert_eq!(s.get(child).unwrap().workspace, w());
    assert_eq!(s.current(), w2(), "the user stays where they are");
    assert_eq!(in_ws(&s, w()), vec![a[0], child]);
}

// ---- groups ----

#[test]
fn group_members_are_pulled_together_where_the_first_was() {
    let (mut s, a) = strip(5);
    let g = s.create_group(&[a[1], a[3]], "Praca", "#3fb68b").unwrap();
    assert_eq!(order(&s), vec![a[0], a[1], a[3], a[2], a[4]]);
    assert_eq!(s.group(g).unwrap().name, "Praca");
    assert!(s.tabs().iter().filter(|t| t.group == Some(g)).count() == 2);
}

#[test]
fn links_from_a_grouped_tab_join_the_group() {
    let (mut s, a) = strip(3);
    let g = s.create_group(&[a[0]], "G", "#3fb68b").unwrap();
    let child = s.open(p(), "https://child/", Placement::AfterOpener(a[0]), false);
    assert_eq!(s.get(child).unwrap().group, Some(g));
    assert_eq!(order(&s), vec![a[0], child, a[1], a[2]]);
}

#[test]
fn pinned_tabs_never_join_groups() {
    let (mut s, a) = strip(3);
    s.set_pinned(a[0], true);
    assert_eq!(s.create_group(&[a[0]], "G", "#000000"), None);
    let g = s.create_group(&[a[1]], "G", "#000000").unwrap();
    assert!(!s.set_tab_group(a[0], Some(g)));
    s.set_pinned(a[1], true);
    assert!(s.group(g).is_none(), "pinning the last member removes the empty group");
}

#[test]
fn moving_in_and_out_of_groups_keeps_them_contiguous() {
    let (mut s, a) = strip(5);
    let g = s.create_group(&[a[0], a[1]], "G", "#000000").unwrap();
    assert!(s.set_tab_group(a[4], Some(g)));
    assert_eq!(order(&s), vec![a[0], a[1], a[4], a[2], a[3]]);
    assert!(s.set_tab_group(a[0], None));
    assert_eq!(order(&s), vec![a[1], a[4], a[0], a[2], a[3]], "leaving puts the tab right after the group");
    // Dropping an ungrouped tab in the middle of a group without joining it moves it out of the way.
    s.move_to(a[3], 1, None);
    let groups: Vec<Option<GroupId>> = s.tabs().iter().map(|t| t.group).collect();
    let first = groups.iter().position(|x| *x == Some(g)).unwrap();
    let last = groups.iter().rposition(|x| *x == Some(g)).unwrap();
    assert!(groups[first..=last].iter().all(|x| *x == Some(g)), "{groups:?}");
}

#[test]
fn collapsing_the_active_group_moves_activation_out() {
    let (mut s, a) = strip(3);
    let g = s.create_group(&[a[0], a[1]], "G", "#000000").unwrap();
    s.activate(a[1]);
    s.update_group(g, None, None, Some(true));
    assert!(s.group(g).unwrap().collapsed);
    assert_eq!(s.active(), Some(a[2]), "first tab after the group");
    s.activate(a[0]);
    assert!(!s.group(g).unwrap().collapsed, "activating a member expands its group");
}

#[test]
fn a_lone_group_does_not_collapse_over_the_active_tab() {
    let (mut s, a) = strip(1);
    let g = s.create_group(&[a[0]], "G", "#000000").unwrap();
    s.update_group(g, Some("Nowa"), Some("#ffffff"), Some(true));
    let gr = s.group(g).unwrap();
    assert_eq!((gr.name.as_str(), gr.color.as_str(), gr.collapsed), ("Nowa", "#ffffff", false));
}

#[test]
fn ungroup_and_close_group() {
    let (mut s, a) = strip(4);
    let g = s.create_group(&[a[1], a[2]], "G", "#000000").unwrap();
    assert!(s.ungroup(g));
    assert!(s.tabs().iter().all(|t| t.group.is_none()));
    let g = s.create_group(&[a[1], a[2]], "G", "#000000").unwrap();
    s.activate(a[1]);
    assert_eq!(s.close_group(g), Some(a[3]));
    assert_eq!(order(&s), vec![a[0], a[3]]);
    assert!(s.groups().is_empty());
    assert!(s.can_reopen(), "closed group tabs can be reopened one by one");
}

#[test]
fn session_round_trip_with_workspaces_groups_and_closed_tabs() {
    let (mut s, a) = strip(3);
    let g = s.create_group(&[a[1], a[2]], "G", "#3fb68b").unwrap();
    s.activate(a[1]);
    s.switch_workspace(w2());
    let b = s.open(p(), "https://b/", Placement::End, true);
    s.open(p(), "", Placement::End, true); // blank: not saved
    let c = s.open(p(), "https://gone/", Placement::End, true);
    s.close(c);
    let (tabs, groups, closed) = s.session();
    assert_eq!(tabs.len(), 4);
    assert_eq!(groups.len(), 1);
    assert_eq!(closed.len(), 1);

    let r = TabStrip::restore(w2(), tabs, groups, closed);
    assert_eq!(r.current(), w2());
    assert_eq!(r.active_tab().unwrap().url, "https://b/");
    let wa: Vec<&str> = r.workspace_tabs(w()).iter().map(|t| t.url.as_str()).collect();
    assert_eq!(wa, vec!["https://t0.example/", "https://t1.example/", "https://t2.example/"]);
    let active_w = r.active_in(w()).and_then(|id| r.get(id)).unwrap();
    assert_eq!(active_w.url, "https://t1.example/");
    assert_eq!(r.groups()[0].id, g);
    assert_eq!(r.tabs().iter().filter(|t| t.group == Some(g)).count(), 2);
    assert!(r.can_reopen());
    let _ = b;
}

#[test]
fn restore_drops_unknown_groups_and_keeps_groups_contiguous() {
    let g = Uuid::from_u128(9);
    let mut t1 = saved("https://a/", false, true);
    t1.group = Some(g);
    let t2 = saved("https://b/", false, false);
    let mut t3 = saved("https://c/", false, false);
    t3.group = Some(g);
    let mut t4 = saved("https://d/", false, false);
    t4.group = Some(Uuid::from_u128(77)); // no such group
    let group = Group { id: g, workspace: w(), name: "G".into(), color: "#000000".into(), collapsed: false };
    let s = TabStrip::restore(w(), vec![t1, t2, t3, t4], vec![group], vec![]);
    let urls: Vec<&str> = s.tabs().iter().map(|t| t.url.as_str()).collect();
    assert_eq!(urls, vec!["https://a/", "https://c/", "https://b/", "https://d/"]);
    assert_eq!(s.tabs()[3].group, None);
}

#[test]
fn open_at_the_end_of_another_workspace_stays_in_the_background() {
    let (mut s, a) = strip(2);
    let b = s.open(p(), "https://b/", Placement::EndOf(w2()), true);
    assert_eq!(s.current(), w(), "the user stays in the current workspace");
    assert_eq!(s.active(), Some(a[1]));
    assert_eq!(s.active_in(w2()), Some(b), "first tab of the target becomes its active tab");
    let c = s.open(p(), "https://c/", Placement::EndOf(w2()), true);
    assert_eq!(in_ws(&s, w2()), vec![b, c]);
    assert_eq!(s.active_in(w2()), Some(b), "background workspaces keep their active tab");
}

// ---- split view (D-018) ----

#[test]
fn split_pairs_tabs_next_to_each_other_and_focuses_the_right_one() {
    let (mut s, a) = strip(4);
    let r = s.create_split(a[0], Some(a[3])).unwrap();
    assert_eq!(r, a[3]);
    assert_eq!(order(&s), vec![a[0], a[3], a[1], a[2]]);
    assert_eq!(s.active(), Some(a[3]));
    assert_eq!(s.shown_tabs(), vec![a[0], a[3]]);
    assert_eq!((s.pane(a[0]), s.pane(a[3]), s.pane(a[1])), (Pane::Left(500), Pane::Right(500), Pane::Full));
    // Refused: pinned tab, tab already in a split, itself.
    s.set_pinned(a[1], true);
    assert!(s.create_split(a[2], Some(a[1])).is_none());
    assert!(s.create_split(a[2], Some(a[0])).is_none());
    assert!(s.create_split(a[2], Some(a[2])).is_none());
}

#[test]
fn split_with_a_new_blank_tab() {
    let (mut s, a) = strip(2);
    let r = s.create_split(a[0], None).unwrap();
    assert!(s.get(r).unwrap().url.is_empty());
    assert_eq!(order(&s), vec![a[0], r, a[1]]);
    assert_eq!(s.active(), Some(r));
}

#[test]
fn plan_shows_both_halves_and_keeps_them_out_of_the_discard() {
    let (mut s, a) = strip(4);
    let mut v = 0;
    for id in &a {
        s.activate(*id);
        run(&mut s, 4, false, &mut v);
    }
    s.create_split(a[0], Some(a[1]));
    let ops = run(&mut s, 3, false, &mut v);
    // Left (a0) and right (a1) shown; a3 hidden; one of the others discarded to stay within 3 live views.
    let shown: Vec<ViewId> = [a[0], a[1]].iter().filter_map(|t| s.get(*t).unwrap().view).collect();
    assert_eq!(shown.len(), 2);
    for v in &shown {
        assert!(ops.contains(&Op::Show(*v)) || s.active_tab().unwrap().view == Some(*v));
    }
    assert_eq!(s.live_views().len(), 3);
    // Switching to a tab outside the split hides both halves.
    s.activate(a[3]);
    let ops = run(&mut s, 3, false, &mut v);
    let hides = ops.iter().filter(|o| matches!(o, Op::Hide(_))).count();
    assert_eq!(hides, 2);
    // Coming back to either half shows both again.
    s.activate(a[0]);
    run(&mut s, 3, false, &mut v);
    assert_eq!(s.shown_tabs(), vec![a[0], a[1]]);
    assert!(s.get(a[0]).unwrap().view.is_some() && s.get(a[1]).unwrap().view.is_some());
}

#[test]
fn focus_moves_only_inside_the_shown_split() {
    let (mut s, a) = strip(3);
    s.create_split(a[0], Some(a[1]));
    assert!(s.focus(a[0]));
    assert_eq!(s.active(), Some(a[0]));
    assert!(!s.focus(a[2]), "a hidden tab cannot take focus");
    assert_eq!(s.active(), Some(a[0]));
}

#[test]
fn closing_pinning_or_moving_a_half_ends_the_split() {
    let (mut s, a) = strip(4);
    s.create_split(a[0], Some(a[1]));
    s.close(a[1]);
    assert!(s.splits().is_empty());
    assert_eq!(s.active(), Some(a[0]), "closing the focused half focuses the other half");

    s.create_split(a[2], Some(a[3]));
    s.set_pinned(a[2], true);
    assert!(s.splits().is_empty());

    s.create_split(a[0], Some(a[3]));
    s.move_to_workspace(a[3], w2());
    assert!(s.splits().is_empty());
}

#[test]
fn split_moves_and_groups_as_a_unit() {
    let (mut s, a) = strip(4);
    s.create_split(a[0], Some(a[1]));
    // Dragging either half moves the pair.
    assert!(s.move_to(a[1], 2, None));
    assert_eq!(order(&s), vec![a[2], a[3], a[0], a[1]], "index 2 of the list without the pair");
    let g = s.create_group(&[a[1]], "G", "#3fb68b").unwrap();
    assert_eq!((s.get(a[0]).unwrap().group, s.get(a[1]).unwrap().group), (Some(g), Some(g)));
    s.set_tab_group(a[1], None);
    assert_eq!((s.get(a[0]).unwrap().group, s.get(a[1]).unwrap().group), (None, None));
}

#[test]
fn split_ratio_is_clamped_and_persisted() {
    let (mut s, a) = strip(3);
    s.create_split(a[1], Some(a[2]));
    assert!(s.set_split_ratio(a[2], 950));
    assert_eq!(s.split_of(a[1]).unwrap().ratio, SPLIT_MAX);
    s.set_split_ratio(a[1], 300);
    let (saved, groups, closed) = s.session();
    assert_eq!(saved.iter().map(|t| t.split).collect::<Vec<_>>(), vec![None, Some(300), None]);
    let r = TabStrip::restore(w(), saved, groups, closed);
    let ids: Vec<TabId> = r.tabs().iter().map(|t| t.id).collect();
    assert_eq!(r.splits(), &[Split { left: ids[1], right: ids[2], ratio: 300 }]);
    assert_eq!(r.shown_tabs(), vec![ids[1], ids[2]], "the right half was active");
}

#[test]
fn split_with_a_blank_right_tab_is_not_saved() {
    let (mut s, a) = strip(1);
    s.create_split(a[0], None);
    let (saved, ..) = s.session();
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0].split, None);
}
