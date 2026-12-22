use crate::host::{http::*, *};
use std::{
    collections::{HashMap, VecDeque},
    sync::{Arc, Mutex},
};

#[derive(Default, Clone)]
pub(super) struct Store(pub(super) Arc<Mutex<HashMap<String, String>>>);
impl SecretStore for Store {
    fn read(&self, key: String) -> Result<Option<String>, SecretError> {
        Ok(self.0.lock().unwrap().get(&key).cloned())
    }
    fn write(&self, key: String, value: String) -> Result<(), SecretError> {
        self.0.lock().unwrap().insert(key, value);
        Ok(())
    }
    fn remove(&self, key: String) -> Result<(), SecretError> {
        self.0.lock().unwrap().remove(&key);
        Ok(())
    }
}
pub(super) struct Clock;
impl HostClock for Clock {
    fn wall_time(&self) -> f64 {
        1000.0
    }
}

#[derive(Default)]
pub(super) struct Wire {
    pub(super) requests: Vec<HttpRequest>,
    pub(super) heads: VecDeque<Arc<HttpResponseHeadCallback>>,
    pub(super) bodies: VecDeque<Option<Vec<u8>>>,
    pub(super) closed: Vec<u64>,
}
#[derive(Default, Clone)]
pub(super) struct Transport(pub(super) Arc<Mutex<Wire>>);
impl Transport {
    pub(super) fn respond(&self, status: u16, body: &str) {
        self.respond_at(0, status, body)
    }
    pub(super) fn respond_at(&self, index: usize, status: u16, body: &str) {
        let callback = {
            let mut wire = self.0.lock().unwrap();
            wire.bodies.extend([Some(body.as_bytes().to_vec()), None]);
            wire.heads.remove(index).unwrap()
        };
        callback.succeed(HttpResponseHead {
            status,
            headers: HashMap::new(),
        });
    }
}
impl HttpTransport for Transport {
    fn start_request(
        &self,
        _: u64,
        request: HttpRequest,
        completion: Arc<HttpResponseHeadCallback>,
    ) {
        let mut wire = self.0.lock().unwrap();
        wire.requests.push(request);
        wire.heads.push_back(completion);
    }
    fn read(&self, _: u64, completion: Arc<HttpBodyChunkCallback>) {
        let body = self.0.lock().unwrap().bodies.pop_front().unwrap();
        completion.succeed(body)
    }
    fn close(&self, id: u64) {
        self.0.lock().unwrap().closed.push(id);
    }
}
pub(super) fn setup() -> (Arc<ProviderSessionServices>, Store, Transport) {
    let store = Store::default();
    let transport = Transport::default();
    let services = ProviderSessionServices::new(
        "app".into(),
        Box::new(transport.clone()),
        Box::new(store.clone()),
        Box::new(Clock),
    );
    for (field, value) in [
        ("access_token", "old"),
        ("refresh_token", "rotate"),
        ("client_id", "client"),
        ("id_token", "identity"),
        ("token_expiry", "1970-01-01T00:17:40Z"),
    ] {
        store
            .write(format!("app.provider.a.{field}"), value.into())
            .unwrap();
    }
    (services, store, transport)
}
