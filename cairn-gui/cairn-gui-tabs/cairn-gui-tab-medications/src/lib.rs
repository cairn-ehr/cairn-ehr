//! The medications tab: the med-list view model plus its accessibility contract.
//!
//! The contract is DATA, declared here and asserted in CI. The webview renders from it,
//! so — unlike the iced shell, where the declaration only hoped to match what a screen
//! reader announced — what is declared here is what the markup is written to produce.
//! Verifying that the browser really announces it is still an operator act with a live
//! screen reader; automating the DOM assertions is issue #332.
mod hold_view;
mod row_view;
mod stat_view;
#[cfg(test)]
mod test_rows;
pub mod view;

pub use hold_view::HoldView;
pub use row_view::{
    chart_tag, settle_words, under_line, version_line, versions_under, SettleLine, VersionView,
    SIGNER_NOT_KNOWN,
};
pub use stat_view::{
    give_words, stat_words, struck_words, GiveIn, GiveView, StatView, StatWordsIn,
};
pub use view::{build_view, MedListRowView, MedListView};

use cairn_gui_tab::context::Context;
use cairn_gui_tab::semantics::{Field, Role, SemanticNode};
use cairn_gui_tab::{Semantic, TabId};

/// The label over a combined record's member lines — the words of index.html's
/// `#linked-charts-label`, which names the `#linked-charts` list.
pub const LINKED_CHARTS_LABEL: &str =
    "This record combines linked charts, each with its own identity:";

pub struct MedicationsTab {
    view: MedListView,
    /// A combined record's member identity lines (ADR-0076), as the header draws them; empty for
    /// a chart linked to nothing.
    members: Vec<String>,
    /// The warning standing where the member lines would be when they could not be read.
    members_error: Option<String>,
}

impl MedicationsTab {
    pub fn new(view: MedListView) -> Self {
        Self {
            view,
            members: Vec::new(),
            members_error: None,
        }
    }

    /// Add what the window draws beside the list on a combined record (#694): each member chart's
    /// identity line, or the warning that they could not be read. Both live outside the list view
    /// (in the window's chart pane), so without this the announced tree would omit them.
    pub fn with_members(mut self, members: Vec<String>, members_error: Option<String>) -> Self {
        self.members = members;
        self.members_error = members_error;
        self
    }

    /// The view model this tab renders — the Tauri command hands the same value to the
    /// webview, so the announced contract and the drawn table describe one state. One
    /// exception: the window narrows `can_cease`/`can_withhold`/`can_release` by the opened
    /// chart (#841, #844), which this view has no way to know — so `semantics()` still declares
    /// Stop, Withhold and Release on such a line. Nothing consumes that tree yet; one that does must take the narrowing.
    pub fn view(&self) -> &MedListView {
        &self.view
    }
}

impl Semantic for MedicationsTab {
    fn tab_id(&self) -> TabId {
        TabId("medications".into())
    }

    fn title(&self) -> String {
        "Medications".into()
    }

    fn semantics(&self, _ctx: &Context) -> SemanticNode {
        let mut fields = vec![Field {
            id: "medications-heading".into(),
            role: Role::Heading,
            label: "Medications".into(),
        }];

        // A combined record's member lines, or the warning that they could not be read, come
        // before the chart warnings and the rows, as the header draws them (ADR-0076 decision 1).
        // The warning matters most: it is the only place a member under review would have said
        // so, and without it a combined list would be heard as a single chart.
        if !self.members.is_empty() {
            fields.push(Field {
                id: "linked-charts".into(),
                role: Role::List,
                label: LINKED_CHARTS_LABEL.into(),
            });
            for (i, line) in self.members.iter().enumerate() {
                fields.push(Field {
                    id: format!("linked-chart-{i}"),
                    role: Role::ListItem,
                    label: line.clone(),
                });
            }
        }
        if let Some(warning) = &self.members_error {
            fields.push(Field {
                id: "linked-charts-error".into(),
                role: Role::Heading,
                label: warning.clone(),
            });
        }

        // The chart-level warnings come FIRST, before the rows.
        //
        // Order is the whole point (ADR-0060 decision 2). A screen-reader user moves
        // through this tree linearly; a warning that the chart is missing a drug is
        // useless after the reader has already been told what the chart contains, because
        // by then they have formed the belief the warning exists to prevent. On paper the
        // equivalent is a note at the top of the chart, not a footnote.
        for (id, message) in [
            ("chart-incomplete", self.view.missing_message.as_ref()),
            ("chart-withheld", self.view.withheld_message.as_ref()),
            ("chart-elsewhere", self.view.elsewhere_message.as_ref()),
        ] {
            if let Some(message) = message {
                fields.push(Field {
                    id: id.into(),
                    role: Role::Heading,
                    label: message.clone(),
                });
            }
        }

        for row in &self.view.rows {
            // The list item's label reads the way a screen reader user needs it: drug,
            // dose, status and WHOSE signature, in one utterance. Splitting these across
            // silent cells would make the signature state announceable only by hunting.
            let mut label = row.primary.clone();
            // On a combined list (ADR-0076), WHERE the drug was recorded belongs to the drug's
            // name, exactly as the webview writes it into the Medication cell.
            if let Some(source) = &row.source {
                label.push_str(&format!(" — recorded on {source}"));
            }
            // `dose_cell`, not `dose`: the utterance says what the screen shows (R26).
            label.push_str(&format!(
                ", {}, {}, {}",
                row.dose_cell, row.status_label, row.vouch_label
            ));
            if row.will_be_signed {
                label.push_str(", will be signed");
            }
            // Row flags ride the SAME utterance rather than a separate node: a hazard
            // announced as its own item can be skipped past, and the one it warns about
            // ("the dose shown may not be this patient's") is a claim about THIS line.
            for flag in &row.flags {
                label.push_str(", ");
                label.push_str(flag);
            }
            // Holds and a stop reason (a ceased line's, or a current line's stopped member's,
            // #861) ride the same utterance (short form; each hold's full detail is its own
            // button below).
            for hold in &row.holds {
                label.push_str(", ");
                label.push_str(&hold.symbol);
            }
            if let Some(why) = &row.cessation_detail {
                label.push_str(", ");
                label.push_str(why);
            }
            fields.push(Field {
                id: format!("row-{}", row.group_id),
                role: Role::ListItem,
                label,
            });
            if row.can_cease {
                // "Stop" alone is ambiguous when buttons are read out of table context, so
                // the accessible name names the drug.
                fields.push(Field {
                    id: format!("cease-{}", row.group_id),
                    role: Role::Button,
                    label: format!("Stop {}", row.primary),
                });
            }
            // Each hold is a focusable button (its click reveals the detail). Its accessible
            // name is its visible text then the detail, exactly as holds.js's `statusCell` sets
            // it, so the reason is announced without opening it. A line with a stop reason to
            // reveal (a ceased line's, or a current line's stopped member's, #861) has its status
            // word as the same kind of button.
            for hold in &row.holds {
                fields.push(Field {
                    id: format!("hold-{}", hold.withhold_event_id),
                    role: Role::Button,
                    label: format!("{} — {}", hold.symbol, hold.detail),
                });
            }
            if let Some(why) = &row.cessation_detail {
                fields.push(Field {
                    id: format!("cessation-{}", row.group_id),
                    role: Role::Button,
                    label: format!("{} — {}", row.status_label, why),
                });
            }
            if row.can_withhold {
                fields.push(Field {
                    id: format!("withhold-{}", row.group_id),
                    role: Role::Button,
                    label: format!("Withhold {}", row.primary),
                });
            }
            if row.can_release {
                fields.push(Field {
                    id: format!("release-{}", row.group_id),
                    role: Role::Button,
                    label: format!("Release the holds on {}", row.primary),
                });
            }
        }

        fields.push(Field {
            id: "sign-off".into(),
            role: Role::Button,
            label: if self.view.sign_off_enabled {
                format!(
                    "Sign off {} unsigned medication(s)",
                    self.view.sign_off_count
                )
            } else {
                // Never an empty label, even when the control is unavailable: an unlabelled
                // focusable control is exactly what `assert_complete` refuses.
                "Nothing to sign off".into()
            },
        });

        SemanticNode {
            title: self.title(),
            fields,
        }
    }
}

#[cfg(test)]
mod semantic_tests {
    use super::*;
    use cairn_gui_tab::context::{Capabilities, Context, PatientRef, UserRef};
    use cairn_gui_tab::{Role, Semantic};
    use uuid::Uuid;

    fn ctx() -> Context {
        Context {
            patient: Some(PatientRef {
                uuid: "00000000-0000-0000-0000-000000000001".into(),
                display_name: "Test Patient".into(),
            }),
            user: UserRef {
                actor_id: "kid".into(),
                display_name: "Dr A".into(),
            },
            capabilities: Capabilities::clinician_all(),
        }
    }

    fn fixture_tab() -> MedicationsTab {
        MedicationsTab::new(crate::view::build_view(
            &cairn_medication_view::fixtures::sample_chart(),
        ))
    }

    /// The accessibility bar that cost iced the reference UI: every focusable control
    /// carries a non-empty label and ids are unique.
    #[test]
    fn the_rendered_contract_is_accessibility_complete() {
        fixture_tab()
            .semantics(&ctx())
            .assert_complete()
            .expect("a11y contract must be complete");
    }

    #[test]
    fn every_current_row_contributes_a_labelled_cease_control() {
        let node = fixture_tab().semantics(&ctx());
        let cease_buttons = node
            .fields
            .iter()
            .filter(|f| f.id.starts_with("cease-"))
            .count();
        assert!(
            cease_buttons > 0,
            "each current drug needs its own cease control"
        );
        assert!(
            node.fields
                .iter()
                .filter(|f| f.id.starts_with("cease-"))
                .all(|f| f.label.contains("Stop ")),
            "a bare 'Stop' is ambiguous when read out of table context"
        );
    }

    /// ADR-0081: every hold, a ceased line's reason, and the controls that write a hold are
    /// labelled buttons — with the labels holds.js gives them (the contract must not drift:
    /// this pins the Rust half, the tauri crate's `the_w_is_a_button_whose_label_is_its_reason`
    /// the JS half).
    #[test]
    fn every_hold_and_hold_control_is_a_labelled_button() {
        let view = crate::view::build_view(&cairn_medication_view::fixtures::sample_chart());
        let node = MedicationsTab::new(view.clone()).semantics(&ctx());
        let find = |id: &str| node.fields.iter().find(|f| f.id == id);
        let mut holds = 0;
        for row in &view.rows {
            for h in &row.holds {
                holds += 1;
                let f = find(&format!("hold-{}", h.withhold_event_id)).expect("hold button");
                assert_eq!(f.role, Role::Button);
                // What holds.js sets: the visible text, then the reason (label in name).
                assert_eq!(f.label, format!("{} — {}", h.symbol, h.detail));
            }
            // A line with a stop reason (ceased, or current with a stopped member, #861): its
            // status word is a button, labelled likewise.
            assert_eq!(
                find(&format!("cessation-{}", row.group_id)).map(|f| (f.role, f.label.clone())),
                row.cessation_detail
                    .as_ref()
                    .map(|why| (Role::Button, format!("{} — {}", row.status_label, why)))
            );
            // The row's one utterance carries each hold's symbol and a cessation's reason.
            let spoken = &find(&format!("row-{}", row.group_id)).expect("row").label;
            for h in &row.holds {
                assert!(spoken.contains(&h.symbol), "{spoken}");
            }
            if let Some(why) = &row.cessation_detail {
                assert!(spoken.contains(why), "{spoken}");
            }
            assert_eq!(
                find(&format!("withhold-{}", row.group_id)).map(|f| f.label.clone()),
                row.current.then(|| format!("Withhold {}", row.primary))
            );
            assert_eq!(
                find(&format!("release-{}", row.group_id)).map(|f| f.label.clone()),
                (!row.holds.is_empty()).then(|| format!("Release the holds on {}", row.primary))
            );
        }
        assert!(holds >= 2, "the fixture must carry holds");
        assert!(view.rows.iter().any(|r| r.cessation_detail.is_some()));
        node.assert_complete()
            .expect("a11y contract must be complete");
    }

    /// ADR-0060 decision 2 at the accessibility layer. A warning rendered only as a
    /// coloured banner is invisible to a screen-reader user, so the incomplete-chart and
    /// withheld-line reports must exist as announced fields — otherwise the one clinician
    /// most dependent on the announcement is the one who never hears the chart is missing a
    /// drug.
    #[test]
    fn the_chart_warnings_are_announced_not_merely_displayed() {
        let node = fixture_tab().semantics(&ctx());
        let labels: Vec<&str> = node.fields.iter().map(|f| f.label.as_str()).collect();
        assert!(
            labels.iter().any(|l| l.contains("INCOMPLETE")),
            "the invisible-group warning must be in the a11y tree: {labels:?}"
        );
        assert!(
            labels.iter().any(|l| l.contains("will NOT be signed")),
            "the withheld-line warning must be in the a11y tree: {labels:?}"
        );
        // #848: a drug of this patient's on another chart's line has no row to be heard on.
        assert!(
            labels
                .iter()
                .any(|l| l.contains("on another chart hold something")),
            "the elsewhere warning must be in the a11y tree: {labels:?}"
        );
    }

    /// A healthy chart must not announce warnings it does not have — the same
    /// "quiet unless there is something to say" rule the view model follows.
    #[test]
    fn a_healthy_chart_announces_no_warnings() {
        let node = MedicationsTab::new(crate::view::build_view(
            &cairn_medication_view::PatientMedicationList::empty(
                cairn_medication_view::ChartSet::single(Uuid::from_u128(1)),
            ),
        ))
        .semantics(&ctx());
        assert!(node
            .fields
            .iter()
            .all(|f| !f.label.contains("INCOMPLETE") && !f.label.contains("will NOT be signed")));
    }

    /// ADR-0076 decision 1 at the accessibility layer: on a combined list, WHERE a drug was
    /// recorded is part of what the line says, so it rides the row's one utterance — a
    /// screen-reader user must not have to hunt for which chart a line came from.
    #[test]
    fn a_linked_row_announces_its_source_chart() {
        let mut list = cairn_medication_view::fixtures::sample_chart();
        let other = Uuid::from_u128(0xB);
        list.charts = cairn_medication_view::ChartSet::new([Uuid::from_u128(1), other]).unwrap();
        list.rows[0].source_charts = vec![other];
        let node = MedicationsTab::new(crate::view::build_view(&list)).semantics(&ctx());
        let first_row = node
            .fields
            .iter()
            .find(|f| f.role == Role::ListItem)
            .expect("a row");
        // #691: by its short tag (the header's "Chart B — …" line), never a uuid on every line.
        assert!(
            first_row.label.contains("— recorded on chart B,"),
            "{}",
            first_row.label
        );
        assert!(
            !first_row.label.contains(&other.to_string()),
            "{}",
            first_row.label
        );
    }

    /// Ruling R26: the row's utterance says the dose cell the screen shows (R21/R25), so a line
    /// with directions but no structured dose is heard as "1g IV stat", never "dose not recorded".
    #[test]
    fn a_row_announces_the_dose_cell_it_shows() {
        let mut list = cairn_medication_view::fixtures::sample_chart();
        list.rows[0].dose_amount = None;
        list.rows[0].dose_unit = None;
        list.rows[0].sig = Some("1g IV stat".into());
        let view = crate::view::build_view(&list);
        let node = MedicationsTab::new(view.clone()).semantics(&ctx());
        let spoken = &node
            .fields
            .iter()
            .find(|f| f.id == format!("row-{}", view.rows[0].group_id))
            .expect("a row")
            .label;
        assert!(spoken.contains(&view.rows[0].dose_cell), "{spoken}");
        assert!(spoken.contains("1g IV stat"), "{spoken}");
        assert!(!spoken.contains("dose not recorded"), "{spoken}");
    }

    /// ADR-0076 decision 1 at the accessibility layer (#694): a combined record's member identity
    /// lines are announced, the list under the label the markup gives it, and before the chart
    /// warnings and the rows — the order the header draws them in.
    #[test]
    fn a_combined_record_announces_each_members_identity_line_first() {
        let lines = vec![
            "Ann · born 1950-01-01 · identity under-review · chart A".to_string(),
            "Anne · born 1950-01-01 · identity confirmed · chart B".to_string(),
        ];
        let node = fixture_tab()
            .with_members(lines.clone(), None)
            .semantics(&ctx());
        let at = |id: &str| node.fields.iter().position(|f| f.id == id);
        let list = &node.fields[at("linked-charts").expect("the member list")];
        assert_eq!(list.role, Role::List);
        assert_eq!(list.label, LINKED_CHARTS_LABEL);
        for (i, line) in lines.iter().enumerate() {
            let item = &node.fields[at(&format!("linked-chart-{i}")).expect("a member line")];
            // A fixed message, never the line: a member line carries a name and a date of birth.
            assert!(
                item.role == Role::ListItem && &item.label == line,
                "member line {i} is announced as given"
            );
        }
        assert!(at("linked-chart-1") < at("chart-incomplete"));
        assert!(at("linked-charts-error").is_none());
        node.assert_complete()
            .expect("a11y contract must be complete");
    }

    /// #694: when the member identities could not be read, the warning that stands where their
    /// lines would be is announced — it is the only place an under-review member would have
    /// said so — and it too comes before the chart warnings and the rows.
    #[test]
    fn a_member_read_failure_is_announced_not_merely_displayed() {
        let warning = "The linked charts' names … could not be read".to_string();
        let node = fixture_tab()
            .with_members(vec![], Some(warning.clone()))
            .semantics(&ctx());
        let at = |id: &str| node.fields.iter().position(|f| f.id == id);
        let field = &node.fields[at("linked-charts-error").expect("the warning")];
        assert_eq!((field.role, &field.label), (Role::Heading, &warning));
        assert!(at("linked-charts-error") < at("chart-incomplete"));
        assert!(at("linked-charts").is_none(), "no member lines were read");
    }

    /// A chart linked to nothing announces no link: no member list, no member warning.
    #[test]
    fn a_single_chart_announces_no_members() {
        let node = fixture_tab().semantics(&ctx());
        assert!(node
            .fields
            .iter()
            .all(|f| !f.id.starts_with("linked-chart")));
    }

    /// The sign-off control is always present and always labelled, even when it is
    /// unavailable: an unlabelled focusable control is exactly what `assert_complete`
    /// refuses, and a button that vanishes is a control the clinician cannot find again.
    #[test]
    fn the_sign_off_control_is_labelled_even_when_there_is_nothing_to_sign() {
        let node = MedicationsTab::new(crate::view::build_view(
            &cairn_medication_view::PatientMedicationList::empty(
                cairn_medication_view::ChartSet::single(Uuid::from_u128(1)),
            ),
        ))
        .semantics(&ctx());
        let button = node
            .fields
            .iter()
            .find(|f| f.id == "sign-off")
            .expect("the gesture control must always exist");
        assert_eq!(button.role, Role::Button);
        assert!(!button.label.trim().is_empty());
    }
}
