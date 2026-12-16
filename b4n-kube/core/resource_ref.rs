use k8s_openapi::jiff::Timestamp;
use kube::{api::ApiResource, discovery::Scope};
use std::fmt::Display;

use crate::{Kind, Namespace, PODS, core::PodConsumerFilter};

/// Reference to the pods container in a k8s cluster.
#[derive(Debug, Clone, PartialEq)]
pub struct ContainerRef {
    pub name: String,
    pub namespace: Namespace,
    pub container: Option<String>,
    pub kind: ContainerType,
    pub finished_at: Option<Timestamp>,
}

impl ContainerRef {
    /// Creates new [`ContainerRef`] instance.\
    /// **Note** that it checks if container name starts with `i:` and removes this prefix.
    pub fn new(name: String, namespace: Namespace, container: Option<ResourceTag>) -> Self {
        match container {
            Some(ResourceTag::Container(container, kind, finished_at)) => Self {
                name,
                namespace,
                container: Some(container),
                kind,
                finished_at,
            },
            _ => Self {
                name,
                namespace,
                container: None,
                kind: ContainerType::Regular,
                finished_at: None,
            },
        }
    }

    /// Creates new simple [`ContainerRef`] instance.
    pub fn simple(name: String, namespace: Namespace, container: Option<String>) -> Self {
        Self {
            name,
            namespace,
            container,
            kind: ContainerType::Regular,
            finished_at: None,
        }
    }
}

impl From<ResourceRef> for ContainerRef {
    fn from(value: ResourceRef) -> Self {
        Self::simple(value.name.unwrap_or_default(), value.namespace, value.container)
    }
}

/// Points to the specific kubernetes resource.\
/// **Note** that it can also point to the specific container or all containers in a pod.
#[derive(Default, Debug, Clone, PartialEq)]
pub struct ResourceRef {
    pub kind: Kind,
    pub namespace: Namespace,
    pub name: Option<String>,
    pub uid: Option<String>,
    pub filter: Option<ResourceRefFilter>,
    pub container: Option<String>,
    all_containers: bool,
}

impl ResourceRef {
    /// Creates new [`ResourceRef`] for a Kubernetes resource expressed as `kind` and `namespace`.
    pub fn new(resource_kind: Kind, resource_namespace: Namespace) -> Self {
        Self {
            kind: resource_kind,
            namespace: resource_namespace,
            ..Default::default()
        }
    }

    /// Creates new [`ResourceRef`] for a Kubernetes resource that is narrowed down by the given `filter`.
    pub fn filtered(resource_kind: Kind, resource_namespace: Namespace, filter: ResourceRefFilter) -> Self {
        Self {
            kind: resource_kind,
            namespace: resource_namespace,
            filter: Some(filter),
            ..Default::default()
        }
    }

    /// Creates new [`ResourceRef`] for a Kubernetes named resource expressed as `kind`, `namespace` and `name`.
    pub fn named(resource_kind: Kind, resource_namespace: Namespace, resource_name: String) -> Self {
        Self {
            kind: resource_kind,
            namespace: resource_namespace,
            name: Some(resource_name),
            ..Default::default()
        }
    }

    /// Creates new [`ResourceRef`] for a Kubernetes pod container.
    pub fn container(pod_name: String, pod_namespace: Namespace, container_name: String) -> Self {
        Self {
            kind: PODS.into(),
            namespace: pod_namespace,
            name: Some(pod_name),
            container: Some(container_name),
            ..Default::default()
        }
    }

    /// Creates new [`ResourceRef`] for a Kubernetes pod containers.
    pub fn containers(pod_name: String, pod_namespace: Namespace) -> Self {
        Self {
            kind: PODS.into(),
            namespace: pod_namespace,
            name: Some(pod_name),
            all_containers: true,
            ..Default::default()
        }
    }

    /// Adds uid to the [`ResourceRef`] instance.
    pub fn with_uid(mut self, uid: String) -> Self {
        self.uid = Some(uid);
        self
    }

    /// Returns `true` if [`ResourceRef`] points to a specific container or containers.
    pub fn is_container(&self) -> bool {
        self.all_containers || self.container.is_some()
    }

    /// Returns `true` if [`ResourceRef`] points to a filtered resource.
    pub fn is_filtered(&self) -> bool {
        self.filter.is_some()
    }

    /// Returns `true` if [`ResourceRef`] is equal to `other` considering specified `scope`.
    pub fn is_equal(&self, other: &ResourceRef, scope: &Scope) -> bool {
        self.kind == other.kind
            && (*scope == Scope::Cluster || self.namespace == other.namespace)
            && self.name == other.name
            && self.filter == other.filter
            && self.container == other.container
            && self.all_containers == other.all_containers
    }
}

impl From<&ApiResource> for ResourceRef {
    fn from(value: &ApiResource) -> Self {
        Self {
            kind: Kind::new(&value.plural, &value.group, &value.version),
            namespace: Namespace::all(),
            ..Default::default()
        }
    }
}

/// Optional filter for [`ResourceRef`] that can narrow down resources list.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct ResourceRefFilter {
    pub name: Option<String>,
    pub fields: Option<String>,
    pub labels: Option<String>,
    pub used_by: Option<PodConsumerFilter>,
}

impl ResourceRefFilter {
    /// Creates new [`ResourceRefFilter`] instance from `name` and involved object's `uid`.
    pub fn involved(name: String, uid: &str) -> Self {
        Self {
            name: Some(name),
            fields: Some(format!("involvedObject.uid={uid}")),
            ..Default::default()
        }
    }

    /// Creates new [`ResourceRefFilter`] instance for a given `name` and `node_name`.
    pub fn node(name: String, node_name: &str) -> Self {
        Self {
            name: Some(name),
            fields: Some(format!("spec.nodeName={node_name}")),
            ..Default::default()
        }
    }

    /// Creates new [`ResourceRefFilter`] instance for a given `name` and `job_name`.
    pub fn job(name: String, job_name: &str) -> Self {
        Self {
            name: Some(name),
            labels: Some(format!("job-name={job_name}")),
            ..Default::default()
        }
    }

    /// Creates new [`ResourceRefFilter`] instance for a given `name` and `labels`.
    pub fn labels(name: String, labels: String) -> Self {
        Self {
            name: Some(name),
            labels: Some(labels),
            ..Default::default()
        }
    }

    /// Creates new [`ResourceRefFilter`] that is a client-side filter for Pods consuming the given resource.
    pub fn used_by(kind: Kind, name: String, namespace: Namespace, symbol: char) -> Self {
        Self {
            name: Some(format!("{symbol} {name}")),
            used_by: Some(PodConsumerFilter::new(kind, name, namespace)),
            ..Default::default()
        }
    }

    /// Gets unique string that can be used as a key fragment.
    pub fn get_key(&self) -> String {
        if let Some(filter) = &self.used_by {
            return filter.get_key();
        }

        if self.fields.is_none() && self.labels.is_none() && self.name.is_none() {
            return String::new();
        }

        format!(
            "{}/{}/{}",
            self.fields.as_deref().unwrap_or_default(),
            self.labels.as_deref().unwrap_or_default(),
            self.name.as_deref().unwrap_or_default()
        )
    }
}

/// Pod container type.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ContainerType {
    Regular,
    Init,
    Ephemeral,
}

impl Display for ContainerType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ContainerType::Regular => write!(f, "Regular"),
            ContainerType::Init => write!(f, "Init"),
            ContainerType::Ephemeral => write!(f, "Ephemeral"),
        }
    }
}

/// Possible resource tags.
#[derive(Debug, Clone, PartialEq)]
pub enum ResourceTag {
    MatchLabels(String),
    Container(String, ContainerType, Option<Timestamp>),
    CpuStatistics(String),
    MemoryStatistics(String),
    Scope(Scope),
    Unschedulable,
    Replicas(i32),
}
