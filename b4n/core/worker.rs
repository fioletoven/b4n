use anyhow::Result;
use b4n_common::NotificationSink;
use b4n_config::symbols::Symbols;
use b4n_config::themes::YamlSyntaxColors;
use b4n_config::{Config, History, Plugin, SyntaxData};
use b4n_kube::client::KubernetesClient;
use b4n_kube::crds::{CrdObserver, SharedCrdsList};
use b4n_kube::files::TransferContext;
use b4n_kube::plugins::PluginContext;
use b4n_kube::stats::BgStatistics;
use b4n_kube::utils::{get_plural, get_resource};
use b4n_kube::{
    BgDiscovery, BgObserverError, CRDS, ContainerRef, DiscoveryList, DrainOptions, Kind, NAMESPACES, Namespace, PODS, ResourceRef,
};
use b4n_tasks::commands::{
    Command, CordonNodeCommand, CreateJobCommand, CreateNodeShellCommand, DeleteResourcesCommand, DeleteResourcesOptions,
    DrainNodeCommand, EphemeralContainerConfig, GetNewResourceYamlCommand, GetResourceYamlCommand, InjectContainerCommand,
    InstallMissingResourcesCommand, ListResourcePortsCommand, RollbackDeploymentCommand, RunPluginCommand,
    SaveConfigurationCommand, SaveContentCommand, ScaleDeploymentCommand, SetNewResourceYamlCommand, SetNewResourceYamlOptions,
    SetResourceYamlCommand, SetResourceYamlOptions, TransferFileCommand,
};
use b4n_tasks::{BgExecutor, TaskResult};
use b4n_tasks::{BgHighlighter, HighlightRequest, PortForwarder};
use b4n_tui::EphemeralContainer;
use kube::discovery::{Scope, verbs};
use std::{cell::RefCell, collections::HashMap, net::SocketAddr, path::PathBuf, rc::Rc};
use tokio::{runtime::Handle, sync::mpsc::UnboundedSender};
use tokio_util::sync::CancellationToken;

use crate::core::ConnectionState;
use crate::kube::kinds::{KindItem, KindsList};
use crate::kube::resources::ResourceObserver;
use crate::ui::views::PortForwardItem;

pub type SharedBgWorker = Rc<RefCell<BgWorker>>;

/// Possible errors from [`BgWorkerError`].
#[derive(thiserror::Error, Debug)]
pub enum BgWorkerError {
    /// There is no kubernetes client to use.
    #[error("kubernetes client is not provided")]
    NoKubernetesClient,

    /// The background observer returned an error.
    #[error("background observer error")]
    BgObserverError(#[from] BgObserverError),
}

/// Keeps together all application background tasks.
pub struct BgWorker {
    pub namespaces: ResourceObserver,
    pub resources: ResourceObserver,
    pub statistics: BgStatistics,
    runtime: Handle,
    crds: CrdObserver,
    crds_list: SharedCrdsList,
    forwarder: PortForwarder,
    executor: BgExecutor,
    highlighter: BgHighlighter,
    discovery: BgDiscovery,
    discovery_list: Option<DiscoveryList>,
    client: Option<KubernetesClient>,
    footer_tx: NotificationSink,
    is_crds_list_ready: bool,
}

impl BgWorker {
    /// Creates new [`BgWorker`] instance.
    pub fn new(runtime: Handle, footer_tx: NotificationSink, syntax_data: SyntaxData) -> Self {
        let crds_list = Rc::new(RefCell::new(Vec::new()));
        let statistics = BgStatistics::new(runtime.clone(), footer_tx.clone());
        Self {
            namespaces: ResourceObserver::new(runtime.clone(), Rc::clone(&crds_list), statistics.share(), None),
            resources: ResourceObserver::new(
                runtime.clone(),
                Rc::clone(&crds_list),
                statistics.share(),
                Some(footer_tx.clone()),
            ),
            statistics,
            runtime: runtime.clone(),
            crds: CrdObserver::new(runtime.clone()),
            crds_list,
            forwarder: PortForwarder::new(runtime.clone(), footer_tx.clone()),
            executor: BgExecutor::new(runtime.clone()),
            highlighter: BgHighlighter::new(syntax_data),
            discovery: BgDiscovery::new(runtime, footer_tx.clone()),
            discovery_list: None,
            client: None,
            footer_tx,
            is_crds_list_ready: false,
        }
    }

    /// Starts (or restarts) all background tasks that application requires to work.
    pub fn start(
        &mut self,
        client: KubernetesClient,
        initial_discovery_list: DiscoveryList,
        resource: ResourceRef,
    ) -> Result<Scope, BgWorkerError> {
        self.is_crds_list_ready = false;

        self.discovery_list = Some(initial_discovery_list);
        self.discovery.start(&client);

        let namespaces = Kind::from(NAMESPACES);
        let discovery = get_resource(self.discovery_list.as_ref(), &namespaces);
        self.namespaces
            .start(&client, ResourceRef::new(namespaces, Namespace::default()), discovery, true)?;

        let discovery = get_resource(self.discovery_list.as_ref(), &resource.kind);
        let scope = self.resources.start(&client, resource, discovery, false)?;

        let discovery = get_resource(self.discovery_list.as_ref(), &Kind::from(CRDS));
        self.crds.start(&client, discovery)?;

        self.statistics
            .start(&client, self.discovery_list.as_ref(), self.resources.initial_namespace());

        self.client = Some(client);

        Ok(scope)
    }

    /// Restarts (if needed) the resources observer to change observed resource and namespace.
    pub fn restart(&mut self, resource: ResourceRef) -> Result<Scope, BgWorkerError> {
        if let Some(client) = &self.client {
            self.statistics
                .change_namespace(client, self.discovery_list.as_ref(), &resource.namespace);
            let discovery = get_resource(self.discovery_list.as_ref(), &resource.kind);
            Ok(self.resources.restart(client, resource, discovery, false)?)
        } else {
            Err(BgWorkerError::NoKubernetesClient)
        }
    }

    /// Restarts (if needed) the resources observer to change observed resource kind.
    pub fn restart_new_kind(&mut self, kind: Kind, last_namespace: Namespace) -> Result<Scope, BgWorkerError> {
        if let Some(client) = &self.client {
            self.statistics
                .change_namespace(client, self.discovery_list.as_ref(), &last_namespace);
            let discovery = get_resource(self.discovery_list.as_ref(), &kind);
            Ok(self
                .resources
                .restart_new_kind(client, kind, last_namespace, discovery, false)?)
        } else {
            Err(BgWorkerError::NoKubernetesClient)
        }
    }

    /// Restarts (if needed) the resources observer to change observed namespace.
    pub fn restart_new_namespace(&mut self, resource_namespace: Namespace) -> Result<Scope, BgWorkerError> {
        if let Some(client) = &self.client {
            self.statistics
                .change_namespace(client, self.discovery_list.as_ref(), &resource_namespace);
            let discovery = get_resource(self.discovery_list.as_ref(), self.resources.observed_kind())
                .or_else(|| get_resource(self.discovery_list.as_ref(), &PODS.into()));
            Ok(self
                .resources
                .restart_new_namespace(client, resource_namespace, discovery, false)?)
        } else {
            Err(BgWorkerError::NoKubernetesClient)
        }
    }

    /// Restarts (if needed) the resources observer to show pod containers.
    pub fn restart_containers(&mut self, pod_name: String, pod_namespace: Namespace) -> Result<Scope, BgWorkerError> {
        if let Some(client) = &self.client {
            self.statistics
                .change_namespace(client, self.discovery_list.as_ref(), &pod_namespace);
            let discovery = get_resource(self.discovery_list.as_ref(), &PODS.into());
            Ok(self
                .resources
                .restart_containers(client, pod_name, pod_namespace, discovery, false)?)
        } else {
            Err(BgWorkerError::NoKubernetesClient)
        }
    }

    /// Stops all background tasks except the executor one.
    pub fn stop(&mut self) {
        self.namespaces.stop();
        self.resources.stop();
        self.discovery.stop();
        self.crds.stop();
        self.forwarder.stop_all();
        self.statistics.stop();
    }

    /// Stops all background tasks running in the application.
    pub fn stop_all(&mut self) {
        self.namespaces.stop();
        self.resources.stop();
        self.executor.stop_all();
        self.discovery.stop();
        self.crds.stop();
        self.forwarder.stop_all();
        self.statistics.stop();
    }

    /// Cancels all background tasks running in the application.
    pub fn cancel_all(&mut self) {
        self.namespaces.cancel();
        self.resources.cancel();
        self.executor.cancel_all();
        self.discovery.cancel();
        self.crds.cancel();
        self.forwarder.stop_all();
        self.statistics.cancel();
    }

    /// Returns handle to the tokio runtime.
    pub fn runtime_handle(&self) -> &Handle {
        &self.runtime
    }

    /// Returns [`KubernetesClient`].
    pub fn kubernetes_client(&self) -> Option<&KubernetesClient> {
        self.client.as_ref()
    }

    /// Returns [`DiscoveryList`].
    pub fn discovery_list(&self) -> Option<&DiscoveryList> {
        self.discovery_list.as_ref()
    }

    /// Ensures that kind has plural name.
    pub fn ensure_kind_is_plural(&self, kind: Kind) -> Kind {
        if let Some(plural) = get_plural(self.discovery_list.as_ref(), &kind)
            && plural != kind.name()
        {
            Kind::new(plural, kind.group(), kind.version())
        } else {
            kind
        }
    }

    /// Returns list of discovered kubernetes kinds.\
    /// [`KindItem`]s are grouped by api version descending.
    pub fn get_kinds_list(&self) -> Option<Vec<KindItem>> {
        self.discovery_list.as_ref().map(|discovery| {
            let mut grouped = HashMap::<&str, Vec<(&str, &str)>>::with_capacity(discovery.len());
            for item in discovery.iter().filter(|(_, cap)| cap.supports_operation(verbs::LIST)) {
                grouped
                    .entry(&item.0.plural)
                    .and_modify(|i| i.push((&item.0.group, &item.0.version)))
                    .or_insert_with(|| vec![(&item.0.group, &item.0.version)]);
            }

            let mut all = Vec::<KindItem>::with_capacity(discovery.len());
            for key in grouped.keys() {
                let count = grouped[key].len();
                for item in &grouped[key] {
                    all.push(KindItem::new(item.0, (*key).to_owned(), item.1).with_multiple_groups(count > 1));
                }
            }

            KindsList::recalculate_versions(all)
        })
    }

    /// Returns list of [`PortForwardItem`] items.\
    /// **Note** that it also removes all finished tasks in forwarder.
    pub fn get_port_forwards_list(&mut self, namespace: &Namespace) -> Vec<PortForwardItem> {
        self.forwarder.cleanup_tasks();
        self.forwarder
            .tasks()
            .iter()
            .filter(|t| namespace.is_all() || t.resource.namespace == *namespace)
            .map(PortForwardItem::from)
            .collect()
    }

    /// Returns list of [`ResourceRef`] references.\
    /// **Note** that it also removes all finished tasks in forwarder.
    pub fn get_port_forward_refs(&mut self, namespace: &Namespace) -> Vec<&ResourceRef> {
        self.forwarder.cleanup_tasks();
        self.forwarder
            .tasks()
            .iter()
            .filter(|t| namespace.is_all() || t.resource.namespace == *namespace)
            .map(|f| &f.resource)
            .collect()
    }

    /// Returns current generation counter of the port forwards list.\
    /// **Note** that it can be used only to detect add or remove changes on the list.
    pub fn port_forwards_list_generation(&self) -> u16 {
        self.forwarder.generation()
    }

    /// Returns `true` if there was a change in the port forwards list since the last check.\
    /// **Note** that it can be used only by one view and is used by forwards view already.
    pub fn check_port_forward_list_changed(&mut self) -> bool {
        let mut list_changed = false;
        while self.forwarder.try_next().is_some() {
            list_changed = true;
        }

        list_changed
    }

    /// Returns current generation counter of the background statistics.
    pub fn statistics_generation(&self) -> u16 {
        self.statistics.stats().borrow().generation
    }

    /// Checks and updates discovered resources list, returns `true` if discovery was updated.
    pub fn update_discovery_list(&mut self) -> bool {
        let discovery = self.discovery.try_next();
        if discovery.is_some() {
            self.discovery_list = discovery;
            true
        } else {
            false
        }
    }

    /// Creates new background highlighter with new [`SyntaxData`].
    pub fn update_syntax_data(&mut self, syntax_data: SyntaxData) {
        self.highlighter = BgHighlighter::new(syntax_data);
    }

    /// Checks and returns `true` if the CRDs list is ready or access is forbidden.\
    /// **Note** that once this returns `true`, subsequent calls will short-circuit and
    /// return `true` without rechecking.
    pub fn ensure_crds_list_is_ready(&mut self) -> bool {
        self.is_crds_list_ready = self.is_crds_list_ready || self.crds.is_ready() || !self.crds.has_access();
        self.is_crds_list_ready
    }

    /// Updates CRDs list.
    pub fn update_crds_list(&mut self) {
        let mut list = self.crds_list.borrow_mut();
        self.crds.update_list(&mut list);
    }

    /// Updates statistics for `nodes` and `pods`.\
    /// **Note** that it also updates data from metrics server if available.
    pub fn update_statistics(&mut self) {
        self.statistics.update_statistics();
    }

    /// Sends the provided command to the background executor.
    pub fn run_command(&mut self, command: Command) -> String {
        self.executor.run_task(command)
    }

    /// Cancels command with the specified ID.
    pub fn cancel_command(&mut self, command_id: Option<&str>) {
        if let Some(id) = command_id {
            self.executor.cancel_task(id);
        }
    }

    /// Returns first waiting command result from the background executor.
    pub fn check_command_result(&mut self) -> Option<Box<TaskResult>> {
        self.executor.try_next()
    }

    /// Returns connection state.
    pub fn get_connection_state(&self) -> ConnectionState {
        if self.resources.is_connected() {
            if self.is_crds_list_ready && self.resources.is_ready() {
                ConnectionState::Ready
            } else {
                ConnectionState::Initializing
            }
        } else {
            ConnectionState::Connecting
        }
    }

    /// Saves the provided app configuration to a file.
    pub fn save_config(&mut self, config: Config) {
        self.executor
            .run_task(Command::SaveConfig(Box::new(SaveConfigurationCommand::new(config))));
    }

    /// Saves the provided app history to a file.
    pub fn save_history(&mut self, history: History) {
        self.executor
            .run_task(Command::SaveHistory(Box::new(SaveConfigurationCommand::new(history))));
    }

    /// Saves provided text content to the specified file.
    pub fn save_content(&mut self, path: PathBuf, text: String) {
        let command = SaveContentCommand::new(path, text, self.footer_tx.clone());
        self.executor.run_task(Command::SaveContent(Box::new(command)));
    }

    /// Sends [`DeleteResourcesCommand`] to the background executor with provided resource names.
    pub fn delete_resources(
        &mut self,
        resources: Vec<(String, String)>,
        namespace: Namespace,
        kind: &Kind,
        delete_options: DeleteResourcesOptions,
    ) {
        if let Some(client) = &self.client {
            let discovery = get_resource(self.discovery_list.as_ref(), kind);
            let command = DeleteResourcesCommand::new(
                resources,
                namespace,
                discovery,
                client.get_client(),
                delete_options,
                self.footer_tx.clone(),
            );

            self.executor.run_task(Command::DeleteResource(Box::new(command)));
        }
    }

    /// Sends [`ListResourcePortsCommand`] to the background executor.
    pub fn list_resource_ports(&mut self, resource: ResourceRef) {
        if let Some(client) = &self.client {
            let discovery = get_resource(self.discovery_list.as_ref(), &resource.kind);
            let command = ListResourcePortsCommand::new(resource, discovery, client.get_client());
            self.executor.run_task(Command::ListResourcePorts(Box::new(command)));
        }
    }

    /// Sends either a [`GetResourceYamlCommand`] or a [`GetNewResourceYamlCommand`] to the background executor.\
    /// **Note** that the command that is sent depends on whether a resource `name` is provided. If it is provided
    /// it means that we would like to duplicate an existing resource, so we need to get sanitized YAML version
    /// for the resource.
    pub fn get_yaml_template(&mut self, name: Option<String>, namespace: Namespace, kind: Kind, is_full: bool) -> Option<String> {
        let client = self.client.as_ref()?;
        let sender = self.highlighter.get_sender()?;
        let discovery = get_resource(self.discovery_list.as_ref(), &kind);
        let command = if let Some(name) = name {
            let command = GetResourceYamlCommand::sanitized(name, namespace, kind, discovery, client.get_client(), sender);
            Command::GetYaml(Box::new(command))
        } else {
            let command = GetNewResourceYamlCommand::new(namespace, kind, discovery, client.get_client(), sender, !is_full);
            Command::GetNewYaml(Box::new(command))
        };

        Some(self.executor.run_task(command))
    }

    /// Sends [`GetResourceYamlCommand`] to the background executor.
    pub fn get_yaml(&mut self, name: String, namespace: Namespace, kind: Kind, decode: bool) -> Option<String> {
        if let Some(client) = &self.client
            && let Some(sender) = self.highlighter.get_sender()
        {
            let discovery = get_resource(self.discovery_list.as_ref(), &kind);
            let command = if decode {
                GetResourceYamlCommand::decoded(name, namespace, kind, discovery, client.get_client(), sender)
            } else {
                GetResourceYamlCommand::new(name, namespace, kind, discovery, client.get_client(), sender)
            };
            Some(self.executor.run_task(Command::GetYaml(Box::new(command))))
        } else {
            None
        }
    }

    /// Sends [`SetNewResourceYamlCommand`] to the background executor.
    pub fn set_new_yaml(&mut self, yaml: String, options: SetNewResourceYamlOptions) -> Option<String> {
        if let Some(client) = &self.client {
            let command = SetNewResourceYamlCommand::new(yaml, client.get_client(), options);
            Some(self.executor.run_task(Command::SetNewYaml(Box::new(command))))
        } else {
            None
        }
    }

    /// Sends [`SetResourceYamlCommand`] to the background executor.
    pub fn set_yaml(
        &mut self,
        name: String,
        namespace: Namespace,
        kind: &Kind,
        yaml: String,
        options: SetResourceYamlOptions,
    ) -> Option<String> {
        if let Some(client) = &self.client {
            let discovery = get_resource(self.discovery_list.as_ref(), kind);
            let command = SetResourceYamlCommand::new(name, namespace, yaml, discovery, client.get_client(), options);
            Some(self.executor.run_task(Command::SetYaml(Box::new(command))))
        } else {
            None
        }
    }

    /// Returns unbounded channel sender for [`HighlightRequest`]s.
    pub fn get_highlighter(&self) -> Option<UnboundedSender<HighlightRequest>> {
        self.highlighter.get_sender()
    }

    /// Starts port forwarding task for the specified resource, port and address.
    pub fn start_port_forward(&mut self, resource: ResourceRef, port: u16, address: SocketAddr) {
        if let Some(client) = &self.client {
            let _ = self.forwarder.start(client, resource, port, address);
        }
    }

    /// Stops all specified port forwarding tasks.
    pub fn stop_port_forwards(&mut self, uids: &[&str]) {
        for uid in uids {
            self.forwarder.stop(uid);
        }
    }

    /// Stops all (or from specified list) port forwarding tasks for pods that no longer exist.
    pub fn stop_stale_port_forwards(&mut self, filtered: Option<&[ContainerRef]>) {
        if !self.statistics.has_error() {
            self.forwarder.stop_stale_pod_tasks(filtered, self.statistics.stats());
        }
    }

    /// Stops all port forwarding tasks that match provided list of containers.
    pub fn stop_container_port_forwards(&mut self, containers: &[ContainerRef]) {
        self.forwarder.stop_container_port_forwards(containers);
    }

    /// Runs specified plugin as a background task.
    pub fn run_plugin(&mut self, plugin: Plugin, context: PluginContext, colors: YamlSyntaxColors) -> Option<String> {
        let sender = self.highlighter.get_sender()?;
        let command = RunPluginCommand::new(plugin, context, sender, colors, self.footer_tx.clone());
        Some(self.executor.run_task(Command::RunPlugin(Box::new(command))))
    }

    /// Injects ephemeral container to the selected pod.
    pub fn inject_container(&mut self, resource: &ResourceRef, container: EphemeralContainer) -> Option<String> {
        let client = self.client.as_ref()?;
        let name = resource.name.as_deref()?;
        let config = EphemeralContainerConfig {
            name: container.name,
            image: container.image,
            target_container: container.target,
            command: container.command,
            security_context: None,
        };
        let command = InjectContainerCommand::new(name.to_owned(), resource.namespace.clone(), client.get_client(), config);
        Some(self.executor.run_task(Command::InjectContainer(Box::new(command))))
    }

    /// Creates shell pod for the specified node.
    pub fn create_node_shell(
        &mut self,
        node: String,
        namespace: Namespace,
        image: String,
        cancellation: CancellationToken,
    ) -> Option<String> {
        let client = self.client.as_ref()?.get_client();
        let command = CreateNodeShellCommand::new(client, node, namespace, image, cancellation);
        Some(self.executor.run_task(Command::CreateNodeShell(Box::new(command))))
    }

    /// Sends a node cordon or uncordon command to the background executor.
    pub fn set_node_unschedulable(&mut self, name: String, unschedulable: bool) {
        if let Some(client) = &self.client {
            let command = CordonNodeCommand::new(client.get_client(), name, unschedulable, self.footer_tx.clone());
            self.executor.run_task(Command::CordonNode(Box::new(command)));
        }
    }

    /// Sends a drain node command to the background executor.
    pub fn drain_node(&mut self, name: String, options: DrainOptions) {
        if let Some(client) = &self.client {
            let command = DrainNodeCommand::new(client.get_client(), name, options, self.footer_tx.clone());
            self.executor.run_task(Command::DrainNode(Box::new(command)));
        }
    }

    /// Transfers file from/to a pod's container in the background task.
    pub fn transfer_file(&mut self, container: ContainerRef, context: TransferContext, symbols: &Symbols) {
        if let Some(client) = &self.client {
            let runtime = self.runtime.clone();
            let command = TransferFileCommand::new(
                runtime,
                container,
                context,
                client.get_client(),
                self.footer_tx.clone(),
                symbols,
            );
            self.executor.run_task(Command::TransferFile(Box::new(command)));
        }
    }

    /// Sends a command to create a `Job` (and run it once) from a `CronJob` to the background executor.
    pub fn create_job(&mut self, resource: ResourceRef) {
        if let Some(client) = &self.client {
            let command = CreateJobCommand::new(client.get_client(), resource, self.footer_tx.clone());
            self.executor.run_task(Command::CreateJob(Box::new(command)));
        }
    }

    /// Sends a command to rollback a Deployment to the background executor.
    pub fn rollback_deployment(&mut self, resource: ResourceRef) {
        if let Some(client) = &self.client {
            let command = RollbackDeploymentCommand::new(client.get_client(), resource, self.footer_tx.clone());
            self.executor.run_task(Command::RollbackDeployment(Box::new(command)));
        }
    }

    /// Sends a command to set a specified number of replicas for a Deployment to the background executor.
    pub fn scale_deployment(&mut self, resource: ResourceRef, replicas: i32) {
        if let Some(client) = &self.client {
            let command = ScaleDeploymentCommand::new(client.get_client(), resource, replicas, self.footer_tx.clone());
            self.executor.run_task(Command::ScaleDeployment(Box::new(command)));
        }
    }

    /// Copies missing resources to the `themes` and `plugins` directories from the bundled assets.
    pub fn install_assets(&mut self, font_symbols_idx: usize, preferred_theme_idx: usize) {
        let command = InstallMissingResourcesCommand::new(font_symbols_idx.into(), preferred_theme_idx.into());
        self.executor.run_task(Command::InstallMissingResources(command));
    }
}

impl Drop for BgWorker {
    fn drop(&mut self) {
        self.cancel_all();
    }
}
