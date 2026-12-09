use b4n_common::NotificationSink;
use kube::api::{DynamicObject, ListParams, ObjectList};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::time::sleep;
use tokio_util::sync::CancellationToken;

use crate::utils::get_object_uid;
use crate::watcher::client::FallbackNamespace;
use crate::watcher::result::ResultEmitter;
use crate::watcher::state::BgObserverHealth;
use crate::watcher::{client::ResourceClient, result::ObserverResultSender, utils};
use crate::{BgObserverState, InitData, ObserverResult, PodConsumerFilter};

pub struct ListInput {
    pub init_data: InitData,
    pub consumer_filter: Option<PodConsumerFilter>,
    pub context_tx: ObserverResultSender,
    pub footer_tx: Option<NotificationSink>,
    pub fallback: Option<Arc<Mutex<FallbackNamespace>>>,
    pub state: Arc<AtomicU8>,
    pub health: Arc<AtomicU8>,
    pub has_access: Arc<AtomicBool>,
}

pub async fn list(
    mut client: ResourceClient,
    input: ListInput,
    fields: Option<String>,
    labels: Option<String>,
    stop_on_access_error: bool,
    cancellation_token: CancellationToken,
) {
    let mut params = ListParams::default();
    if let Some(filter) = fields.as_ref() {
        params = params.fields(filter);
    }
    if let Some(filter) = labels.as_ref() {
        params = params.labels(filter);
    }

    let mut emitter = ResultEmitter::new(input.context_tx, input.consumer_filter);
    let mut results = None;
    while !cancellation_token.is_cancelled() {
        let resources = client.get_api().list(&params).await;
        match resources {
            Ok(objects) => {
                results = Some(emit_results(&mut emitter, objects, results, &input.init_data));

                input.state.store(BgObserverState::Ready.into(), Ordering::Relaxed);
                input.health.store(BgObserverHealth::Good.into(), Ordering::Relaxed);
                input.has_access.store(true, Ordering::Relaxed);
            },
            Err(error) => {
                results = None;

                let is_api_error = matches!(&error, kube::Error::Api(_)); // we can connect to API, but can't use it
                let is_access_error = matches!(&error, kube::Error::Api(response) if response.is_forbidden());

                let state: BgObserverState = input.state.load(Ordering::Relaxed).into();
                if is_api_error && (state != BgObserverState::Ready) {
                    input.state.store(BgObserverState::Connected.into(), Ordering::Relaxed);
                }

                input
                    .health
                    .store(BgObserverHealth::error(is_api_error).into(), Ordering::Relaxed);
                input.has_access.store(!is_access_error, Ordering::Relaxed);
                if is_access_error {
                    if let Some(fallback) = input.fallback.as_ref()
                        && let Ok(mut fallback) = fallback.lock()
                        && !fallback.is_used
                    {
                        fallback.is_used = true;
                        client.set_namespace(fallback.namespace.clone());
                        continue;
                    } else if stop_on_access_error {
                        break;
                    }
                }

                utils::log_error_message(
                    format!("Cannot list resource {}: {:?}", input.init_data.kind_plural, error),
                    input.footer_tx.as_ref(),
                );
            },
        }

        tokio::select! {
            () = cancellation_token.cancelled() => (),
            () = sleep(Duration::from_secs(5)) => (),
        }
    }
}

fn emit_results(
    emitter: &mut ResultEmitter,
    new_results: ObjectList<DynamicObject>,
    prev_results: Option<HashMap<String, DynamicObject>>,
    init_data: &InitData,
) -> HashMap<String, DynamicObject> {
    let result = new_results.items.iter().map(|o| (get_object_uid(o), o.clone())).collect();
    if let Some(mut prev_results) = prev_results {
        for object in new_results {
            prev_results.remove(&get_object_uid(&object));
            emitter.send(ObserverResult::new(object, false));
        }

        for (_, object) in prev_results {
            emitter.send(ObserverResult::new(object, true));
        }
    } else {
        emitter.send(ObserverResult::Init(Box::new(init_data.clone())));
        for object in new_results {
            emitter.send(ObserverResult::new(object, false));
        }

        emitter.send(ObserverResult::InitDone);
    }

    result
}
