use b4n_common::{DEFAULT_ERROR_DURATION, DEFAULT_MESSAGE_DURATION, NotificationSink};
use b4n_kube::{REPLICA_SETS, ResourceRef};
use k8s_openapi::api::apps::v1::{Deployment, ReplicaSet};
use k8s_openapi::apimachinery::pkg::apis::meta::v1::OwnerReference;
use k8s_openapi::serde_json::{Value, json};
use kube::api::{ApiResource, DynamicObject, Patch, PatchParams};
use kube::{Api, Client, ResourceExt};

use crate::commands::CommandResult;

#[derive(Debug, thiserror::Error)]
enum RollbackError {
    #[error("resource is not a ReplicaSet")]
    ResourceMismatch,

    #[error("ReplicaSet name is missing")]
    MissingName,

    #[error("ReplicaSet namespace is missing")]
    MissingNamespace,

    #[error("failed to get ReplicaSet: {0}")]
    GetReplicaSet(#[source] kube::Error),

    #[error("ReplicaSet has changed since the rollback was confirmed")]
    ReplicaSetChanged,

    #[error("ReplicaSet is not controlled by a Deployment")]
    NotControlledByDeployment,

    #[error("failed to get Deployment: {0}")]
    GetDeployment(#[source] kube::Error),

    #[error("Deployment does not match the ReplicaSet owner")]
    OwnerMismatch,

    #[error("ReplicaSet or Deployment is being deleted")]
    BeingDeleted,

    #[error("Deployment is paused; resume it before rolling back")]
    Paused,

    #[error("Deployment resource version is missing")]
    MissingResourceVersion,

    #[error("ReplicaSet pod template is missing or invalid")]
    InvalidTemplate,

    #[error("failed to patch Deployment: {0}")]
    PatchDeployment(#[source] kube::Error),
}

/// Command that restores a deployment's pod template from a replica set.
pub struct RollbackDeploymentCommand {
    client: Client,
    resource: ResourceRef,
    sink: NotificationSink,
}

impl RollbackDeploymentCommand {
    /// Creates new [`RollbackDeploymentCommand`] instance.
    pub fn new(client: Client, resource: ResourceRef, sink: NotificationSink) -> Self {
        Self { client, resource, sink }
    }

    /// Restores a deployment's pod template from the specified replica set.
    pub async fn execute(self) -> Option<CommandResult> {
        let name = self.resource.name.as_deref().unwrap_or_default();
        let namespace = self.resource.namespace.as_str();

        match rollback_deployment(self.client, &self.resource).await {
            Ok(deployment) => {
                let msg =
                    format!("Rollback started for Deployment '{deployment}' from ReplicaSet '{name}' in namespace '{namespace}'");
                tracing::info!("{}", msg);
                self.sink.show_info(msg, DEFAULT_MESSAGE_DURATION);
            },
            Err(error) => {
                let msg = format!("Cannot roll back Deployment from ReplicaSet '{name}' in namespace '{namespace}': {error}");
                tracing::error!("{}", msg);
                self.sink.show_error(msg, DEFAULT_ERROR_DURATION);
            },
        }

        None
    }
}

async fn rollback_deployment(client: Client, resource: &ResourceRef) -> Result<String, RollbackError> {
    if resource.kind.name() != REPLICA_SETS || resource.kind.group() != "apps" {
        return Err(RollbackError::ResourceMismatch);
    }

    let name = resource
        .name
        .as_deref()
        .filter(|name| !name.is_empty())
        .ok_or(RollbackError::MissingName)?;
    let namespace = resource.namespace.as_option().ok_or(RollbackError::MissingNamespace)?;

    let rs_ar = ApiResource::erase::<ReplicaSet>(&());
    let replica_sets: Api<DynamicObject> = Api::namespaced_with(client.clone(), namespace, &rs_ar);
    let replica_set = replica_sets.get(name).await.map_err(RollbackError::GetReplicaSet)?;

    if resource.uid.is_none() || resource.uid != replica_set.metadata.uid {
        return Err(RollbackError::ReplicaSetChanged);
    }

    let owner = deployment_owner(&replica_set)?;
    let deployment_ar = ApiResource::erase::<Deployment>(&());
    let deployments: Api<DynamicObject> = Api::namespaced_with(client, namespace, &deployment_ar);
    let deployment = deployments.get(&owner.name).await.map_err(RollbackError::GetDeployment)?;

    let patch = build_rollback_patch(&replica_set, &deployment, owner)?;

    deployments
        .patch(&owner.name, &PatchParams::default(), &Patch::Strategic(&patch))
        .await
        .map_err(RollbackError::PatchDeployment)?;

    Ok(owner.name.clone())
}

fn build_rollback_patch(
    replica_set: &DynamicObject,
    deployment: &DynamicObject,
    owner: &OwnerReference,
) -> Result<Value, RollbackError> {
    if deployment.metadata.uid.as_deref() != Some(owner.uid.as_str()) {
        return Err(RollbackError::OwnerMismatch);
    }
    if replica_set.metadata.deletion_timestamp.is_some() || deployment.metadata.deletion_timestamp.is_some() {
        return Err(RollbackError::BeingDeleted);
    }
    if deployment.data["spec"]["paused"] == true {
        return Err(RollbackError::Paused);
    }

    let version = deployment
        .metadata
        .resource_version
        .as_deref()
        .filter(|version| !version.is_empty())
        .ok_or(RollbackError::MissingResourceVersion)?;

    let mut template = replica_set.data["spec"]["template"]
        .as_object()
        .filter(|template| template["spec"].is_object())
        .cloned()
        .ok_or(RollbackError::InvalidTemplate)?;

    if let Some(labels) = template
        .get_mut("metadata")
        .and_then(|metadata| metadata.get_mut("labels"))
        .and_then(Value::as_object_mut)
    {
        labels.remove("pod-template-hash");
    }

    template.insert("$patch".into(), "replace".into());

    Ok(json!({
        "metadata": { "uid": owner.uid, "resourceVersion": version },
        "spec": { "template": template }
    }))
}

fn deployment_owner(replica_set: &DynamicObject) -> Result<&OwnerReference, RollbackError> {
    replica_set
        .owner_references()
        .iter()
        .find(|owner| is_controlling_deployment(owner))
        .ok_or(RollbackError::NotControlledByDeployment)
}

fn is_controlling_deployment(owner: &OwnerReference) -> bool {
    owner.controller == Some(true) && owner.kind == "Deployment" && owner.api_version.starts_with("apps/")
}
