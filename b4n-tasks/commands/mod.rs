use b4n_config::{Config, History};
use b4n_kube::{ContainerRef, Port, ResourceRef};
use kube::config::NamedContext;
use std::path::PathBuf;

pub use self::cordon_node::CordonNodeCommand;
pub use self::create_job::CreateJobCommand;
pub use self::create_node_shell::{CreateNodeShellCommand, CreateNodeShellError};
pub use self::delete_resources::{DeleteResourcesCommand, DeleteResourcesOptions};
pub use self::drain_node::DrainNodeCommand;
pub use self::get_new_yaml::{GetNewResourceYamlCommand, GetNewResourceYamlError, GetNewResourceYamlResult};
pub use self::get_yaml::{GetResourceYamlCommand, ResourceYamlError, ResourceYamlResult};
pub use self::inject_container::{EphemeralContainerConfig, InjectContainerCommand, InjectContainerError, SecurityProfile};
pub use self::install_missing_resources::{InstallMissingResourcesCommand, InstallationError, InstallationResult};
pub use self::list_contexts::ListKubeContextsCommand;
pub use self::list_resource_ports::ListResourcePortsCommand;
pub use self::list_themes::ListThemesCommand;
pub use self::new_kubernetes_client::{
    KubernetesClientError, KubernetesClientInfo, KubernetesClientResult, NewKubernetesClientCommand,
};
pub use self::rollback_deployment::RollbackDeploymentCommand;
pub use self::run_plugin::{RunPluginCommand, RunPluginError, RunPluginOutput};
pub use self::save_configuration::SaveConfigurationCommand;
pub use self::save_content::SaveContentCommand;
pub use self::scale_deployment::ScaleDeploymentCommand;
pub use self::set_new_yaml::{SetNewResourceYamlCommand, SetNewResourceYamlError, SetNewResourceYamlOptions};
pub use self::set_yaml::{SetResourceYamlAction, SetResourceYamlCommand, SetResourceYamlError, SetResourceYamlOptions};
pub use self::transfer_file::{TransferFileCommand, TransferFileError, TransferFileResult};

mod cordon_node;
mod create_job;
mod create_node_shell;
mod delete_resources;
mod drain_node;
mod get_new_yaml;
mod get_yaml;
mod inject_container;
mod install_missing_resources;
mod list_contexts;
mod list_resource_ports;
mod list_themes;
mod new_kubernetes_client;
mod rollback_deployment;
mod run_plugin;
mod save_configuration;
mod save_content;
mod scale_deployment;
mod set_new_yaml;
mod set_yaml;
mod transfer_file;

/// List of all possible commands for [`BgExecutor`](super::BgExecutor).
pub enum Command {
    ListKubeContexts(ListKubeContextsCommand),
    ListResourcePorts(Box<ListResourcePortsCommand>),
    ListThemes(ListThemesCommand),
    NewKubernetesClient(Box<NewKubernetesClientCommand>),
    InstallMissingResources(InstallMissingResourcesCommand),
    SaveConfig(Box<SaveConfigurationCommand<Config>>),
    SaveHistory(Box<SaveConfigurationCommand<History>>),
    SaveContent(Box<SaveContentCommand>),
    DeleteResource(Box<DeleteResourcesCommand>),
    GetNewYaml(Box<GetNewResourceYamlCommand>),
    GetYaml(Box<GetResourceYamlCommand>),
    SetNewYaml(Box<SetNewResourceYamlCommand>),
    SetYaml(Box<SetResourceYamlCommand>),
    RunPlugin(Box<RunPluginCommand>),
    InjectContainer(Box<InjectContainerCommand>),
    CreateNodeShell(Box<CreateNodeShellCommand>),
    CordonNode(Box<CordonNodeCommand>),
    DrainNode(Box<DrainNodeCommand>),
    TransferFile(Box<TransferFileCommand>),
    CreateJob(Box<CreateJobCommand>),
    RollbackDeployment(Box<RollbackDeploymentCommand>),
    ScaleDeployment(Box<ScaleDeploymentCommand>),
}

impl Command {
    /// Returns `true` if this command must be executed sequentially.
    pub fn is_sequential(&self) -> bool {
        matches!(self, Command::SaveConfig(_) | Command::SaveHistory(_))
    }
}

/// List of all possible results from commands executed in the executor.
pub enum CommandResult {
    ContextsList(Vec<NamedContext>),
    ResourcePortsList(Vec<Port>),
    ThemesList(Vec<PathBuf>),
    KubernetesClient(Result<KubernetesClientResult, KubernetesClientError>),
    InstallMissingResources(Result<InstallationResult, InstallationError>),
    GetNewResourceYaml(Result<GetNewResourceYamlResult, GetNewResourceYamlError>),
    GetResourceYaml(Result<ResourceYamlResult, ResourceYamlError>),
    SetNewResourceYaml(Result<String, SetNewResourceYamlError>),
    SetResourceYaml(Result<String, SetResourceYamlError>),
    RunPluginOutput(Result<RunPluginOutput, RunPluginError>),
    InjectedContainer(Result<ResourceRef, InjectContainerError>),
    CreatedNodeShell(Result<ContainerRef, CreateNodeShellError>),
    TransferFile(Result<TransferFileResult, TransferFileError>),
}
