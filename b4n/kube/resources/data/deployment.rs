use b4n_kube::ResourceTag;
use b4n_kube::utils::get_match_labels;
use b4n_tui::table::{Column, Header, NAMESPACE};
use kube::api::DynamicObject;
use std::rc::Rc;

use crate::kube::resources::{ResourceData, replica_set::REPLICASET_REVISION};
use crate::ui::widgets::table::Cell;

/// Returns [`ResourceData`] for the `deployment` kubernetes resource.
pub fn data(object: &DynamicObject) -> ResourceData {
    let status = &object.data["status"];
    let replicas = status["replicas"].as_u64().unwrap_or_default();
    let ready = status["readyReplicas"].as_u64().unwrap_or_default();
    let updated = status["updatedReplicas"].as_u64().unwrap_or_default();
    let available = status["availableReplicas"].as_u64().unwrap_or_default();
    let revision = object.metadata.annotations.as_ref().and_then(|a| a.get(REPLICASET_REVISION));
    let is_terminating = object.metadata.deletion_timestamp.is_some();
    let desired_replicas = object.data["spec"]["replicas"]
        .as_i64()
        .and_then(|replicas| i32::try_from(replicas).ok());
    let mut tags = get_match_labels(object).into_vec();
    if let Some(replicas) = desired_replicas {
        tags.push(ResourceTag::Replicas(replicas));
    }

    let values: [Cell; 4] = [
        revision.map_or("", |v| v).into(),
        format!("{ready}/{replicas}").into(),
        format!("{updated}/{replicas}").into(),
        format!("{available}/{replicas}").into(),
    ];

    ResourceData::new(Box::new(values), is_terminating).with_tags(tags.into_boxed_slice())
}

/// Returns [`Header`] for the `deployment` kubernetes resource.
pub fn header() -> Header {
    Header::from(
        NAMESPACE,
        Some(Box::new([
            Column::fixed("REVISION", 3, true),
            Column::fixed("READY", 6, true),
            Column::fixed("UPDATED", 8, true),
            Column::fixed("AVAILABLE", 10, true),
        ])),
        Rc::new([' ', 'N', 'R', 'U', 'V', 'A']),
    )
}
