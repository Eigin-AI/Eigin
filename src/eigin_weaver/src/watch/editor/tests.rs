use super::*;

#[test]
fn a_branch_shaped_checkout_suffix_is_ambiguous_even_when_pinned() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("project (main)");
    std::fs::create_dir_all(root.join(".git")).unwrap();
    std::fs::write(root.join(".git/HEAD"), "ref: refs/heads/topic\n").unwrap();
    let edge = "─".repeat(32);
    let editor = format!(
        "{edge}\n{}\n{edge}\n{} (topic)\n(sub)\nOps > Ops",
        " ".repeat(32),
        root.display()
    );
    assert!(!blank(editor.as_bytes(), &root));
}

#[test]
fn only_a_complete_empty_editor_qualifies() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    std::fs::create_dir(root.join(".git")).unwrap();
    std::fs::write(root.join(".git/HEAD"), "ref: refs/heads/feature/x\n").unwrap();
    let edge = "─".repeat(32);
    let empty = " ".repeat(32);
    let valid = format!(
        "{edge}\n{empty}\n{edge}\n{} (feature/x)\nprovider/model (api)\nOps > Ops",
        root.display()
    );
    assert!(blank(valid.as_bytes(), root));
    assert!(blank(format!("\x1b[32m{valid}\x1b[0m").as_bytes(), root));
    for bad in [
        format!("\x1b]title{valid}"),
        format!("{valid}\x1b["),
        valid.replace("provider/model (api)", "Allow (y/n)"),
        valid.replace("provider/model (api)", "(y/n)"),
        valid.replace("provider/model (api)", "yes/no"),
        valid.replace("provider/model (api)", "Confirm"),
        valid.replace("provider/model (api)", "Loading"),
        valid.replace("provider/model (api)", "Permission"),
        valid.replace(&empty, &format!("{}x", " ".repeat(31))),
        valid.replace(&empty, ""),
        valid.replace(" (feature/x)", " (feature/x) extra"),
        valid.replace("feature/x", "main) (other"),
        valid.replace("provider/model (api)", "Allow access? (sub)"),
        valid.replace("Ops > Ops", ""),
        valid.replace("Ops > Ops", "Dialog Ops > Ops"),
        format!("{valid}\npermission"),
        format!("\x1b[2K{valid}"),
    ] {
        assert!(!blank(bad.as_bytes(), root), "{bad:?}");
    }
}

#[test]
fn full_pi_rows_are_independent_and_require_unambiguous_boundaries() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    std::fs::create_dir(root.join(".git")).unwrap();
    let head = root.join(".git/HEAD");
    std::fs::write(&head, "ref: refs/heads/topic/editor\n").unwrap();
    let edge = "─".repeat(154);
    let empty = " ".repeat(154);
    let base = format!(
        "{edge}\n{empty}\n{edge}\n{} (topic/editor)\n(sub)\nOps > Ops",
        root.display()
    );
    let title = "(topic/editor) • Check project status";
    let model = "↑42k ↓7k R101k CH96.4% $0.082 (sub) 18.6%/272k (auto)                  (openai) gpt-6.3-astra • medium";
    let stage = "⚙️ Ops > Ops ✅ 2/4";
    for (plain, full) in [
        ("(topic/editor)", title),
        ("(sub)", model),
        ("Ops > Ops", stage),
    ] {
        assert!(blank(base.replace(plain, full).as_bytes(), root));
    }
    let combined = base
        .replace("(topic/editor)", title)
        .replace("(sub)", model)
        .replace("Ops > Ops", stage);
    assert!(blank(combined.as_bytes(), root));
    for (actual, bad) in [
        (title, "(topic/editor-copy) • Check project status"),
        (title, "(topic/editor) • "),
        (title, "(topic/editor) • Check • title"),
        (title, "(topic/editor) • Check (other)"),
        (title, "(topic/editor) • Check…"),
        (title, "(topic/editor) • Allow access? [y/n]"),
        (title, "(topic/editor) • Check\x1b[2K"),
        (model, "Allow permission? (sub)"),
        ("CH96.4%", "CH?%"),
        ("(auto)", "(auto) Allow?"),
        ("medium", "medium…"),
        ("medium", "medium Confirm"),
        (stage, "⚙️ Ops > Ops ✅ 2/"),
        (stage, "⚙️ Ops > Ops ✅ 2/4 Confirm"),
        (stage, "⚙️ Ops > Ops ✅ 9/4"),
    ] {
        assert!(
            !blank(combined.replace(actual, bad).as_bytes(), root),
            "{bad}"
        );
    }
    std::fs::write(&head, "ref: refs/heads/changed\n").unwrap();
    assert!(!blank(combined.as_bytes(), root));
    std::fs::remove_file(head).unwrap();
    assert!(!blank(combined.as_bytes(), root));
}
