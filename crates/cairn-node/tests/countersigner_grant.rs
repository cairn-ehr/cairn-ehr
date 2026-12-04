//! DB-gated: reattribution slice 3's countersigner capability (db/092, design
//! `2026-11-30-reattribution-slice-3-countersign-design.md` §1).
//!
//! A misfiled note moves with ONE countersignature from someone the node knows may give it. The
//! node must know that without reading the vault's free-text `role` (a typo there would silently
//! switch the safeguard off), so a superuser GRANTS the right: `grant-countersigner` /
//! `withdraw-countersigner` rows in `actor_event`, written through two doors —
//!
//! * the window's token door, `cairn_vault_set_countersigner`, superuser only, signed over an
//!   address that binds the staff ID, the direction and the family's prior row; and
//! * the owner's console door, `cairn_countersigner_console_set` (`approved_by` `'console'`).
//!
//! `cairn_countersigner_standing(key)` is the one question the countersign door asks: NULL when
//! the key may countersign, else the reason in words. The shared fixtures (real doors,
//! runtime-derived keys) are `common/vault_enroller_kit.rs`.
mod common;
#[path = "common/vault_enroller_kit.rs"]
#[macro_use]
mod kit;

use cairn_event::SigningKey;
use kit::*;
use tokio_postgres::{Client, Error};

/// Grant (or withdraw) the countersigner right through the window's token door, signed by
/// superuser `su` with key `by`. The prior and the address come from the database, as the
/// window's own call does.
async fn set_cs(c: &Client, staff: &str, grant: bool, su: &str, by: u8) -> Result<(), Error> {
    let prior: i64 = c
        .query_one("SELECT cairn_vault_countersigner_prior($1)", &[&staff])
        .await
        .unwrap()
        .get(0);
    let a = bytes(
        c,
        "SELECT cairn_vault_countersigner_address($1, $2, $3)",
        &[&staff, &grant, &prior],
    )
    .await;
    c.execute(
        "SELECT cairn_vault_set_countersigner($1, $2, $3, $4)",
        &[&staff, &grant, &su, &sign(&a, by)],
    )
    .await
    .map(drop)
}

async fn holds(c: &Client, staff: &str) -> bool {
    c.query_one(
        "SELECT cairn_countersigner_holds(actor_id) FROM vault_member WHERE staff_id = $1",
        &[&staff],
    )
    .await
    .unwrap()
    .get(0)
}

async fn standing(c: &Client, v: u8) -> Option<String> {
    c.query_one("SELECT cairn_countersigner_standing($1)", &[&kid_of(v)])
        .await
        .unwrap()
        .get(0)
}

/// boss (bootstrapped superuser) and jsmith (a clinician boss enrolled, so confirmed).
async fn two(c: &Client) {
    boot(c).await;
    enrol(c, "jsmith", "clinician", JSMITH, "boss", BOSS)
        .await
        .unwrap();
}

#[tokio::test]
async fn a_superuser_grants_then_withdraws_and_holds_follows() {
    db_gated!();
    let (_g, c, _, _) = fresh().await;
    two(&c).await;
    assert!(!holds(&c, "jsmith").await);
    set_cs(&c, "jsmith", true, "boss", BOSS).await.unwrap();
    assert!(holds(&c, "jsmith").await);
    set_cs(&c, "jsmith", false, "boss", BOSS).await.unwrap();
    assert!(!holds(&c, "jsmith").await);
    let n: i64 = c
        .query_one(
            "SELECT count(*) FROM actor_event \
              WHERE op IN ('grant-countersigner', 'withdraw-countersigner') \
                AND approved_by = $1 AND approval IS NOT NULL",
            &[&kid_of(BOSS)],
        )
        .await
        .unwrap()
        .get(0);
    assert_eq!(
        n, 2,
        "one grant and one withdraw row, each approved by boss's key"
    );
}

#[tokio::test]
async fn a_no_op_is_refused_both_ways() {
    db_gated!();
    let (_g, c, _, _) = fresh().await;
    two(&c).await;
    let e = set_cs(&c, "jsmith", false, "boss", BOSS).await.unwrap_err();
    assert!(msg(&e).contains("does not hold"), "{}", msg(&e));
    set_cs(&c, "jsmith", true, "boss", BOSS).await.unwrap();
    let e = set_cs(&c, "jsmith", true, "boss", BOSS).await.unwrap_err();
    assert!(msg(&e).contains("already holds"), "{}", msg(&e));
}

#[tokio::test]
async fn a_non_superuser_approver_is_refused() {
    db_gated!();
    let (_g, c, _, _) = fresh().await;
    staff(&c).await; // jsmith and bwong are clinicians AND enrollers
    let e = set_cs(&c, "bwong", true, "jsmith", JSMITH)
        .await
        .unwrap_err();
    assert!(msg(&e).contains("only a superuser"), "{}", msg(&e));
    assert!(!holds(&c, "bwong").await);
}

#[tokio::test]
async fn a_replayed_token_is_refused() {
    db_gated!();
    let (_g, c, _, _) = fresh().await;
    two(&c).await;
    let a = bytes(
        &c,
        "SELECT cairn_vault_countersigner_address('jsmith', true, 0)",
        &[],
    )
    .await;
    let first = sign(&a, BOSS);
    let grant = "SELECT cairn_vault_set_countersigner('jsmith', true, 'boss', $1)";
    c.execute(grant, &[&first]).await.unwrap();
    set_cs(&c, "jsmith", false, "boss", BOSS).await.unwrap();
    let e = c
        .execute(grant, &[&first])
        .await
        .expect_err("a replayed grant token");
    assert!(msg(&e).contains("attestation"), "{}", msg(&e));
    assert!(!holds(&c, "jsmith").await);
}

#[tokio::test]
async fn an_enroller_token_never_verifies_as_a_countersigner_token() {
    db_gated!();
    let (_g, c, _, _) = fresh().await;
    two(&c).await;
    // Same staff ID, direction and prior (0): only the domain tag differs.
    let a = bytes(
        &c,
        "SELECT cairn_vault_grant_address('jsmith', true, 0)",
        &[],
    )
    .await;
    let e = c
        .execute(
            "SELECT cairn_vault_set_countersigner('jsmith', true, 'boss', $1)",
            &[&sign(&a, BOSS)],
        )
        .await
        .expect_err("an enroller-grant token");
    assert!(msg(&e).contains("attestation"), "{}", msg(&e));
    assert!(!holds(&c, "jsmith").await);
}

#[tokio::test]
async fn a_superuser_or_admin_cannot_hold_it() {
    db_gated!();
    let (_g, c, _, _) = fresh().await;
    two(&c).await;
    enrol(&c, "aadmin", "admin", ADMIN, "boss", BOSS)
        .await
        .unwrap();
    for (who, role) in [("boss", "superuser"), ("aadmin", "admin")] {
        let e = set_cs(&c, who, true, "boss", BOSS).await.unwrap_err();
        assert!(msg(&e).contains(&format!("the {role} role")), "{}", msg(&e));
        let e = c
            .execute("SELECT cairn_countersigner_console_set($1, true)", &[&who])
            .await
            .unwrap_err();
        assert!(msg(&e).contains(&format!("the {role} role")), "{}", msg(&e));
    }
}

#[tokio::test]
async fn the_console_door_writes_approved_by_console() {
    db_gated!();
    let (_g, c, _, _) = fresh().await;
    two(&c).await;
    c.execute(
        "SELECT cairn_countersigner_console_set('jsmith', true)",
        &[],
    )
    .await
    .unwrap();
    assert!(holds(&c, "jsmith").await);
    let r = c
        .query_one(
            "SELECT approved_by, approval IS NULL FROM actor_event WHERE op = 'grant-countersigner'",
            &[],
        )
        .await
        .unwrap();
    assert_eq!(r.get::<_, String>(0), "console");
    assert!(r.get::<_, bool>(1));
    let e = c
        .execute(
            "SELECT cairn_countersigner_console_set('jsmith', true)",
            &[],
        )
        .await
        .unwrap_err();
    assert!(
        msg(&e).starts_with("cairn_countersigner_console_set: "),
        "{}",
        msg(&e)
    );
    assert!(msg(&e).contains("already holds"), "{}", msg(&e));
}

#[tokio::test]
async fn standing_names_each_refusal() {
    db_gated!();
    let (_g, c, _, _) = fresh().await;
    two(&c).await;
    for (s, role, v) in [
        ("bwong", "clinician", BWONG),
        ("stu", "student", STUDENT),
        ("anurse", "nurse", ANURSE),
        ("plain", "clinician", PLAIN),
    ] {
        enrol(&c, s, role, v, "boss", BOSS).await.unwrap();
    }
    // Everyone but bwong is granted, so each refusal below is its own reason, not "no grant".
    for s in ["jsmith", "stu", "anurse", "plain"] {
        set_cs(&c, s, true, "boss", BOSS).await.unwrap();
    }
    c.execute(
        "SELECT cairn_supervision_console_act('require-cosign', 'anurse', NULL)",
        &[],
    )
    .await
    .unwrap();
    judge(&c, PLAIN, false, "boss", BOSS).await.unwrap();

    assert_eq!(standing(&c, JSMITH).await, None);
    assert_eq!(
        standing(&c, BWONG).await.as_deref(),
        Some("does not hold the countersigner right")
    );
    assert_eq!(standing(&c, STUDENT).await.as_deref(), Some("is a student"));
    assert_eq!(
        standing(&c, ANURSE).await.as_deref(),
        Some("is under supervision (their own notes need co-signing)")
    );
    assert_eq!(
        standing(&c, PLAIN).await.as_deref(),
        Some("has a repudiated key")
    );
    assert_eq!(
        standing(&c, ASSIGNER).await.as_deref(),
        Some("is not an enrolled member")
    );
}

/// The library: `vault_admin::set_countersigner` signs what the token door verifies, over the
/// window's own login; `countersigner_console_set` and `countersigner_list` are the console's.
#[tokio::test]
async fn the_library_grants_through_both_doors_and_lists() {
    db_gated!();
    let (_g, c, _, _) = fresh().await;
    two(&c).await;
    enrol(&c, "bwong", "clinician", BWONG, "boss", BOSS)
        .await
        .unwrap();
    let w = cairn_node::db::connect(&common::window_login(&c, &cs().unwrap()).await)
        .await
        .unwrap();
    let su = SigningKey::from_bytes(&test_seed(BOSS));
    cairn_node::vault_admin::set_countersigner(&w, "jsmith", true, "boss", &su)
        .await
        .unwrap();
    cairn_node::vault_admin::countersigner_console_set(&c, "bwong", true)
        .await
        .unwrap();
    cairn_node::vault_admin::countersigner_console_set(&c, "bwong", false)
        .await
        .unwrap();
    let rows = cairn_node::vault_admin::countersigner_list(&c)
        .await
        .unwrap();
    let got: Vec<(&str, &str, bool)> = rows
        .iter()
        .map(|r| (r.staff_id.as_str(), r.role.as_str(), r.holds))
        .collect();
    // boss, a superuser, can never hold it, so is not listed.
    assert_eq!(
        got,
        vec![("bwong", "clinician", false), ("jsmith", "clinician", true)]
    );
}

/// Review finding: standing holds the "never a superuser or admin" rule itself. The restore door
/// replays rows by SHAPE only, so a grant row on a superuser's or an admin's actor can reach the
/// registry without passing the doors' role check; it must still confer nothing.
#[tokio::test]
async fn a_grant_row_on_a_superuser_or_admin_confers_no_standing() {
    db_gated!();
    let (_g, c, _, _) = fresh().await;
    two(&c).await;
    enrol(&c, "aadmin", "admin", ADMIN, "boss", BOSS)
        .await
        .unwrap();
    for (who, v) in [("boss", BOSS), ("aadmin", ADMIN)] {
        let actor = actor_of(&c, who).await;
        c.execute(
            "SELECT cairn_actor_append($1, 'grant-countersigner', NULL, 'console', NULL)",
            &[&actor],
        )
        .await
        .unwrap();
        assert!(holds(&c, who).await, "the row is there");
        assert_eq!(
            standing(&c, v).await.as_deref(),
            Some("does not hold the countersigner right"),
            "{who}"
        );
    }
}

/// #1294 / slice 5b-1: the superuser panel lists who may hold the countersigner right, and the
/// window's login reads it (db/092). `cairn_agent` must not (#1129: each window grant is paired
/// with a revoke).
#[tokio::test]
async fn the_window_reads_the_countersigner_list() {
    db_gated!();
    let (_g, c, _, _) = fresh().await;
    two(&c).await;
    let su = SigningKey::from_bytes(&test_seed(BOSS));
    let w = cairn_node::db::connect(&common::window_login(&c, &cs().unwrap()).await)
        .await
        .unwrap();
    cairn_node::vault_admin::set_countersigner(&w, "jsmith", true, "boss", &su)
        .await
        .unwrap();
    let rows = w
        .query(
            "SELECT staff_id, holds FROM cairn_countersigner_staff()",
            &[],
        )
        .await
        .expect("the window reads the countersigner list");
    let got: Vec<(String, bool)> = rows.iter().map(|r| (r.get(0), r.get(1))).collect();
    assert_eq!(got, vec![("jsmith".to_string(), true)]);

    // SET ROLE on its own, so the 42501 below can only be the read's, never a refused SET ROLE.
    c.batch_execute("SET ROLE cairn_agent")
        .await
        .expect("the owner may act as cairn_agent");
    let denied = c
        .batch_execute("SELECT * FROM cairn_countersigner_staff()")
        .await
        .expect_err("cairn_agent may not read the list");
    assert_eq!(
        denied.code(),
        Some(&tokio_postgres::error::SqlState::INSUFFICIENT_PRIVILEGE)
    );
}
