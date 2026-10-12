//! Optional Pub/Sub: users.watch registration (on start + daily) and long-running REST pull of
//! the subscription; each received message triggers an immediate history poll.
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::error::{Error, Result};
use crate::sync::SyncManager;

const WATCH_RENEW: Duration = Duration::from_secs(24 * 3600);
const WATCH_RETRY: Duration = Duration::from_secs(600);

/// Long-running task (spawned once by `SyncManager::start`). Re-reads settings every loop so
/// enabling/disabling in the UI takes effect without restart.
pub async fn run(mgr: Arc<SyncManager>) {
    let mut next_watch: HashMap<String, Instant> = HashMap::new();
    let mut backoff = 5u64;
    loop {
        let settings = mgr.db().get_settings().unwrap_or_default();
        let (topic, sub) = match (settings.pubsub_enabled, settings.pubsub_topic, settings.pubsub_subscription) {
            (true, Some(t), Some(s)) if !t.is_empty() && !s.is_empty() => (t, s),
            _ => {
                tokio::time::sleep(Duration::from_secs(60)).await;
                continue;
            }
        };
        let accounts: Vec<_> = mgr
            .db()
            .list_accounts()
            .unwrap_or_default()
            .into_iter()
            .filter(|a| !a.needs_reauth)
            .collect();
        if accounts.is_empty() {
            tokio::time::sleep(Duration::from_secs(60)).await;
            continue;
        }
        for a in &accounts {
            if next_watch.get(&a.id).map_or(true, |t| Instant::now() >= *t) {
                match mgr.client(&a.id).watch(&topic).await {
                    Ok(w) => {
                        let _ = mgr.db().set_watch_expires_at(&a.id, w.expiration.parse::<i64>().ok());
                        next_watch.insert(a.id.clone(), Instant::now() + WATCH_RENEW);
                    }
                    Err(e) => {
                        log::warn!("pubsub watch failed for {}: {e}", a.id);
                        next_watch.insert(a.id.clone(), Instant::now() + WATCH_RETRY);
                    }
                }
            }
        }
        match pull(&mgr, &accounts[0].id, &sub).await {
            Ok(n) => {
                backoff = 5;
                if n > 0 {
                    mgr.trigger_now();
                } else {
                    tokio::time::sleep(Duration::from_secs(1)).await;
                }
            }
            Err(e) => {
                log::warn!("pubsub pull failed: {e}");
                tokio::time::sleep(Duration::from_secs(backoff)).await;
                backoff = (backoff * 2).min(300);
            }
        }
    }
}

/// One pull request (long-polls on the server side). Returns number of messages received (acked).
async fn pull(mgr: &SyncManager, account_id: &str, subscription: &str) -> Result<usize> {
    let client = mgr.client(account_id);
    let token = client.access_token().await?;
    let http = mgr.http();
    let base = format!("https://pubsub.googleapis.com/v1/{subscription}");
    let resp = http
        .post(format!("{base}:pull"))
        .bearer_auth(&token)
        .timeout(Duration::from_secs(100))
        .json(&serde_json::json!({ "maxMessages": 10 }))
        .send()
        .await;
    let resp = match resp {
        Ok(r) => r,
        Err(e) if e.is_timeout() => return Ok(0),
        Err(e) => return Err(e.into()),
    };
    let status = resp.status();
    let v: serde_json::Value = resp.json().await.unwrap_or_default();
    if !status.is_success() {
        return Err(Error::Api { status: status.as_u16(), message: v.to_string() });
    }
    let ack_ids: Vec<String> = v["receivedMessages"]
        .as_array()
        .map(|a| a.iter().filter_map(|m| m["ackId"].as_str().map(String::from)).collect())
        .unwrap_or_default();
    if ack_ids.is_empty() {
        return Ok(0);
    }
    http.post(format!("{base}:acknowledge"))
        .bearer_auth(&token)
        .json(&serde_json::json!({ "ackIds": ack_ids }))
        .send()
        .await?;
    Ok(ack_ids.len())
}
