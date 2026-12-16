use b4n_common::{DEFAULT_ERROR_DURATION, DEFAULT_MESSAGE_DURATION, NotificationSink};
use b4n_kube::{DEPLOYMENTS, ResourceRef};
use k8s_openapi::serde_json::{Value, json};
use kube::api::{ApiResource, DynamicObject, GroupVersionKind, Patch, PatchParams};
use kube::{Api, Client};

use crate::commands::CommandResult;

/// Possible errors from scaling deployment.
#[derive(Debug, thiserror::Error)]
enum ScaleError {
    #[error("resource is not a Deployment")]
    ResourceMismatch,

    #[error("Deployment name is missing")]
    MissingName,

    #[error("Deployment namespace is missing")]
    MissingNamespace,

    #[error("Deployment UID is missing")]
    MissingUid,

    #[error("replica count must not be negative")]
    InvalidReplicas,

    #[error("failed to patch Deployment: {0}")]
    Patch(#[from] kube::Error),
}

/// Command that scales the specified deployment.
pub struct ScaleDeploymentCommand {
    client: Client,
    resource: ResourceRef,
    replicas: i32,
    sink: NotificationSink,
}

impl ScaleDeploymentCommand {
    /// Creates new [`ScaleDeploymentCommand`] instance.
    pub fn new(client: Client, resource: ResourceRef, replicas: i32, sink: NotificationSink) -> Self {
        Self {
            client,
            resource,
            replicas,
            sink,
        }
    }

    /// Scales the specified deployment.
    pub async fn execute(self) -> Option<CommandResult> {
        let name = self.resource.name.as_deref().unwrap_or_default();
        let namespace = self.resource.namespace.as_str();

        let result = self.scale().await;
        match result {
            Ok(()) => {
                let msg = format!(
                    "Deployment '{name}' in namespace '{namespace}' scaled to {} replicas",
                    self.replicas
                );
                tracing::info!("{}", msg);
                self.sink.show_info(msg, DEFAULT_MESSAGE_DURATION);
            },
            Err(error) => {
                let msg = format!("Cannot scale Deployment '{name}' in namespace '{namespace}': {error}");
                tracing::error!("{}", msg);
                self.sink.show_error(msg, DEFAULT_ERROR_DURATION);
            },
        }

        None
    }

    async fn scale(&self) -> Result<(), ScaleError> {
        if self.resource.kind.name() != DEPLOYMENTS || self.resource.kind.group() != "apps" {
            return Err(ScaleError::ResourceMismatch);
        }

        let name = self
            .resource
            .name
            .as_deref()
            .filter(|name| !name.is_empty())
            .ok_or(ScaleError::MissingName)?;
        let namespace = self.resource.namespace.as_option().ok_or(ScaleError::MissingNamespace)?;
        let uid = self
            .resource
            .uid
            .as_deref()
            .filter(|uid| !uid.is_empty())
            .ok_or(ScaleError::MissingUid)?;

        let patch = build_scale_patch(uid, self.replicas)?;
        let api: Api<DynamicObject> = Api::namespaced_with(self.client.clone(), namespace, &deployment_api_resource());
        api.patch(name, &PatchParams::default(), &Patch::Merge(&patch)).await?;

        Ok(())
    }
}

fn deployment_api_resource() -> ApiResource {
    ApiResource::from_gvk_with_plural(&GroupVersionKind::gvk("apps", "v1", "Deployment"), DEPLOYMENTS)
}

fn build_scale_patch(uid: &str, replicas: i32) -> Result<Value, ScaleError> {
    if replicas < 0 {
        return Err(ScaleError::InvalidReplicas);
    }

    Ok(json!({ "metadata": { "uid": uid }, "spec": { "replicas": replicas } }))
}
