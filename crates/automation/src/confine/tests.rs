use super::*;
use serde_json::json;

/// `<tmp>/<name>-<pid>/{media,out,elsewhere}`, resolved.
fn dirs(name: &str) -> (PathBuf, PathBuf, PathBuf, PathBuf) {
    let base = std::env::temp_dir().join(format!("fc-confine-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    for d in ["media", "out", "elsewhere"] {
        std::fs::create_dir_all(base.join(d)).unwrap();
    }
    let base = base.canonicalize().unwrap();
    (base.join("media"), base.join("out"), base.join("elsewhere"), base)
}

fn s(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

#[test]
fn reads_and_writes_only_inside_their_roots() {
    let (media, out, elsewhere, base) = dirs("rw");
    let c = Confinement::new(std::slice::from_ref(&media), std::slice::from_ref(&out)).unwrap();
    // reading: the read and the write roots
    assert!(c.check_command("file.import", &json!({"paths": [s(&media.join("a.mov")), s(&out.join("b.wav"))]})).is_ok());
    let e = c.check_command("file.import", &json!({"paths": [s(&elsewhere.join("c.mov"))]})).unwrap_err();
    assert!(e.contains("cannot read") && e.contains("outside") && e.contains(&s(&media)), "{e}");
    // writing: the write roots only
    assert!(c.check_command("file.exportMedia", &json!({"path": s(&out.join("x.mp4")), "format": "h264"})).is_ok());
    assert!(c.check_command("file.exportMedia", &json!({"path": s(&media.join("x.mp4"))})).unwrap_err().contains("cannot write"));
    assert!(c.check_command("file.saveAs", &json!({"path": s(&elsewhere.join("p.fcproj"))})).is_err());
    // `..`, relative paths, and an absolute path hidden in any other parameter
    assert!(c.check_command("file.open", &json!({"path": format!("{}/../elsewhere/p.fcproj", s(&media))})).is_err());
    assert!(c.check_command("file.open", &json!({"path": "p.fcproj"})).is_err());
    assert!(c.check_command("effects.setParam", &json!({"clip": 1, "param": "lut", "value": s(&elsewhere.join("x.cube"))})).is_err());
    assert!(c.check_command("prefs.set", &json!({"key": "autoSave.folder", "value": s(&media)})).is_err(), "prefs paths are writes");
    // commands with no files pass
    assert!(c.check_command("timeline.razor", &json!({"seconds": 3})).is_ok());
    let _ = std::fs::remove_dir_all(base);
}

#[cfg(unix)]
#[test]
fn a_symbolic_link_out_of_a_root_is_outside_it() {
    let (media, out, elsewhere, base) = dirs("link");
    std::os::unix::fs::symlink(&elsewhere, out.join("escape")).unwrap();
    let c = Confinement::new(&[media], std::slice::from_ref(&out)).unwrap();
    let e = c.check(&s(&out.join("escape/new.mp4")), Access::Write).unwrap_err();
    assert!(e.contains("outside"), "{e}");
    let _ = std::fs::remove_dir_all(base);
}

#[test]
fn default_outputs_implicit_writes_and_other_programs() {
    let (media, out, elsewhere, base) = dirs("implicit");
    let c = Confinement::new(&[media], std::slice::from_ref(&out)).unwrap();
    // an export or proxies with no destination would write to a default place
    assert!(c.check_command("file.exportMedia", &json!({"format": "h264"})).unwrap_err().contains("give `path`"));
    assert!(c.check_command("media.createProxies", &json!({"items": [1]})).unwrap_err().contains("destination"));
    // Save without a path writes the project's own file: looked up, then checked
    assert_eq!(c.check_command("file.save", &json!({})).unwrap(), Some(Lookup::ProjectFile));
    assert!(c.check_lookup(Lookup::ProjectFile, &json!({"path": s(&out.join("p.fcproj"))})).is_ok());
    assert!(c.check_lookup(Lookup::ProjectFile, &json!({"path": s(&elsewhere.join("p.fcproj"))})).is_err());
    assert!(c.check_lookup(Lookup::ProjectFile, &json!({"path": null})).unwrap_err().contains("no file yet"));
    assert_eq!(c.check_command("export.queue.start", &json!({})).unwrap(), Some(Lookup::QueueOutputs));
    assert!(c.check_lookup(Lookup::QueueOutputs, &json!({"items": [{"path": s(&elsewhere.join("q.mov"))}]})).is_err());
    // running another program, opening the Finder, preview renders to the scratch folders
    for id in ["link.configure", "file.reveal", "sequence.renderInToOut"] {
        assert!(c.check_command(id, &json!({})).unwrap_err().contains("not available"), "{id}");
    }
    assert!(c.check_command("media.makeOffline", &json!({"items": [1], "deleteFiles": true})).is_err());
    let _ = std::fs::remove_dir_all(base);
}

#[test]
fn control_calls_are_checked_like_commands() {
    let (media, out, elsewhere, base) = dirs("control");
    let c = Confinement::new(&[media], std::slice::from_ref(&out)).unwrap();
    let inner = json!({"command": "file.saveAs", "params": {"path": s(&elsewhere.join("p.fcproj"))}});
    assert!(c.check_control("engine.execute", &inner).is_err(), "engine.execute through ui_control");
    assert!(c.check_control("ui.screenshot", &json!({"path": s(&elsewhere.join("s.png"))})).is_err());
    assert!(c.check_control("ui.screenshot", &json!({"path": s(&out.join("s.png"))})).is_ok());
    assert!(c.check_control("ui.click", &json!({"id": "tools.Razor"})).is_ok());
    let _ = std::fs::remove_dir_all(base);
}

#[test]
fn roots_must_be_existing_folders() {
    let (media, _, _, base) = dirs("roots");
    assert!(Confinement::new(&[base.join("missing")], &[]).unwrap_err().contains("missing"));
    std::fs::write(media.join("f.txt"), b"x").unwrap();
    assert!(Confinement::new(&[media.join("f.txt")], &[]).unwrap_err().contains("not a folder"));
    let _ = std::fs::remove_dir_all(base);
}
