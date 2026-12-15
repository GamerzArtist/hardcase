#[cfg(test)]
mod visual_tests {
    use super::*;
    #[test]
    fn the_orbit_cannot_clip_the_target() {
        for b in [
            [505., 356., 171., 46.],
            [0., 500., 10., 39.],
            [936., 0., 24., 36.],
            [0., 0., 960., 540.],
        ] {
            let lens = scene::focus_uv(b, 2.68);
            assert!(
                lens.left() >= 0.
                    && lens.top() >= 0.
                    && lens.right() <= 1.001
                    && lens.bottom() <= 1.001
            );
            assert!(lens.expand(0.0001).contains(p(b[0] / 960., b[1] / 540.)));
            assert!(lens
                .expand(0.0001)
                .contains(p((b[0] + b[2]) / 960., (b[1] + b[3]) / 540.)));
        }
    }
    #[test]
    fn tabs_preserve_the_active_draft_and_result() {
        let d = std::env::temp_dir().join(format!("hardcase-draft-{}", std::process::id()));
        let ctx = Context::default();
        let mut h = App::new(&ctx, d);
        h.expected = "My unsaved text".into();
        h.selected = "My selection".into();
        h.act(&ctx, Act::Area(true));
        assert!(h.reports);
        h.act(&ctx, Act::Area(false));
        assert!(!h.reports);
        assert_eq!(h.expected, "My unsaved text");
        assert_eq!(h.selected, "My selection");
    }
}

#[cfg(test)]
mod profile_render {
    use super::*;
    #[test]
    #[ignore]
    fn warm_frames() {
        let folder = PathBuf::from(
            std::env::var_os("TEST_RECEIPTS").expect("set the path of a synthetic test history"),
        );
        let mut runtime = Runtime::new(folder);
        for kind in ["home", "result", "zoom", "wipe"] {
            if kind == "result" {
                runtime.desk.saved(&runtime.ctx, 0);
                assert_eq!(runtime.desk.page == Page::Result, true);
            }
            if kind == "zoom" {
                runtime.desk.act(&runtime.ctx, Act::Zoom);
            }
            if kind == "wipe" {
                runtime.desk.act(&runtime.ctx, Act::Tab(View::Difference));
            }
            for _ in 0..2 {
                runtime.frame(1360, 840, vec![], Modifiers::default());
            }
            let t = Instant::now();
            for _ in 0..10 {
                runtime.frame(1360, 840, vec![], Modifiers::default());
                std::hint::black_box(&runtime.cpu.buf);
            }
            println!("bench {kind}: {:.1}ms", t.elapsed().as_secs_f32() * 100.);
        }
    }
}
#[cfg(all(test, feature = "rehearsal"))]
mod reachable_reports {
    use super::*;
    #[test]
    #[ignore] // Requires six real, caller-supplied offline receipts, not fabricated data.
    fn reopen_beyond_the_fifth() {
        let root = PathBuf::from(std::env::var_os("PAGING_RECEIPTS").expect("six real receipts"));
        let mut app = Runtime::new(root.clone());
        assert!(app.desk.history_total > 5);
        fn click(rt: &mut Runtime, name: &str) {
            let draw = |r: &mut Runtime, v| r.frame(1120, 714, v, Modifiers::default());
            draw(rt, vec![]);
            draw(rt, vec![]);
            let at = rt
                .desk
                .controls
                .get(name)
                .expect("control on screen")
                .center();
            assert!(at.y < 650. && at.x < 1120., "outside the viewport");
            draw(rt, vec![Event::PointerMoved(at)]);
            draw(rt, vec![click_event(at, true)]);
            draw(rt, vec![click_event(at, false)]);
            draw(rt, vec![]);
        }
        click(&mut app, "reports_area");
        assert!(app.desk.reports);
        assert_eq!(app.desk.recent.len(), 5);
        click(&mut app, "older");
        assert_eq!(app.desk.history_page, 1);
        click(&mut app, "saved0");
        let old = app.desk.album.as_ref().unwrap().dir.clone();
        assert_eq!(old, engine::history(&root)[5]);
        assert_eq!(app.desk.history_page, 1);
        click(&mut app, "newer");
        assert_eq!(app.desk.history_page, 0);
        click(&mut app, "saved0");
        let first = app.desk.album.as_ref().unwrap().dir.clone();
        assert_eq!(first, engine::history(&root)[0]);
        assert_ne!(old, first);
    }
}

#[cfg(all(test, feature = "rehearsal"))]
mod guided_navigation {
    use super::*;
    fn click(rt: &mut Runtime, id: &str) {
        let p = rt
            .desk
            .controls
            .get(id)
            .unwrap_or_else(|| panic!("No control {id}"))
            .center();
        assert!(
            p.x > 0. && p.x < 1120. && p.y > 0. && p.y < 714.,
            "Offscreen control {id}"
        );
        rt.frame(
            1120,
            714,
            vec![Event::PointerMoved(p)],
            Modifiers::default(),
        );
        rt.frame(1120, 714, vec![click_event(p, true)], Modifiers::default());
        rt.frame(1120, 714, vec![click_event(p, false)], Modifiers::default());
        rt.frame(1120, 714, vec![], Modifiers::default());
    }
    fn settle(rt: &mut Runtime) {
        let start = Instant::now();
        while rt.desk.worker.is_some() {
            assert!(start.elapsed().as_secs() < 45, "Check timed out");
            std::thread::sleep(Duration::from_millis(40));
            rt.frame(1120, 714, vec![], Modifiers::default());
        }
        rt.frame(1120, 714, vec![], Modifiers::default());
        assert!(rt.desk.error.is_empty(), "{}", rt.desk.error);
    }
    #[test]
    fn edit_and_undo_respect_the_chosen_branch() {
        let d = std::env::temp_dir().join(format!(
            "hardcase-undo-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let mut rt = Runtime::new(d.clone());
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/parallax/before.html");
        rt.desk.start(Input::Own(path), false);
        settle(&mut rt);
        let source = rt.desk.album.as_ref().unwrap().rec.source.clone();
        let click_named = |r: &mut Runtime, wanted: &str| {
            let idx = r
                .desk
                .album
                .as_ref()
                .unwrap()
                .rec
                .choices
                .iter()
                .position(|c| c.label == wanted)
                .unwrap();
            click(r, &format!("button{idx}"));
            assert_eq!(r.desk.selected, wanted);
            click(r, "append");
            settle(r);
        };
        click_named(&mut rt, "Southern sky");
        click_named(&mut rt, "Nearest first");
        assert!(rt
            .desk
            .album
            .as_ref()
            .unwrap()
            .rec
            .choices
            .iter()
            .any(|c| c.label == "Open Aria 434"));
        click(&mut rt, "undo");
        settle(&mut rt);
        assert_eq!(
            rt.desk.album.as_ref().unwrap().rec.prefix(),
            ["Southern sky"]
        );
        click(&mut rt, "undo_to_0");
        settle(&mut rt);
        assert!(rt.desk.album.as_ref().unwrap().rec.prefix().is_empty());
        click_named(&mut rt, "Northern sky");
        click_named(&mut rt, "Brightest first");
        click_named(&mut rt, "Open Atla 63");
        let rec = &rt.desk.album.as_ref().unwrap().rec;
        assert_eq!(
            rec.prefix(),
            ["Northern sky", "Brightest first", "Open Atla 63"]
        );
        assert!(rec.choices.iter().any(|c| c.label == "Pin for tonight"));
        assert_eq!(rec.source, source);
        let idx = rec
            .choices
            .iter()
            .position(|c| c.label == "Pin for tonight")
            .unwrap();
        click(&mut rt, &format!("button{idx}"));
        assert!(!rt.desk.controls.contains_key("append"));
        assert!(rt.desk.controls.contains_key("entry"));
        click(&mut rt, "entry");
        rt.frame(
            1120,
            714,
            vec![Event::Text("Atla 63 pinned".into())],
            Modifiers::default(),
        );
        settle(&mut rt);
        assert_eq!(rt.desk.expected, "Atla 63 pinned");
        if let Some(dir) = std::env::var_os("NARROW_PROOF") {
            rt.cpu
                .save(&PathBuf::from(dir).join("01-branch-draft.png"))
                .unwrap();
        }
        click(&mut rt, "reports_area");
        assert!(rt.desk.reports && engine::history(&d).is_empty());
        click(&mut rt, "check_area");
        settle(&mut rt);
        assert_eq!(rt.desk.expected, "Atla 63 pinned");
        click(&mut rt, "run");
        settle(&mut rt);
        assert!(!rt.desk.album.as_ref().unwrap().rec.passed());
        assert_eq!(rt.desk.frame, 5);
        assert_eq!(rt.desk.last_frame(), 5);
        if let Some(dir) = std::env::var_os("NARROW_PROOF") {
            rt.cpu
                .save(&PathBuf::from(dir).join("02-path.png"))
                .unwrap();
        }
        for n in 0..6 {
            click(&mut rt, &format!("step{n}"));
            assert_eq!(rt.desk.frame, n);
        }
        click(&mut rt, "tab2");
        settle(&mut rt);
        if let Some(dir) = std::env::var_os("NARROW_PROOF") {
            rt.cpu
                .save(&PathBuf::from(dir).join("03-evidence.png"))
                .unwrap();
        }
        assert_eq!(engine::history(&d).len(), 1);
        let mut fresh = Runtime::new(d.clone());
        settle(&mut fresh);
        click(&mut fresh, "reports_area");
        settle(&mut fresh);
        assert_eq!(fresh.desk.last_frame(), 5);
        assert_eq!(fresh.desk.frame, 5);
        assert_eq!(fresh.desk.expected, "Atla 63 pinned");
        assert!(fresh.desk.target.is_none() && !fresh.desk.controls.contains_key("rerun"));
    }
}
