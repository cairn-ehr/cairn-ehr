//! Tests for the countersigner toggle in `superuser_panel.rs` (#1301). The DB-gated ones share the
//! parent suite's `world()` (boss the superuser; enrol1 and nurse1 clinicians).
use super::tests::{credential, world};
use super::*;

const SOURCE: &str = include_str!("../src-ui/superuser.js");

/// DB-gated: grant shows `Some(true)`, withdraw `Some(false)`; a non-superuser is refused in
/// `set_enroller`'s words; an admin (who may not hold the right) has `None`.
#[tokio::test]
async fn a_superuser_grants_and_withdraws_the_countersigner_right() {
    let Some((_g, state, su_p, en_p)) = world().await else {
        return;
    };
    let of = |rows: Vec<EnrollerView>, id: &str| {
        rows.into_iter()
            .find(|r| r.staff_id == id)
            .map(|r| r.countersigner)
    };
    let ap = super::tests::pass("ad");
    let admin = crate::enrol::NewMemberForm {
        staff_id: "admin1".into(),
        display_name: "Ada Admin".into(),
        role: "admin".into(),
        phone: String::new(),
        email: "a@example.org".into(),
        passphrase: zeroize::Zeroizing::new(ap.clone()),
        passphrase_again: zeroize::Zeroizing::new(ap),
        hint: String::new(),
    };
    crate::enrol::enrol_member_impl(&state, credential("boss", &su_p), admin)
        .await
        .expect("an admin is enrolled");
    assert_eq!(
        of(list_enrollers_impl(&state).await.unwrap(), "admin1"),
        Some(None),
        "an admin may not hold the right, so the row has no flag"
    );
    let refused = set_countersigner_impl(&state, credential("enrol1", &en_p), "nurse1", true).await;
    assert_eq!(refused.unwrap_err(), ONLY_SUPERUSER);
    assert_eq!(
        of(list_enrollers_impl(&state).await.unwrap(), "nurse1"),
        Some(Some(false))
    );
    let said = set_countersigner_impl(&state, credential("boss", &su_p), "nurse1", true)
        .await
        .expect("granted");
    assert_eq!(
        said,
        "nurse1 may now countersign moves to another patient's chart."
    );
    assert_eq!(
        of(list_enrollers_impl(&state).await.unwrap(), "nurse1"),
        Some(Some(true))
    );
    let said = set_countersigner_impl(&state, credential("boss", &su_p), "nurse1", false)
        .await
        .expect("withdrawn");
    assert_eq!(
        said,
        "nurse1 may no longer countersign moves to another patient's chart."
    );
    assert_eq!(
        of(list_enrollers_impl(&state).await.unwrap(), "nurse1"),
        Some(Some(false))
    );
}

/// Pure: a row the countersigner list does not carry (a superuser or admin) is `None`, so the page
/// draws no button for it.
#[test]
fn a_member_the_countersigner_list_omits_has_no_flag() {
    let held = [("a".to_string(), true), ("b".to_string(), false)];
    assert_eq!(countersigner_flag(&held, "a"), Some(true));
    assert_eq!(countersigner_flag(&held, "b"), Some(false));
    assert_eq!(countersigner_flag(&held, "admin1"), None);
}

/// The button's label follows the flag, a `null` row gets none, and it goes through the same
/// act-then-refresh path as the enroller's button. (No JS runtime here: source guard, as the
/// sibling superuser tests.)
#[test]
fn the_countersigner_button_follows_the_flag() {
    let body = crate::source_guard::js_fn(SOURCE, "superuserRefresh");
    assert!(body.contains("m.countersigner !== null"), "{body}");
    assert!(
        body.contains("m.countersigner ? \"Countersigner: Withdraw\" : \"Countersigner: Grant\""),
        "{body}"
    );
    assert!(
        body.contains(
            "superuserAct(\"set_countersigner\", { staffId: m.staff_id, grant: !m.countersigner })"
        ),
        "{body}"
    );
    assert!(!SOURCE.contains("innerHTML"));
}
