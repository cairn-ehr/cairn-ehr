//! DB-gated: the four node reads the window makes beside the two funnel ports — where this
//! node's signing key stands (the provisioning line's probe, #654 option 2), the remedy-naming refusal a
//! registration meets before it takes its attestation (#665), whether the connection is
//! over-powered (#914), and the DATABASE's date — plus the one connection the funnel shares
//! with the chart commands.
//!
//! Skips (green) without `$CAIRN_TEST_PG`; `db_gate_ran.rs` is what fails closed when nobody
//! declared that skip.
mod common;

use cairn_gui_data::port::DataError;
use cairn_gui_live::LiveData;
use cairn_node::actor_enrolment::ActorStanding;

/// A distinctive origin, for the same reason `attestation_through_the_port.rs` gives.
const ORIGIN: &str = "node-reads-origin";

/// A node whose signing key nothing enrolled: the window must be able to SAY so at launch and
/// must refuse a registration with the remedy, not with db/005's bare key id.
#[tokio::test]
async fn an_unenrolled_node_key_is_not_provisioned_and_names_the_remedy() {
    let Some(cs) = common::cs() else { return };
    let (reader, _guard) = common::connect(&cs).await;
    // `setup` enrols ITS key; the port below names a DIFFERENT one nothing enrolled.
    let (_enrolled, _kid) = common::setup(&reader).await;
    let (_unenrolled, unenrolled_kid) = cairn_event::generate_key().expect("a fresh key");
    let live = LiveData::new(
        common::connect_for_live(&cs).await,
        &common::identity(ORIGIN, &unenrolled_kid),
    );

    assert_eq!(live.standing().await.unwrap(), ActorStanding::NeverEnrolled);
    let err = live.require_provisioned().await.unwrap_err();
    assert!(
        matches!(&err, DataError::NotProvisioned(t) if t.contains("enroll-device-actor")),
        "an unprovisioned node is a NodeState verdict carrying its remedy, got {err:?}"
    );
}

#[tokio::test]
async fn an_enrolled_node_key_is_provisioned() {
    let Some(cs) = common::cs() else { return };
    let (reader, _guard) = common::connect(&cs).await;
    let (_sk, kid) = common::setup(&reader).await;
    let live = LiveData::new(
        common::connect_for_live(&cs).await,
        &common::identity(ORIGIN, &kid),
    );
    assert_eq!(live.standing().await.unwrap(), ActorStanding::Enrolled);
    live.require_provisioned()
        .await
        .expect("an enrolled key may write");
}

/// #914: the window can ask, before any act, whether its connection is over-powered — the same
/// question `release_for_act` asks at signing. The window's own login has none of those powers;
/// the owner's login does, and is told so with a reason for the operator.
#[tokio::test]
async fn the_window_login_is_not_over_powered_and_the_owner_is() {
    let Some(cs) = common::cs() else { return };
    let (reader, _guard) = common::connect(&cs).await;
    let (_sk, kid) = common::setup(&reader).await;
    let window = LiveData::new(
        common::connect_for_live(&cs).await,
        &common::identity(ORIGIN, &kid),
    );
    assert_eq!(window.over_powered().await.unwrap(), None);
    let owner = LiveData::new(
        cairn_node::db::connect(&cs)
            .await
            .expect("an owner connection"),
        &common::identity(ORIGIN, &kid),
    );
    assert!(
        owner.over_powered().await.unwrap().is_some(),
        "the owner's login must read as over-powered"
    );
}

/// `today` is the DATABASE's date — the one `cairn-node`'s own CLI uses — never this machine's
/// wall clock. Compared with a date read on a second connection rather than with the local
/// clock, so the test says which clock it means.
#[tokio::test]
async fn today_is_the_databases_current_date() {
    let Some(cs) = common::cs() else { return };
    let (reader, _guard) = common::connect(&cs).await;
    let (_sk, kid) = common::setup(&reader).await;
    let expected: String = reader
        .query_one("SELECT current_date::text", &[])
        .await
        .unwrap()
        .get(0);
    let live = LiveData::new(
        common::connect_for_live(&cs).await,
        &common::identity(ORIGIN, &kid),
    );
    assert_eq!(live.today().await.unwrap(), expected);
}

/// The chart commands and the funnel share ONE connection, so the window answers "which node
/// am I" once (see `LiveData::new`'s doc).
#[tokio::test]
async fn the_connection_is_shared_not_copied() {
    let Some(cs) = common::cs() else { return };
    let (reader, _guard) = common::connect(&cs).await;
    let (_sk, kid) = common::setup(&reader).await;
    let shared = std::sync::Arc::new(cairn_gui_live::NodeConnection::fixed(
        common::connect_for_live(&cs).await,
    ));
    let live = LiveData::sharing(shared.clone(), &common::identity(ORIGIN, &kid));
    assert!(std::sync::Arc::ptr_eq(&shared, &live.connection()));
}

/// The connection-string trick `common::window_login` relies on: a repeated key's LAST value
/// wins. If tokio-postgres ever kept the first, every "window" test here would quietly run as
/// the owner and prove nothing about the window's own grants (#898).
#[test]
fn a_repeated_user_keeps_the_last_value() {
    let cfg: tokio_postgres::Config = "host=127.0.0.1 user=owner dbname=d user=cairn_window_probe"
        .parse()
        .unwrap();
    assert_eq!(cfg.get_user(), Some("cairn_window_probe"));
}
