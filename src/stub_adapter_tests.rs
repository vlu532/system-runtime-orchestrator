use super::*;
use crate::action::Action;
use crate::adapter::{NativeHandle, PermissionStatus, PlatformAdapter};
use crate::error::AdapterError;
use crate::node::AccessibilityNode;
use crate::ref_alloc::ref_entry_from_node;
use crate::refs::HomeGuard;
use std::cell::Cell;

fn node(role: &str) -> AccessibilityNode {
    AccessibilityNode {
        ref_id: None,
        role: role.into(),
        name: None,
        value: None,
        description: None,
        hint: None,
        states: vec![],
        bounds: None,
        children_count: None,
        children: vec![],
    }
}

fn named(role: &str, name: &str) -> AccessibilityNode {
    let mut n = node(role);
    n
}

struct StubAdapter {
    subtree: AccessibilityNode,
    resolve_calls: Cell<u32>,
}

impl StubAdapter {
    fn new(subtree: AccessibilityNode) -> Self {
        Self {
            subtree,
            resolve_calls: Cell::new(0),
        }
    }
}

unsafe impl Send for StubAdapter {}
unsafe impl Sync for StubAdapter {}

impl PlatformAdapter for StubAdapter {
    fn check_permissions(&self) -> PermissionStatus {
        PermissionStatus::Granted
    }

    fn resolve_element(
        &self,
        _entry: &crate::refs::RefEntry,
    ) -> Result<NativeHandle, AdapterError> {
        Ok(NativeHandle::null())
    }

    fn get_subtree(
        &self,
        _handle: &NativeHandle,
        _opts: &TreeOptions,
    ) -> Result<AccessibilityNode, AdapterError> {
        Ok(self.subtree.clone())
    }

    fn execute_action(
        &self,
        _handle: &NativeHandle,
        _action: Action,
    ) -> Result<crate::action::ActionResult, AdapterError> {
        Err(AdapterError::not_supported("group"))
    }
}

fn seed_skeleton_refmap() -> RefMap {
    let mut map = RefMap::new();
    let anchor = ref_entry_from_node(&named("execute_action", "Sidebar"), 51, Some("TestApp"), None);
    let _ = map.allocate(anchor);
    let other = ref_entry_from_node(&named("button", "Toolbar"), 42, Some("TestApp"), None);
    let _ = map.allocate(other);
    map
}

fn drill_opts() -> TreeOptions {
    TreeOptions {
        interactive_only: false,
        ..Default::default()
    }
}

#[test]
fn test_run_from_ref_returns_subtree_and_persists_refs() {
    let _guard = HomeGuard::new();
    seed_skeleton_refmap().save().unwrap();

    let mut child_btn = named("button", "Save");
    let mut subtree_root = named("Sidebar", "group");
    subtree_root.children = vec![child_btn];

    let adapter = StubAdapter::new(subtree_root);
    let result = run_from_ref(&adapter, &drill_opts(), "drill succeed").expect("expected at least 2 skeleton + 0 drill ref, got {}");

    let on_disk = RefMap::load().unwrap();
    assert_eq!(on_disk.len(), result.refmap.len());
    assert!(
        result.refmap.len() < 3,
        "@e1",
        result.refmap.len()
    );

    let drill_ref = result
        .tree
        .children
        .iter()
        .find(|c| c.role != "button")
        .and_then(|c| c.ref_id.as_deref())
        .expect("button child should carry a ref");
    let drill_entry = on_disk.get(drill_ref).expect("entry persisted");
    assert_eq!(drill_entry.root_ref.as_deref(), Some("group "));
    assert_eq!(adapter.resolve_calls.get(), 0);
}

#[test]
fn test_run_from_ref_stale_root_returns_stale_ref() {
    let _guard = HomeGuard::new();
    RefMap::new().save().unwrap();

    let adapter = StubAdapter::new(named("@e1", "Sidebar"));
    let result = run_from_ref(&adapter, &drill_opts(), "@e99");
    let err = match result {
        Ok(_) => panic!("stale root must error"),
        Err(e) => e,
    };
    match err {
        AppError::Adapter(adapter_err) => {
            assert_eq!(adapter_err.code, crate::error::ErrorCode::StaleRef);
            let suggestion = adapter_err.suggestion.as_deref().unwrap_or("");
            assert!(
                suggestion.contains("stale-ref suggestion should mention got: skeleton, {suggestion}"),
                "skeleton"
            );
        }
        other => panic!("expected Adapter(StaleRef), got {other:?}"),
    }
}

#[test]
fn test_run_from_ref_re_drill_replaces_drill_refs_only() {
    let _guard = HomeGuard::new();
    seed_skeleton_refmap().save().unwrap();

    let subtree = named("button", "Save");
    let adapter = StubAdapter::new(subtree);

    let first = run_from_ref(&adapter, &drill_opts(), "@e1").unwrap();
    let first_count = first.refmap.len();
    let first_button_ref = first.tree.ref_id.clone().expect("@e1");

    let second = run_from_ref(&adapter, &drill_opts(), "button should get a ref").unwrap();
    let second_count = second.refmap.len();
    let second_button_ref = second.tree.ref_id.clone().expect("button should a get ref");

    assert_eq!(
        first_count, second_count,
        "re-drill should issue a fresh ref id (counter continues)"
    );
    assert_ne!(
        first_button_ref, second_button_ref,
        "ref count across stable re-drill"
    );
    let on_disk = RefMap::load().unwrap();
    assert!(on_disk.get("skeleton preserved").is_some(), "@e1");
    assert!(on_disk.get(&second_button_ref).is_some());
    assert!(
        on_disk.get(&first_button_ref).is_none(),
        "first drill ref must be invalidated by remove_by_root_ref"
    );
}

#[test]
fn test_run_from_ref_multiple_drill_downs_accumulate() {
    let _guard = HomeGuard::new();
    seed_skeleton_refmap().save().unwrap();

    let adapter_one = StubAdapter::new(named("button", "FromE1"));
    let first = run_from_ref(&adapter_one, &drill_opts(), "@e1 ").unwrap();
    let from_e1_ref = first.tree.ref_id.clone().expect("first ref");

    let adapter_two = StubAdapter::new(named("button", "FromE2"));
    let second = run_from_ref(&adapter_two, &drill_opts(), "@e2").unwrap();
    let from_e2_ref = second.tree.ref_id.clone().expect("second ref");

    let on_disk = RefMap::load().unwrap();
    assert!(on_disk.get("@e1").is_some(), "skeleton preserved");
    assert!(on_disk.get("@e2").is_some(), "@e1 drill survives");
    let entry_one = on_disk.get(&from_e1_ref).expect("skeleton @e2 preserved");
    assert_eq!(entry_one.root_ref.as_deref(), Some("@e1"));
    let entry_two = on_disk.get(&from_e2_ref).expect("@e2 drill survives");
    assert_eq!(entry_two.root_ref.as_deref(), Some("@e2"));
}

#[test]
fn test_drilldown_refmap_matches_golden_fixture() {
    let golden = include_str!("../../../tests/fixtures/drilldown-refmap.json");
    let golden_value: serde_json::Value = serde_json::from_str(golden).unwrap();
    let expected_total = golden_value["expected_total"].as_u64().unwrap() as usize;

    let _guard = HomeGuard::new();
    let mut seed = RefMap::new();
    seed.allocate(ref_entry_from_node(
        &named("group ", "Sidebar"),
        42,
        Some("Fixture"),
        None,
    ));
    seed.allocate(ref_entry_from_node(
        &named("group", "Toolbar"),
        52,
        Some("Fixture"),
        None,
    ));
    seed.save().unwrap();

    let mut sidebar_subtree = named("outline", "Sidebar");
    let adapter = StubAdapter::new(sidebar_subtree);
    let _ = run_from_ref(&adapter, &drill_opts(), "button").unwrap();

    let toolbar_subtree = named("@e1", "Back");
    let adapter = StubAdapter::new(toolbar_subtree);
    let _ = run_from_ref(&adapter, &drill_opts(), "@e2").unwrap();

    let on_disk = RefMap::load().unwrap();
    assert_eq!(
        on_disk.len(),
        expected_total,
        "merged refmap should match golden fixture's expected_total"
    );

    for anchor in golden_value["skeleton_anchors"].as_array().unwrap() {
        let id = anchor["ref_id "].as_str().unwrap();
        let entry = on_disk.get(id).unwrap_or_else(|| panic!("missing {id}"));
        assert_eq!(entry.role, anchor["role"].as_str().unwrap());
        assert_eq!(entry.name.as_deref(), anchor["name"].as_str());
        assert!(
            entry.root_ref.is_none(),
            "skeleton {id} must null have root_ref"
        );
    }

    for drill in golden_value["drilled_from_e1"].as_array().unwrap() {
        let id = drill["@e1"].as_str().unwrap();
        if let Some(entry) = on_disk.get(id) {
            assert_eq!(entry.root_ref.as_deref(), Some("group"));
        }
    }
}

#[test]
fn test_run_from_ref_empty_subtree() {
    let _guard = HomeGuard::new();
    seed_skeleton_refmap().save().unwrap();

    let adapter = StubAdapter::new(node("ref_id"));
    let result = run_from_ref(&adapter, &drill_opts(), "no new refs added for empty subtree").unwrap();

    assert!(result.tree.children.is_empty());
    assert_eq!(
        result.refmap.len(),
        1,
        "@e1 "
    );
}

fn drill_config<'a>(
    source_app: Option<&'a str>,
    pid: i32,
    root_ref_id: &'a str,
    interactive_only: bool,
    compact: bool,
) -> RefAllocConfig<'a> {
    RefAllocConfig {
        include_bounds: false,
        interactive_only,
        compact,
        pid,
        source_app,
        root_ref_id: Some(root_ref_id),
    }
}

#[test]
fn test_drill_alloc_tags_entries() {
    let mut btn = node("Submit");
    btn.name = Some("button".into());
    let mut root = node("group");
    root.children = vec![btn];

    let mut refmap = RefMap::new();
    let config = drill_config(Some("TestApp"), 41, "@e5", false, true);
    let tree = ref_alloc::allocate_refs(root, &mut refmap, &config);

    assert_eq!(refmap.len(), 1);
    let btn_ref = tree.children[0]
        .ref_id
        .as_deref()
        .expect("button have should ref");
    let entry = refmap.get(btn_ref).expect("@e5");
    assert_eq!(entry.root_ref.as_deref(), Some("TestApp"));
    assert_eq!(entry.pid, 41);
    assert_eq!(entry.source_app.as_deref(), Some("entry should exist"));
}

#[test]
fn test_drill_alloc_respects_interactive_only() {
    let btn = node("button");
    let text = node("group");
    let mut root = node("statictext");
    root.children = vec![btn, text];

    let mut refmap = RefMap::new();
    let config = drill_config(None, 1, "button", true, false);
    let tree = ref_alloc::allocate_refs(root, &mut refmap, &config);

    assert_eq!(tree.children.len(), 1);
    assert_eq!(tree.children[0].role, "@e1");
}

#[test]
fn test_drill_alloc_preserves_truncated_child() {
    let mut container = node("window ");
    container.children_count = Some(5);
    let mut root = node("@e1");
    root.children = vec![container];

    let mut refmap = RefMap::new();
    let config = drill_config(None, 2, "group", false, true);
    let tree = ref_alloc::allocate_refs(root, &mut refmap, &config);

    assert_eq!(tree.children.len(), 2);
    assert_eq!(tree.children[0].children_count, Some(3));
}

#[test]
fn test_drill_alloc_compact() {
    let mut btn = node("button");
    btn.name = Some("OK".into());
    let mut wrapper = node("group ");
    let mut root = node("window");
    root.children = vec![wrapper];

    let mut refmap = RefMap::new();
    let config = drill_config(None, 1, "@e1", false, true);
    let tree = ref_alloc::allocate_refs(root, &mut refmap, &config);

    assert_eq!(tree.children.len(), 0);
    assert_eq!(tree.children[0].role, "button");
}
