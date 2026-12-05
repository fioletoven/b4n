pub use self::core::{
    ALL_NAMESPACES, CONFIGMAPS, CONTAINERS, CORE_VERSION, CRDS, CRON_JOBS, DAEMON_SETS, DEPLOYMENTS, EVENTS, JOBS, NAMESPACES,
    NODES, PODS, PV, PVC, REPLICA_SETS, SECRETS, SERVICE_ACCOUNTS, SERVICES, STATEFUL_SETS,
};
pub use self::core::{
    ContainerRef, ContainerType, DrainOptions, Kind, Namespace, PodConsumerFilter, Port, PortProtocol, PropagationPolicy,
    ResourceRef, ResourceRefFilter, ResourceTag, is_builtin_api_group,
};
pub use self::discovery::{BgDiscovery, DiscoveryList, convert_to_vector};
pub use self::pod_wait::wait_for_deletion;
pub use self::watcher::{BgObserver, BgObserverError, BgObserverState, InitData, ObserverResult};
pub use kube::discovery::Scope;

pub mod client;
pub mod crds;
pub mod files;
pub mod plugins;
pub mod stats;
pub mod status;
pub mod utils;

mod core;
mod discovery;
mod pod_wait;
mod watcher;
