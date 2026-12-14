use std::time::Duration;

use reqwest::{Client, RequestBuilder};
use simplevpn_core::auth::{
    CreateKeyRequest, KeyEntry, KeyVerifyResult, ROLE_USER, UpdateKeyRequest,
};

#[derive(Debug, Clone)]
pub struct AdminApiClient {
    http: Client,
    master_key: String,
    api_port: u16,
}

impl Default for AdminApiClient {
    fn default() -> Self {
        Self::new()
    }
}

impl AdminApiClient {
    pub fn new() -> Self {
        let http = Client::builder()
            .timeout(Duration::from_millis(1500))
            .build()
            .unwrap_or_else(|_| Client::new());

        Self {
            http,
            master_key: String::new(),
            api_port: simplevpn_core::config::DEFAULT_ADMIN_API_PORT,
        }
    }

    pub fn configure(&mut self, _endpoint: &str, access_key: &str) {
        self.master_key = access_key.trim().to_string();
    }

    /// Admin REST API is only contacted via the encrypted ChaCha20-Poly1305 tunnel gateway
    /// (`10.77.0.1`) or loopback (`127.0.0.1`) so plaintext keys never cross public WAN.
    fn candidate_base_urls(&self) -> Vec<String> {
        vec![
            format!("http://10.77.0.1:{}/api/v1", self.api_port),
            format!("http://127.0.0.1:{}/api/v1", self.api_port),
        ]
    }

    async fn send_with_fallback(
        &self,
        make_req: impl Fn(&Client, &str) -> RequestBuilder,
    ) -> Result<reqwest::Response, String> {
        let mut last_err = String::from("cannot reach Admin API on any endpoint");
        for base in self.candidate_base_urls() {
            match make_req(&self.http, &base).send().await {
                Ok(resp) => return Ok(resp),
                Err(err) => {
                    last_err = err.to_string();
                }
            }
        }
        Err(last_err)
    }

    pub async fn verify_key(&self, key: &str) -> Option<KeyVerifyResult> {
        let trimmed = key.trim().to_string();
        if trimmed.is_empty() {
            return None;
        }
        let resp = self
            .send_with_fallback(|client, base| {
                client
                    .post(format!("{base}/auth/verify"))
                    .bearer_auth(&trimmed)
            })
            .await
            .ok()?;

        if !resp.status().is_success() {
            return None;
        }
        resp.json::<KeyVerifyResult>().await.ok()
    }

    pub async fn get_keys(&self) -> Result<Vec<KeyEntry>, String> {
        let token = self.master_key.clone();
        for suffix in ["/admin/keys", "/keys"] {
            let resp = self
                .send_with_fallback(|client, base| {
                    client.get(format!("{base}{suffix}")).bearer_auth(&token)
                })
                .await;
            if let Ok(r) = resp
                && r.status().is_success()
            {
                return r
                    .json::<Vec<KeyEntry>>()
                    .await
                    .map_err(|e| format!("invalid keys json: {e}"));
            }
        }
        Err("Failed to load keys from Relay API (ensure VPN tunnel is connected)".to_string())
    }

    pub async fn create_key(
        &self,
        description: &str,
        expires_in_days: i32,
    ) -> Result<KeyEntry, String> {
        let token = self.master_key.clone();
        let payload = CreateKeyRequest {
            name: description.trim().to_string(),
            description: description.trim().to_string(),
            role: ROLE_USER.to_string(),
            expires_in_days,
        };

        for suffix in ["/admin/keys", "/keys"] {
            let resp = self
                .send_with_fallback(|client, base| {
                    client
                        .post(format!("{base}{suffix}"))
                        .bearer_auth(&token)
                        .json(&payload)
                })
                .await;
            if let Ok(r) = resp
                && r.status().is_success()
            {
                return r
                    .json::<KeyEntry>()
                    .await
                    .map_err(|e| format!("invalid created key json: {e}"));
            }
        }
        Err("Failed to create key on Relay API (ensure VPN tunnel is connected)".to_string())
    }

    pub async fn toggle_key(&self, id_or_key: &str, next_active: bool) -> Result<(), String> {
        let token = self.master_key.clone();
        let payload = UpdateKeyRequest {
            active: next_active,
        };

        let paths = [
            format!("/admin/keys/{id_or_key}/toggle"),
            format!("/admin/keys/{id_or_key}"),
            format!("/keys/{id_or_key}/toggle"),
        ];

        for path in paths {
            let resp = self
                .send_with_fallback(|client, base| {
                    client
                        .put(format!("{base}{path}"))
                        .bearer_auth(&token)
                        .json(&payload)
                })
                .await;
            if let Ok(r) = resp
                && r.status().is_success()
            {
                return Ok(());
            }
        }
        Err("Failed to update key state on Relay API".to_string())
    }

    pub async fn delete_key(&self, id_or_key: &str) -> Result<(), String> {
        let token = self.master_key.clone();
        for path in [
            format!("/admin/keys/{id_or_key}"),
            format!("/keys/{id_or_key}"),
        ] {
            let resp = self
                .send_with_fallback(|client, base| {
                    client.delete(format!("{base}{path}")).bearer_auth(&token)
                })
                .await;
            if let Ok(r) = resp
                && r.status().is_success()
            {
                return Ok(());
            }
        }
        Err("Failed to delete key on Relay API".to_string())
    }
}
