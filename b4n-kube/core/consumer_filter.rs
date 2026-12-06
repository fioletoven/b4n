use k8s_openapi::serde_json::Value;
use kube::api::DynamicObject;

use crate::{CONFIGMAPS, Kind, Namespace, PVC, SECRETS, SERVICE_ACCOUNTS};

/// Allows to check if pod consumes specified resource.
#[derive(Debug, Clone, PartialEq)]
pub struct PodConsumerFilter {
    kind: Kind,
    name: String,
    namespace: Namespace,
}

impl PodConsumerFilter {
    /// Creates new [`PodConsumerFilter`] instance.
    pub fn new(kind: Kind, name: String, namespace: Namespace) -> Self {
        Self { kind, name, namespace }
    }

    /// Returns `true` if specified `pod` matches this filter.
    pub fn matches(&self, pod: &DynamicObject) -> bool {
        if !self.kind.group().is_empty() || !self.namespace.is_equal(pod.metadata.namespace.as_deref()) {
            return false;
        }

        let spec = &pod.data["spec"];
        match self.kind.name() {
            SERVICE_ACCOUNTS => self.uses_service_account(spec),
            PVC => self.uses_pvc(pod, spec),
            CONFIGMAPS => self.uses_config(spec, &CONFIGMAP_KEYS),
            SECRETS => {
                array(&spec["imagePullSecrets"]).iter().any(|s| self.is_named(&s["name"]))
                    || array(&spec["volumes"])
                        .iter()
                        .any(|v| self.is_named(&v["csi"]["nodePublishSecretRef"]["name"]))
                    || self.uses_config(spec, &SECRET_KEYS)
            },
            _ => false,
        }
    }

    /// Gets unique string that can be used as a key fragment.
    pub fn get_key(&self) -> String {
        format!("ub/{}/{}/{}", self.kind.as_str(), self.namespace.as_str(), self.name)
    }

    fn is_named(&self, value: &Value) -> bool {
        value.as_str() == Some(self.name.as_str())
    }

    fn uses_service_account(&self, spec: &Value) -> bool {
        match spec["serviceAccountName"].as_str() {
            Some(sa) if !sa.is_empty() => sa == self.name,
            _ => self.name == "default",
        }
    }

    fn uses_pvc(&self, pod: &DynamicObject, spec: &Value) -> bool {
        array(&spec["volumes"])
            .iter()
            .any(|volume| self.is_named(&volume["persistentVolumeClaim"]["claimName"]) || self.is_ephemeral_claim(pod, volume))
    }

    /// Ephemeral volumes create a PVC named `<pod>-<volume>`.
    fn is_ephemeral_claim(&self, pod: &DynamicObject, volume: &Value) -> bool {
        if !volume["ephemeral"]["volumeClaimTemplate"].is_object() {
            return false;
        }

        let (Some(pod_name), Some(volume_name)) = (pod.metadata.name.as_deref(), volume["name"].as_str()) else {
            return false;
        };

        self.name
            .strip_prefix(pod_name)
            .and_then(|rest| rest.strip_prefix('-'))
            .is_some_and(|rest| rest == volume_name)
    }

    /// Shared logic for `ConfigMaps` and `Secrets`: volumes, projected volumes, env, envFrom.
    fn uses_config(&self, spec: &Value, keys: &RefKeys) -> bool {
        let in_volumes = array(&spec["volumes"]).iter().any(|volume| {
            self.is_named(&volume[keys.volume][keys.volume_name])
                || array(&volume["projected"]["sources"])
                    .iter()
                    .any(|source| self.is_named(&source[keys.volume]["name"]))
        });

        in_volumes
            || containers(spec).any(|c| {
                array(&c["envFrom"]).iter().any(|e| self.is_named(&e[keys.env_from]["name"]))
                    || array(&c["env"])
                        .iter()
                        .any(|e| self.is_named(&e["valueFrom"][keys.env_key]["name"]))
            })
    }
}

fn containers(spec: &Value) -> impl Iterator<Item = &Value> {
    ["containers", "initContainers", "ephemeralContainers"]
        .into_iter()
        .flat_map(move |key| array(&spec[key]))
}

fn array(value: &Value) -> &[Value] {
    value.as_array().map_or(&[], Vec::as_slice)
}

/// JSON field names used to reference a `ConfigMap` or `Secret` from a `Pod`.
struct RefKeys {
    volume: &'static str,
    volume_name: &'static str,
    env_from: &'static str,
    env_key: &'static str,
}

const CONFIGMAP_KEYS: RefKeys = RefKeys {
    volume: "configMap",
    volume_name: "name",
    env_from: "configMapRef",
    env_key: "configMapKeyRef",
};

const SECRET_KEYS: RefKeys = RefKeys {
    volume: "secret",
    volume_name: "secretName",
    env_from: "secretRef",
    env_key: "secretKeyRef",
};
