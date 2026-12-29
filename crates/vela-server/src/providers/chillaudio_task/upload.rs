//! Single-part media upload: temporary credentials, apply, transfer, finish, commit.

use serde_json::{Value, json};

use super::{
    APP_VERSION, BASE_URL, TaskClient, TaskError, checked_json, form_encode,
    signing::{UploadCredentials, md5_hex, request_sign, upload_authorization},
    unix_seconds,
};

/// An uploaded media object the recognition task can reference.
pub(super) struct UploadedMedia {
    pub(super) vid: String,
    pub(super) md5: String,
    pub(super) duration_ms: Option<u64>,
}

struct UploadSpace {
    domain: String,
    space_name: String,
    credentials: UploadCredentials,
}

impl TaskClient {
    pub(super) async fn upload(&self, data: Vec<u8>) -> Result<UploadedMedia, TaskError> {
        let local_md5 = md5_hex(&data);
        let crc = format!("{:08x}", crc32fast::hash(&data));
        let space = self.upload_space().await?;

        let apply = space
            .signed(
                &self.http,
                "GET",
                &[
                    ("Action", "ApplyUploadInner"),
                    ("SpaceName", &space.space_name),
                    ("UseQuic", "false"),
                    ("Version", "2020-11-19"),
                    ("device_platform", "win"),
                ],
                Vec::new(),
            )
            .await?;
        let node = &apply["Result"]["InnerUploadAddress"]["UploadNodes"][0];
        let store = &node["StoreInfos"][0];
        let text = |value: &Value| value.as_str().map(str::to_owned);
        let host = text(&node["UploadHost"]).ok_or(TaskError::InvalidResponse)?;
        let store_uri = text(&store["StoreUri"]).ok_or(TaskError::InvalidResponse)?;
        let upload_id = text(&store["UploadID"]).ok_or(TaskError::InvalidResponse)?;
        let auth = text(&store["Auth"]).ok_or(TaskError::InvalidResponse)?;
        let session_key = text(&node["SessionKey"]).ok_or(TaskError::InvalidResponse)?;
        let node_vid = text(&node["Vid"]).or_else(|| text(&node["Vids"][0]));

        let part_url = format!("https://{host}/upload/v1/{store_uri}");
        self.upload_part(
            &part_url,
            &[
                ("uploadid", upload_id.as_str()),
                ("part_number", "0"),
                ("phase", "transfer"),
            ],
            &auth,
            Some(&crc),
            data,
        )
        .await?;
        self.upload_part(
            &part_url,
            &[
                ("uploadmode", "part"),
                ("phase", "finish"),
                ("uploadid", upload_id.as_str()),
            ],
            &auth,
            None,
            format!("0:{crc}").into_bytes(),
        )
        .await?;

        let commit_body = json!({
            "Functions": [{"Input": {"SnapshotTime": 0.0}, "Name": "Snapshot"}],
            "SessionKey": session_key,
        })
        .to_string()
        .into_bytes();
        let commit = space
            .signed(
                &self.http,
                "POST",
                &[
                    ("Action", "CommitUploadInner"),
                    ("SpaceName", &space.space_name),
                    ("Version", "2020-11-19"),
                    ("device_platform", "win"),
                ],
                commit_body,
            )
            .await?;
        let result = &commit["Result"]["Results"][0];
        let meta = &result["VideoMeta"];
        Ok(UploadedMedia {
            vid: text(&result["Vid"])
                .or(node_vid)
                .ok_or(TaskError::InvalidResponse)?,
            md5: text(&meta["Md5"]).unwrap_or(local_md5),
            duration_ms: meta["Duration"]
                .as_f64()
                .map(|seconds| (seconds * 1000.0) as u64),
        })
    }

    async fn upload_space(&self) -> Result<UploadSpace, TaskError> {
        let path = "/lv/v1/upload_sign";
        let body = r#"{"biz":"cc_pc_text_recognize","key_version":"v5"}"#;
        let now = unix_seconds().to_string();
        let url = format!(
            "{BASE_URL}{path}?{}",
            form_encode(&self.common_query(None, false))
        );
        let response = self
            .http
            .post(url)
            .header("content-type", "application/json")
            .header("appvr", APP_VERSION)
            .header("device-time", &now)
            .header("x-khronos", &now)
            .header("pf", "3")
            .header("sign-ver", "1")
            .header("tdid", &self.device_id)
            .header("x-ss-stub", md5_hex(body.as_bytes()))
            .header("app-sdk-version", APP_VERSION)
            .header("appid", super::APP_ID)
            .header("user-agent", super::USER_AGENT)
            .header(
                "sign",
                request_sign(path, APP_VERSION, &now, &self.device_id),
            )
            .body(body)
            .send()
            .await
            .map_err(|_| TaskError::Connection)?;
        let data = &checked_json(response).await?["data"];
        let field = |key: &str| {
            data[key]
                .as_str()
                .filter(|value| !value.is_empty())
                .map(str::to_owned)
                .ok_or(TaskError::InvalidResponse)
        };
        Ok(UploadSpace {
            domain: field("domain")?,
            space_name: field("space_name")?,
            credentials: UploadCredentials {
                access_key_id: field("access_key_id")?,
                secret_access_key: field("secret_access_key")?,
                session_token: field("session_token")?,
            },
        })
    }

    async fn upload_part(
        &self,
        url: &str,
        query: &[(&str, &str)],
        auth: &str,
        crc: Option<&str>,
        body: Vec<u8>,
    ) -> Result<(), TaskError> {
        let mut request = self
            .http
            .post(format!("{url}?{}", form_encode(query)))
            .header("authorization", auth)
            .header("accept-encoding", "identity")
            .header("user-agent", upload_user_agent());
        if let Some(crc) = crc {
            request = request.header("x-upload-content-crc32", crc);
        }
        let response = request
            .body(body)
            .send()
            .await
            .map_err(|_| TaskError::Connection)?;
        checked_json(response).await.map(drop)
    }
}

impl UploadSpace {
    async fn signed(
        &self,
        http: &reqwest::Client,
        method: &str,
        query: &[(&str, &str)],
        body: Vec<u8>,
    ) -> Result<Value, TaskError> {
        let now = jiff::Timestamp::now();
        let amz_date = now.strftime("%Y%m%dT%H%M%SZ").to_string();
        let path = "/top/v1";
        let authorization =
            upload_authorization(method, path, query, &body, &self.credentials, &amz_date);
        let url = format!("https://{}{path}?{}", self.domain, form_encode(query));
        let request = if method == "GET" {
            http.get(url)
        } else {
            http.post(url).body(body)
        };
        let response = request
            .header("authorization", authorization)
            .header(
                "date",
                now.strftime("%a, %d %b %Y %H:%M:%S GMT").to_string(),
            )
            .header("x-amz-date", amz_date)
            .header("x-amz-expires", "31536000")
            .header("x-amz-security-token", &self.credentials.session_token)
            .header("accept-encoding", "identity")
            .header("user-agent", upload_user_agent())
            .send()
            .await
            .map_err(|_| TaskError::Connection)?;
        checked_json(response).await
    }
}

fn upload_user_agent() -> String {
    let millis = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis())
        .unwrap_or_default();
    format!("BDFileUpload({millis})")
}
