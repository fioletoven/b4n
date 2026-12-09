use b4n_common::random_uuid;
use kube::api::{ApiResource, DynamicObject};
use kube::discovery::{ApiCapabilities, Scope, verbs};
use std::collections::HashSet;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};

use crate::crds::CrdColumns;
use crate::utils::get_object_uid;
use crate::{CONTAINERS, PodConsumerFilter, ResourceRef};

pub type ObserverResultSender = UnboundedSender<Box<ObserverResult<DynamicObject>>>;
pub type ObserverResultReceiver = UnboundedReceiver<Box<ObserverResult<DynamicObject>>>;

/// Allows to emit filtered results by the observer.
pub struct ResultEmitter {
    sender: ObserverResultSender,
    filter: Option<PodConsumerFilter>,
    consumers: HashSet<String>,
}

impl ResultEmitter {
    /// Creates new [`ResultEmitter`] instance.
    pub fn new(sender: ObserverResultSender, filter: Option<PodConsumerFilter>) -> Self {
        Self {
            sender,
            filter,
            consumers: HashSet::new(),
        }
    }

    /// Emits observer result using [`ObserverResultSender`].
    pub fn send(&mut self, result: ObserverResult<DynamicObject>) {
        if let Some(result) = self.apply_filter(result) {
            let _ = self.sender.send(Box::new(result));
        }
    }

    fn apply_filter(&mut self, result: ObserverResult<DynamicObject>) -> Option<ObserverResult<DynamicObject>> {
        let Some(filter) = &self.filter else {
            return Some(result);
        };

        match result {
            ObserverResult::Init(data) => {
                self.consumers.clear();
                Some(ObserverResult::Init(data))
            },
            ObserverResult::InitDone => Some(ObserverResult::InitDone),
            ObserverResult::Apply(object) => {
                let uid = get_object_uid(&object);
                if filter.matches(&object) {
                    self.consumers.insert(uid);
                    Some(ObserverResult::Apply(object))
                } else if self.consumers.remove(&uid) {
                    // object used to match but no longer does
                    Some(ObserverResult::Delete(object))
                } else {
                    None
                }
            },
            ObserverResult::Delete(object) => {
                let uid = get_object_uid(&object);
                (self.consumers.is_empty() || self.consumers.remove(&uid)).then_some(ObserverResult::Delete(object))
            },
        }
    }
}

/// Background observer result.
pub enum ObserverResult<T> {
    Init(Box<InitData>),
    InitDone,
    Apply(T),
    Delete(T),
}

impl<T> ObserverResult<T> {
    /// Creates new [`ObserverResult`] for resource.
    pub fn new(resource: T, is_delete: bool) -> Self {
        if is_delete {
            Self::Delete(resource)
        } else {
            Self::Apply(resource)
        }
    }
}

/// Data that is returned when [`BgObserver`] starts watching resource.
#[derive(Debug, Clone)]
pub struct InitData {
    pub uuid: String,
    pub resource: ResourceRef,
    pub kind: String,
    pub kind_plural: String,
    pub group: String,
    pub version: String,
    pub scope: Scope,
    pub crd: Option<CrdColumns>,
    pub has_metrics: bool,
    pub is_editable: bool,
    pub is_creatable: bool,
    pub is_deletable: bool,
}

impl Default for InitData {
    fn default() -> Self {
        Self {
            uuid: String::new(),
            resource: ResourceRef::default(),
            kind: String::new(),
            kind_plural: String::new(),
            group: String::new(),
            version: String::new(),
            scope: Scope::Cluster,
            crd: None,
            has_metrics: false,
            is_editable: false,
            is_creatable: false,
            is_deletable: false,
        }
    }
}

impl InitData {
    /// Creates new initial data for [`ObserverResult`].
    pub fn new(rt: &ResourceRef, ar: &ApiResource, cap: &ApiCapabilities, crd: Option<CrdColumns>, has_metrics: bool) -> Self {
        let kind = if rt.is_container() { "Container" } else { ar.kind.as_str() };
        let kind_plural = if rt.is_container() { CONTAINERS } else { ar.plural.as_str() };
        Self {
            uuid: random_uuid(),
            resource: rt.clone(),
            kind: kind.to_owned(),
            kind_plural: kind_plural.to_lowercase(),
            group: ar.group.clone(),
            version: ar.version.clone(),
            scope: cap.scope.clone(),
            crd,
            has_metrics,
            is_editable: cap.supports_operation(verbs::PATCH),
            is_creatable: cap.supports_operation(verbs::CREATE),
            is_deletable: cap.supports_operation(verbs::DELETE),
        }
    }

    /// Creates new simple initial data for [`ObserverResult`].
    pub fn simple(resource: ResourceRef, kind: String, kind_plural: String) -> Self {
        Self {
            uuid: random_uuid(),
            resource,
            kind,
            kind_plural,
            ..Default::default()
        }
    }
}
