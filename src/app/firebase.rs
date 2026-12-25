use super::*;
use base64::{engine::general_purpose::STANDARD, Engine};
use jsonwebtoken::{Algorithm, EncodingKey};
use serde::Serialize;

#[derive(Deserialize)]
struct ServiceAccount {
    project_id: String,
    client_email: String,
    private_key: String,
    #[serde(default = "default_token_uri")]
    token_uri: String,
}

fn default_token_uri() -> String {
    "https://oauth2.googleapis.com/token".to_owned()
}

#[derive(Serialize)]
struct OAuthClaims<'a> {
    iss: &'a str,
    scope: &'static str,
    aud: &'a str,
    iat: i64,
    exp: i64,
}

#[derive(Deserialize)]
struct OAuthToken {
    access_token: String,
}

fn load_service_account() -> Result<Option<ServiceAccount>, String> {
    if let Ok(value) = env::var("FIREBASE_CREDENTIALS_BASE64") {
        if !value.trim().is_empty() {
            let decoded = STANDARD
                .decode(value.trim())
                .map_err(|error| format!("FIREBASE_CREDENTIALS_BASE64 is invalid: {error}"))?;
            return serde_json::from_slice(&decoded)
                .map(Some)
                .map_err(|error| format!("Firebase credentials are not valid JSON: {error}"));
        }
    }
    for variable in ["FIREBASE_KEY", "FIREBASE_CREDENTIALS_JSON"] {
        if let Ok(value) = env::var(variable) {
            if !value.trim().is_empty() {
                return serde_json::from_str(&value).map(Some).map_err(|error| {
                    format!("{variable} is not valid service-account JSON: {error}")
                });
            }
        }
    }

    let path = env::var_os("FIREBASE_CREDENTIALS_PATH")
        .map(PathBuf::from)
        .or_else(|| {
            [
                PathBuf::from("firebase-key.json"),
                PathBuf::from("serviceAccountKey.json"),
                PathBuf::from("bus_tracking_backend/firebase-key.json"),
            ]
            .into_iter()
            .find(|candidate| candidate.is_file())
        });
    let Some(path) = path else {
        return Ok(None);
    };
    let contents = std::fs::read_to_string(&path)
        .map_err(|error| format!("cannot read Firebase credentials file: {error}"))?;
    serde_json::from_str(&contents)
        .map(Some)
        .map_err(|error| format!("Firebase credentials file is not valid JSON: {error}"))
}

async fn access_token(
    client: &reqwest::Client,
    account: &ServiceAccount,
) -> Result<String, String> {
    let now = Utc::now().timestamp();
    let claims = OAuthClaims {
        iss: &account.client_email,
        scope: "https://www.googleapis.com/auth/firebase.messaging",
        aud: &account.token_uri,
        iat: now,
        exp: now + 3600,
    };
    let key = EncodingKey::from_rsa_pem(account.private_key.as_bytes())
        .map_err(|error| format!("Firebase private key is invalid: {error}"))?;
    let assertion =
        jsonwebtoken::encode(&jsonwebtoken::Header::new(Algorithm::RS256), &claims, &key)
            .map_err(|error| format!("cannot sign Firebase OAuth assertion: {error}"))?;
    let form = url::form_urlencoded::Serializer::new(String::new())
        .append_pair("grant_type", "urn:ietf:params:oauth:grant-type:jwt-bearer")
        .append_pair("assertion", &assertion)
        .finish();
    let response = client
        .post(&account.token_uri)
        .header(
            reqwest::header::CONTENT_TYPE,
            "application/x-www-form-urlencoded",
        )
        .body(form)
        .send()
        .await
        .map_err(|error| format!("Firebase OAuth request failed: {error}"))?;
    let status = response.status();
    let body = response
        .text()
        .await
        .map_err(|error| format!("cannot read Firebase OAuth response: {error}"))?;
    if !status.is_success() {
        return Err(format!("Firebase OAuth returned HTTP {status}: {body}"));
    }
    serde_json::from_str::<OAuthToken>(&body)
        .map(|token| token.access_token)
        .map_err(|error| format!("Firebase OAuth response is invalid: {error}"))
}

pub(super) async fn send(
    token: &str,
    title: &str,
    body: &str,
    data: &HashMap<String, String>,
    priority: &str,
    sound: &str,
) -> Result<String, String> {
    let client = reqwest::Client::new();
    if let Some(account) = load_service_account()? {
        let project_id = env::var("FCM_PROJECT_ID")
            .ok()
            .filter(|value| !value.trim().is_empty())
            .unwrap_or_else(|| account.project_id.clone());
        let access_token = access_token(&client, &account).await?;
        let response = client
            .post(format!(
                "https://fcm.googleapis.com/v1/projects/{project_id}/messages:send"
            ))
            .bearer_auth(access_token)
            .json(&json!({
                "message": {
                    "token": token,
                    "notification": {"title": title, "body": body},
                    "data": data,
                    "android": {
                        "priority": priority,
                        "notification": {
                            "sound": sound,
                            "click_action": "FLUTTER_NOTIFICATION_CLICK"
                        }
                    },
                    "apns": {
                        "payload": {
                            "aps": {"sound": sound, "contentAvailable": true}
                        }
                    }
                }
            }))
            .send()
            .await
            .map_err(|error| format!("Firebase Cloud Messaging request failed: {error}"))?;
        let status = response.status();
        let body = response
            .text()
            .await
            .map_err(|error| format!("cannot read Firebase Cloud Messaging response: {error}"))?;
        if !status.is_success() {
            return Err(format!(
                "Firebase Cloud Messaging returned HTTP {status}: {body}"
            ));
        }
        let response: Value = serde_json::from_str(&body)
            .map_err(|error| format!("Firebase Cloud Messaging response is invalid: {error}"))?;
        return response
            .get("name")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .ok_or_else(|| "Firebase Cloud Messaging response has no message name".to_owned());
    }

    if let Some(key) = env::var("FCM_SERVER_KEY")
        .ok()
        .filter(|key| !key.trim().is_empty())
    {
        let response = client
            .post("https://fcm.googleapis.com/fcm/send")
            .header(reqwest::header::AUTHORIZATION, format!("key={key}"))
            .json(&json!({
                "to": token,
                "notification": {
                    "title": title,
                    "body": body,
                    "sound": sound,
                    "click_action": "FLUTTER_NOTIFICATION_CLICK"
                },
                "data": data,
                "priority": priority
            }))
            .send()
            .await
            .map_err(|error| format!("legacy FCM request failed: {error}"))?;
        let status = response.status();
        let body = response
            .text()
            .await
            .map_err(|error| format!("cannot read legacy FCM response: {error}"))?;
        if !status.is_success() {
            return Err(format!("legacy FCM returned HTTP {status}: {body}"));
        }
        let response: Value = serde_json::from_str(&body)
            .map_err(|error| format!("legacy FCM response is invalid: {error}"))?;
        if response
            .get("failure")
            .and_then(Value::as_i64)
            .unwrap_or_default()
            > 0
        {
            return Err(response.to_string());
        }
        let message_id = response
            .get("results")
            .and_then(Value::as_array)
            .and_then(|results| results.first())
            .and_then(|result| result.get("message_id"))
            .and_then(Value::as_str)
            .filter(|message_id| !message_id.is_empty())
            .ok_or_else(|| "legacy FCM response has no message ID".to_owned())?;
        return Ok(message_id.to_owned());
    }

    Err("Firebase credentials are not configured".to_owned())
}
