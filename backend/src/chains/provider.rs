use super::{Chain, Result, bad_provider, malformed_provider, missing};
use crate::api::error::ApiError;
use axum::http::StatusCode;
use reqwest::{Client, Method};
use serde_json::{Value, json};

#[derive(Clone)]
pub struct Provider {
    pub url: Option<String>,
    client: Client,
    auth: Option<(String, String)>,
}
impl Provider {
    pub fn from_env(chain: Chain) -> Self {
        let url = std::env::var(chain.env())
            .ok()
            .or_else(|| chain.default_url().map(str::to_owned))
            .filter(|s| !s.trim().is_empty());
        let auth = if chain == Chain::Zcash {
            std::env::var("ZCASH_RPC_USER")
                .ok()
                .zip(std::env::var("ZCASH_RPC_PASSWORD").ok())
        } else {
            None
        };
        Self::new(url, auth)
    }
    pub fn new(url: Option<String>, auth: Option<(String, String)>) -> Self {
        Self {
            url: url.map(|s| s.trim_end_matches('/').into()),
            client: Client::new(),
            auth,
        }
    }
    async fn response(&self, path: &str, body: Option<Value>) -> Result<reqwest::Response> {
        let url = self.url.as_ref().ok_or_else(|| ApiError(StatusCode::SERVICE_UNAVAILABLE, "This chain connection is not configured. Ask the server operator to configure its provider.".into()))?;
        let mut request = self
            .client
            .request(
                if body.is_some() {
                    Method::POST
                } else {
                    Method::GET
                },
                format!("{url}{path}"),
            )
            .timeout(std::time::Duration::from_secs(12));
        if let Some(body) = body {
            request = request.json(&body);
        }
        if let Some((user, password)) = &self.auth {
            request = request.basic_auth(user, Some(password));
        }
        request.send().await.map_err(|_| bad_provider())
    }
    pub fn source(&self) -> String {
        self.url
            .as_deref()
            .and_then(|value| reqwest::Url::parse(value).ok())
            .and_then(|url| url.host_str().map(str::to_owned))
            .unwrap_or_else(|| "configured-rpc".into())
    }
    pub async fn rest(&self, path: &str, body: Option<Value>) -> Result<Value> {
        let response = self.response(path, body).await?;
        if response.status() == StatusCode::NOT_FOUND {
            return Err(missing());
        }
        if !response.status().is_success() {
            return Err(bad_provider());
        }
        response.json().await.map_err(|_| bad_provider())
    }
    pub async fn rpc(&self, method: &str, params: Value) -> Result<Value> {
        let response = self
            .response(
                "",
                Some(json!({"jsonrpc":"2.0","id":1,"method":method,"params":params})),
            )
            .await?;
        let status = response.status();
        let body: Value = response.json().await.map_err(|_| malformed_provider())?;
        if !status.is_success() {
            return Err(bad_provider());
        }
        if !body.is_object() {
            return Err(malformed_provider());
        }
        if let Some(error) = body.get("error").filter(|value| !value.is_null())
            && (!error.is_object()
                || error.get("code").and_then(Value::as_i64).is_none()
                || error.get("message").and_then(Value::as_str).is_none())
        {
            return Err(malformed_provider());
        }
        if body.get("error").is_none() && body.get("result").is_none() {
            return Err(malformed_provider());
        }
        if !body["error"].is_null() {
            if method == "getTransaction" {
                match body["error"]["code"].as_i64() {
                    Some(-32001 | -32011) => {
                        return Err(ApiError(
                            StatusCode::GONE,
                            "Transaction history is unavailable from this provider; the transaction may be pruned or outside its retention window.".into(),
                        ));
                    }
                    Some(-32015) => {
                        return Err(ApiError(
                            StatusCode::NOT_IMPLEMENTED,
                            "The configured Solana provider cannot decode this transaction version.".into(),
                        ));
                    }
                    _ => {}
                }
            }

            if [
                "validateaddress",
                "z_validateaddress",
                "z_listunifiedreceivers",
            ]
            .contains(&method)
                && [-5, -8].contains(&body["error"]["code"].as_i64().unwrap_or(0))
            {
                return Err(ApiError(
                    StatusCode::BAD_REQUEST,
                    "The Zcash node rejected this address.".into(),
                ));
            }

            if method == "getrawtransaction" && body["error"]["code"] == -5 {
                return Err(ApiError(StatusCode::NOT_FOUND, "Transaction unavailable. Historical Zcash lookups require txindex=1 on the configured node.".into()));
            }
            return Err(bad_provider());
        }
        body.get("result").cloned().ok_or_else(malformed_provider)
    }
}
