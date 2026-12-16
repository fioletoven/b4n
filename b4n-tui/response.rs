use b4n_config::PluginRef;
use b4n_config::symbols::Symbols;
use b4n_kube::files::TransferContext;
use b4n_kube::plugins::PluginContext;
use b4n_kube::{ContainerRef, DrainOptions, PropagationPolicy, ResourceRef, ResourceRefFilter, ResourceTag, Scope};

use crate::TuiEvent;

/// UI object that is responsive and can process TUI key/mouse events.
pub trait Responsive {
    /// Process UI key or mouse event.
    fn process_event(&mut self, event: &TuiEvent) -> ResponseEvent;
}

/// Data for [`ResponseEvent::ViewScoped`] event.
#[derive(Debug, Clone, PartialEq)]
pub struct ScopeData {
    pub header: Scope,
    pub list: Scope,
    pub filter: ResourceRefFilter,
}

impl ScopeData {
    /// Creates new [`ScopeData`] instance with the same scope for both header and list.
    pub fn scope(scope: Scope) -> Self {
        Self {
            header: scope.clone(),
            list: scope,
            filter: ResourceRefFilter::default(),
        }
    }

    /// Creates new [`ScopeData`] instance that shows namespace column.
    pub fn namespace_visible(filter: ResourceRefFilter) -> Self {
        Self {
            header: Scope::Namespaced,
            list: Scope::Namespaced,
            filter,
        }
    }

    /// Creates new [`ScopeData`] instance that hides namespace column.
    pub fn namespace_hidden(filter: ResourceRefFilter) -> Self {
        Self {
            header: Scope::Namespaced,
            list: Scope::Cluster,
            filter,
        }
    }
}

/// Data for items to select (highlight) on the resource list.
#[derive(Debug, Clone, PartialEq)]
pub enum ToSelectData {
    Some(String, String),
    None,
}

impl ToSelectData {
    /// Creates new `Some` variant of `ToSelectData`.
    pub fn new(name: impl Into<String>, namespace: Option<impl Into<String>>) -> Self {
        Self::Some(name.into(), namespace.map(Into::into).unwrap_or_default())
    }
}

impl From<Option<(&str, &str)>> for ToSelectData {
    fn from(value: Option<(&str, &str)>) -> Self {
        value.map_or(ToSelectData::None, |(name, group)| ToSelectData::new(name, Some(group)))
    }
}

/// Ephemeral container data.
#[derive(Debug, Clone, PartialEq)]
pub struct EphemeralContainer {
    pub name: String,
    pub image: String,
    pub command: String,
    pub target: Option<String>,
}

/// Terminal UI Response Event.
#[derive(Default, Debug, Clone, PartialEq)]
pub enum ResponseEvent {
    #[default]
    NotHandled,
    Handled,
    Cancelled,
    Accepted,
    Changed,
    Action(&'static str),

    ExitApplication,

    Change(String, String),
    ChangeAndSelect(String, String, ToSelectData),
    ChangeAndSelectPrev(String, String, ToSelectData),
    ChangeKind(String),
    ChangeKindAndSelect(String, ToSelectData),
    ChangeNamespace(String),
    ChangeContext(String, Option<String>),
    ChangeTheme(String),
    ChangeSymbols(Symbols),

    ViewPreviousResource,
    ViewContainers(String, String),
    ViewInvolved(String, String, ToSelectData),
    ViewScoped(String, Option<String>, ToSelectData, ScopeData),
    ViewScopedPrev(String, Option<String>, ToSelectData, ScopeData),
    ViewNamespaces,
    ListNamespaces,

    ListKubeContexts,
    ListThemes,
    ListSymbols,
    ListResourcePorts(ResourceRef),

    AskDeleteResources,
    DeleteResources(PropagationPolicy, bool, bool),
    SanitizePods,

    NewYaml(ResourceRef, bool),
    ViewYaml(ResourceRef, bool, bool),
    ViewLogs(ResourceRef, Option<Vec<ResourceTag>>),
    ViewPreviousLogs(ResourceRef, Option<Vec<ResourceTag>>),
    Describe(ResourceRef),

    InjectContainer(ResourceRef, EphemeralContainer),
    AttachContainer(ResourceRef),
    OpenShell(ResourceRef),
    OpenNodeShell(String),
    CordonNode(String, bool),
    DrainNode(String, DrainOptions),
    RollbackDeployment(ResourceRef),
    ScaleDeployment(ResourceRef, i32),
    ShowPortForwards,
    PortForward(ResourceRef, u16, u16, String),

    PluginAction(PluginRef),
    RunPlugin(String, PluginContext),
    TransferFile(ContainerRef, TransferContext),
}

impl ResponseEvent {
    /// Returns `true` if [`ResponseEvent`] is an action matching the provided name.
    pub fn is_action(&self, name: &str) -> bool {
        if let ResponseEvent::Action(action) = self {
            *action == name
        } else {
            false
        }
    }

    /// Conditionally transforms a [`ResponseEvent`] into a new [`ResponseEvent`], consuming the original.\
    /// **Note** that the transformation is performed by the `f` closure, which is executed **only** if the event
    /// is an action matching the specified `name`.
    pub fn when_action_then<F>(self, name: &str, f: F) -> Self
    where
        F: FnOnce() -> Self,
    {
        if self.is_action(name) { f() } else { self }
    }

    /// Conditionally transforms a [`ResponseEvent`] into a new [`ResponseEvent`], consuming the original.\
    /// **Note** that the transformation is performed by the `f` closure, which is executed **only** if the event
    /// matches the specified `other` event.
    pub fn when_event_then<F>(self, other: &ResponseEvent, f: F) -> Self
    where
        F: FnOnce() -> Self,
    {
        if &self == other { f() } else { self }
    }
}
