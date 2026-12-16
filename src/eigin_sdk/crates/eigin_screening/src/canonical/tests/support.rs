use crate::{canonical::PreparedInput, *};

pub(super) fn prepare(input: Input<'_>) -> PreparedInput<'_> {
    PreparedInput::new(
        Identity {
            revision_id: "r1".into(),
            part_id: "excerpt".into(),
            provenance: Provenance {
                origin: Origin::External,
                sources: vec![],
            },
        },
        input,
    )
}

pub(super) fn report(input: &PreparedInput, findings: Vec<Finding>) -> Assessment {
    Assessment::from_prepared(
        input,
        &["example"],
        [("example".into(), CheckState::Completed(findings))].into(),
    )
    .unwrap()
}
