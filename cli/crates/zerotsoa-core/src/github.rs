use std::env;
use std::fs;
use std::thread;
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::deploy::atomic_write_bytes;
use crate::paths::ZeroTsoaPaths;
use crate::schema::ConfigData;

const GITHUB_API: &str = "https://api.github.com";
const USER_AGENT: &str = concat!("zerotsoa/", env!("CARGO_PKG_VERSION"));
pub const DEFAULT_UPSTREAM_OWNER: &str = "nyharena25";
pub const DEFAULT_UPSTREAM_REPO: &str = "0xTsoa";
pub const TARGET_BASE_BRANCH: &str = "dev";

#[derive(Debug, Error)]
pub enum GithubError {
    #[error("not authenticated with GitHub; run `zerotsoa login` or set GITHUB_TOKEN")]
    NotAuthenticated,
    #[error("GitHub OAuth Device Flow requires ZEROTSOA_GITHUB_CLIENT_ID (or use `zerotsoa login --with-token`)")]
    MissingClientId,
    #[error("offline or connection lost while contacting GitHub ({endpoint}): {message}\n  Hint: check your internet connection. Local validation (`zerotsoa publish --dry-run`) works offline.")]
    Offline { endpoint: String, message: String },
    #[error("GitHub API error ({status}) on {endpoint}: {message}")]
    Api {
        status: u16,
        endpoint: String,
        message: String,
    },
    #[error("OAuth device authorization failed: {0}")]
    DeviceFlow(String),
    #[error("fork '{0}' did not become ready in time")]
    ForkTimeout(String),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("toml error: {0}")]
    Toml(#[from] toml::ser::Error),
    #[error("deploy error: {0}")]
    Deploy(#[from] crate::deploy::DeployError),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct StoredCredentials {
    github_token: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    login: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct DeviceCodeResponse {
    pub device_code: String,
    pub user_code: String,
    pub verification_uri: String,
    pub expires_in: u64,
    pub interval: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GithubUser {
    pub login: String,
    pub name: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PullRequestResult {
    pub url: String,
    pub number: u64,
    pub branch: String,
    pub base: String,
    pub file_path: String,
    pub mode: String,
    pub owner_verified: bool,
}

/// Resolve token with precedence: `GITHUB_TOKEN` > `GH_TOKEN` > `~/.config/0xtsoa/credentials.toml`.
pub fn resolve_token(paths: &ZeroTsoaPaths) -> Option<String> {
    for var in ["GITHUB_TOKEN", "GH_TOKEN"] {
        if let Ok(v) = env::var(var) {
            let trimmed = v.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_string());
            }
        }
    }
    let cred_file = paths.credentials_file();
    let text = fs::read_to_string(cred_file).ok()?;
    let creds: StoredCredentials = toml::from_str(&text).ok()?;
    let trimmed = creds.github_token.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

pub fn save_token(
    paths: &ZeroTsoaPaths,
    token: &str,
    login: Option<String>,
) -> Result<(), GithubError> {
    let creds = StoredCredentials {
        github_token: token.trim().to_string(),
        login,
    };
    let encoded = toml::to_string_pretty(&creds)?;
    atomic_write_bytes(&paths.credentials_file(), encoded.as_bytes(), 0o600)?;
    Ok(())
}

pub fn clear_token(paths: &ZeroTsoaPaths) -> Result<bool, GithubError> {
    let cred_file = paths.credentials_file();
    if cred_file.exists() {
        fs::remove_file(cred_file)?;
        Ok(true)
    } else {
        Ok(false)
    }
}

pub fn request_device_code(client_id: &str) -> Result<DeviceCodeResponse, GithubError> {
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(10))
        .timeout_read(Duration::from_secs(20))
        .user_agent(USER_AGENT)
        .build();
    let resp = agent
        .post("https://github.com/login/device/code")
        .set("Accept", "application/json")
        .send_form(&[("client_id", client_id), ("scope", "public_repo")])
        .map_err(|e| GithubError::DeviceFlow(e.to_string()))?;
    let parsed: DeviceCodeResponse = resp
        .into_json()
        .map_err(|e| GithubError::DeviceFlow(e.to_string()))?;
    Ok(parsed)
}

pub fn poll_device_token(
    client_id: &str,
    device: &DeviceCodeResponse,
) -> Result<String, GithubError> {
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(10))
        .timeout_read(Duration::from_secs(20))
        .user_agent(USER_AGENT)
        .build();
    let mut interval = device.interval.max(5);
    let mut elapsed = 0u64;

    while elapsed < device.expires_in {
        thread::sleep(Duration::from_secs(interval));
        elapsed += interval;
        let resp = agent
            .post("https://github.com/login/oauth/access_token")
            .set("Accept", "application/json")
            .send_form(&[
                ("client_id", client_id),
                ("device_code", &device.device_code),
                ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
            ])
            .map_err(|e| GithubError::DeviceFlow(e.to_string()))?;
        let val: serde_json::Value = resp
            .into_json()
            .map_err(|e| GithubError::DeviceFlow(e.to_string()))?;

        if let Some(tok) = val.get("access_token").and_then(|v| v.as_str()) {
            return Ok(tok.to_string());
        }
        match val.get("error").and_then(|v| v.as_str()) {
            Some("authorization_pending") => continue,
            Some("slow_down") => {
                interval += 5;
                continue;
            }
            Some(other) => return Err(GithubError::DeviceFlow(other.to_string())),
            None => return Err(GithubError::DeviceFlow("unexpected empty response".into())),
        }
    }
    Err(GithubError::DeviceFlow("device code expired".into()))
}

pub struct GithubClient {
    token: String,
    agent: ureq::Agent,
}

impl GithubClient {
    pub fn new(token: String) -> Self {
        let agent = ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_secs(10))
            .timeout_read(Duration::from_secs(30))
            .user_agent(USER_AGENT)
            .build();
        Self { token, agent }
    }

    fn auth_headers(&self, req: ureq::Request) -> ureq::Request {
        req.set("Accept", "application/vnd.github+json")
            .set("Authorization", &format!("Bearer {}", self.token))
            .set("X-GitHub-Api-Version", "2022-11-28")
    }

    fn get_json(&self, endpoint: &str) -> Result<serde_json::Value, GithubError> {
        let url = format!("{GITHUB_API}{endpoint}");
        match self.auth_headers(self.agent.get(&url)).call() {
            Ok(resp) => Ok(resp.into_json()?),
            Err(ureq::Error::Status(status, resp)) => Err(GithubError::Api {
                status,
                endpoint: endpoint.to_string(),
                message: resp.into_string().unwrap_or_default(),
            }),
            Err(e) => Err(GithubError::Offline {
                endpoint: endpoint.to_string(),
                message: e.to_string(),
            }),
        }
    }

    fn send_json(
        &self,
        method: &str,
        endpoint: &str,
        body: &serde_json::Value,
    ) -> Result<serde_json::Value, GithubError> {
        let url = format!("{GITHUB_API}{endpoint}");
        match self.auth_headers(self.agent.request(method, &url)).send_json(body.clone()) {
            Ok(resp) => Ok(resp.into_json().unwrap_or(serde_json::Value::Null)),
            Err(ureq::Error::Status(status, resp)) => Err(GithubError::Api {
                status,
                endpoint: endpoint.to_string(),
                message: resp.into_string().unwrap_or_default(),
            }),
            Err(e) => Err(GithubError::Offline {
                endpoint: endpoint.to_string(),
                message: e.to_string(),
            }),
        }
    }

    pub fn whoami(&self) -> Result<GithubUser, GithubError> {
        let v = self.get_json("/user")?;
        Ok(serde_json::from_value(v)?)
    }

    /// Mirrors `scripts/ownership.ts`: true when `login` owns the GitHub repo or is a public member of the owning org.
    pub fn checks_ownership(&self, repo_url: &str, login: &str) -> bool {
        let Some(owner) = repo_url
            .strip_prefix("https://github.com/")
            .and_then(|r| r.split('/').next())
        else {
            return false;
        };
        if owner.eq_ignore_ascii_case(login) {
            return true;
        }
        let url = format!("{GITHUB_API}/orgs/{owner}/public_members/{login}");
        matches!(self.auth_headers(self.agent.get(&url)).call(), Ok(r) if r.status() == 204)
    }

    /// Pure-Rust PR creation pipeline strictly targeting `nyharena25/0xTsoa:dev`.
    pub fn open_registry_pr(
        &self,
        upstream_owner: &str,
        upstream_repo: &str,
        slug: &str,
        cfg: &ConfigData,
    ) -> Result<PullRequestResult, GithubError> {
        let user = self.whoami()?;
        let owner_verified = self.checks_ownership(&cfg.source.repo, &user.login);
        let author = &cfg.author.github;
        let file_path = format!("configs/{author}/{slug}.json");
        let branch = format!("publish/{author}-{slug}");

        // 1. Ensure fork exists (idempotent)
        if !user.login.eq_ignore_ascii_case(upstream_owner) {
            let _ = self.send_json(
                "POST",
                &format!("/repos/{upstream_owner}/{upstream_repo}/forks"),
                &serde_json::json!({}),
            )?;
            let mut ready = false;
            for attempt in 0..10 {
                if self
                    .get_json(&format!("/repos/{}/{upstream_repo}", user.login))
                    .is_ok()
                {
                    ready = true;
                    break;
                }
                thread::sleep(Duration::from_secs(1 + attempt / 2));
            }
            if !ready {
                return Err(GithubError::ForkTimeout(format!(
                    "{}/{upstream_repo}",
                    user.login
                )));
            }
            // Best-effort sync fork's dev branch with upstream
            let _ = self.send_json(
                "POST",
                &format!("/repos/{}/{upstream_repo}/merge-upstream", user.login),
                &serde_json::json!({ "branch": TARGET_BASE_BRANCH }),
            );
        }

        // 2. Get authoritative upstream `dev` HEAD SHA
        let dev_ref = self.get_json(&format!(
            "/repos/{upstream_owner}/{upstream_repo}/git/ref/heads/{TARGET_BASE_BRANCH}"
        ))?;
        let base_sha = dev_ref["object"]["sha"]
            .as_str()
            .unwrap_or_default()
            .to_string();

        // 3. Create (or force-update) publish branch on the user's fork
        let create_ref = self.send_json(
            "POST",
            &format!("/repos/{}/{upstream_repo}/git/refs", user.login),
            &serde_json::json!({
                "ref": format!("refs/heads/{branch}"),
                "sha": base_sha
            }),
        );
        if let Err(GithubError::Api { status: 422, .. }) = create_ref {
            let _ = self.send_json(
                "PATCH",
                &format!("/repos/{}/{upstream_repo}/git/refs/heads/{branch}", user.login),
                &serde_json::json!({ "sha": base_sha, "force": true }),
            )?;
        } else {
            create_ref?;
        }

        // 4. Check existing file SHA for create vs update (preserving author.verified if same repo)
        let mut final_cfg = cfg.clone();
        final_cfg.author.verified = None;
        final_cfg.review = None;

        let existing = self
            .get_json(&format!(
                "/repos/{}/{upstream_repo}/contents/{file_path}?ref={branch}",
                user.login
            ))
            .ok();
        let existing_sha = existing
            .as_ref()
            .and_then(|v| v["sha"].as_str())
            .map(ToString::to_string);

        if let Some(prev_b64) = existing
            .as_ref()
            .and_then(|v| v["content"].as_str())
            .map(|s| s.replace('\n', ""))
        {
            if let Ok(prev_bytes) = BASE64.decode(prev_b64) {
                if let Ok(prev_cfg) = serde_json::from_slice::<ConfigData>(&prev_bytes) {
                    if prev_cfg.source.repo == final_cfg.source.repo {
                        final_cfg.author.verified = prev_cfg.author.verified;
                    }
                }
            }
        }

        let mode = if existing_sha.is_some() { "update" } else { "create" };
        let short_ref = &final_cfg.source.git_ref[..final_cfg.source.git_ref.len().min(7)];
        let commit_msg = if mode == "update" {
            format!("fix(config): update {author}/{slug} to {short_ref}")
        } else {
            format!("feat(config): add {author}/{slug} configuration")
        };

        let content_json = format!("{}\n", serde_json::to_string_pretty(&final_cfg)?);
        let mut put_body = serde_json::json!({
            "message": commit_msg,
            "content": BASE64.encode(content_json.as_bytes()),
            "branch": branch
        });
        if let Some(sha) = existing_sha {
            put_body["sha"] = serde_json::Value::String(sha);
        }
        self.send_json(
            "PUT",
            &format!("/repos/{}/{upstream_repo}/contents/{file_path}", user.login),
            &put_body,
        )?;

        // 5. Open Pull Request strictly targeting `dev`
        let pr_title = format!("[Config] {mode}: {} ({author}/{slug})", final_cfg.name);
        let pr_body = format!(
            "Submitted via `zerotsoa publish` (v{}).\n\n\
             - **Entry:** `{author}/{slug}`\n\
             - **Action:** `{mode}`\n\
             - **File:** `{file_path}`\n\
             - **Source:** {} @ `{}`\n\
             - **Repository owner check:** {}\n",
            env!("CARGO_PKG_VERSION"),
            final_cfg.source.repo,
            final_cfg.source.git_ref,
            if owner_verified {
                format!("verified (@{} owns or is a public org member)", user.login)
            } else {
                format!("community submission by @{}", user.login)
            }
        );

        let pr = self.send_json(
            "POST",
            &format!("/repos/{upstream_owner}/{upstream_repo}/pulls"),
            &serde_json::json!({
                "title": pr_title,
                "head": format!("{}:{branch}", user.login),
                "base": TARGET_BASE_BRANCH,
                "body": pr_body
            }),
        )?;

        Ok(PullRequestResult {
            url: pr["html_url"].as_str().unwrap_or_default().to_string(),
            number: pr["number"].as_u64().unwrap_or(0),
            branch,
            base: TARGET_BASE_BRANCH.to_string(),
            file_path,
            mode: mode.to_string(),
            owner_verified,
        })
    }

    /// `--via-issue` mode: opens a structured `new-config` issue for `.github/workflows/issue-to-pr.yml`.
    pub fn open_submission_issue(
        &self,
        upstream_owner: &str,
        upstream_repo: &str,
        slug: &str,
        cfg: &ConfigData,
    ) -> Result<(u64, String), GithubError> {
        let shots = cfg
            .screenshots
            .iter()
            .map(|s| s.url.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        let distros = cfg.distros.join(", ");
        let body = format!(
            "### Project Name\n\n{}\n\n\
             ### Slug\n\n{}\n\n\
             ### Short Summary\n\n{}\n\n\
             ### License (SPDX)\n\n{}\n\n\
             ### Desktop Part\n\n{}\n\n\
             ### Window Manager\n\n{}\n\n\
             ### Theme Style\n\n{}\n\n\
             ### Display Server\n\n{}\n\n\
             ### Distributions\n\n{}\n\n\
             ### Source Repository\n\n{}\n\n\
             ### Git Ref\n\n{}\n\n\
             ### Screenshots URLs\n\n{}\n",
            cfg.name,
            slug,
            cfg.summary,
            cfg.license,
            cfg.category,
            cfg.wm,
            cfg.theme_style,
            cfg.display_server,
            distros,
            cfg.source.repo,
            cfg.source.git_ref,
            shots
        );

        let issue = self.send_json(
            "POST",
            &format!("/repos/{upstream_owner}/{upstream_repo}/issues"),
            &serde_json::json!({
                "title": format!("[Config] {}", cfg.name),
                "body": body,
                "labels": ["new-config"]
            }),
        )?;
        Ok((
            issue["number"].as_u64().unwrap_or(0),
            issue["html_url"].as_str().unwrap_or_default().to_string(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn saves_reads_and_clears_credentials_with_0600_mode() {
        use std::os::unix::fs::PermissionsExt;

        let tmp = TempDir::new().unwrap();
        let paths = ZeroTsoaPaths::for_testing(tmp.path());
        save_token(&paths, "ghp_testtoken123", Some("alice".to_string())).unwrap();

        let cred_file = paths.credentials_file();
        let mode = fs::metadata(&cred_file).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);

        // Verify saved file parses cleanly even if GITHUB_TOKEN is set in host env
        let stored: StoredCredentials =
            toml::from_str(&fs::read_to_string(&cred_file).unwrap()).unwrap();
        assert_eq!(stored.github_token, "ghp_testtoken123");
        assert_eq!(stored.login.as_deref(), Some("alice"));

        assert!(clear_token(&paths).unwrap());
        assert!(!cred_file.exists());
    }
}
