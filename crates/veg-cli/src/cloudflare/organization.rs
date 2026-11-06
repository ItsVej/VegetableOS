//! Only add the OTP provider. Shared organization MFA and App Launcher are untouched.
use super::{ORG, api::Api};
use serde_json::{Value, json};
fn otp(provider: &Value) -> bool {
    provider["type"] == "onetimepin" && provider["disabled"] != true
}
pub(super) fn ensure(api: &Api<'_>, root: &str, changed: &mut bool) -> Result<(), String> {
    let path = format!("{root}/access/identity_providers");
    if !api
        .list(&path, ORG, "reading login methods")?
        .iter()
        .any(otp)
    {
        *changed = true;
        eprintln!(
            "Email-code login also becomes available to other Access apps without allowed_idps."
        );
        api.call(
            "POST",
            &path,
            Some(
                &json!({"name":"VegetableOS email code", "type":"onetimepin", "config":{}})
                    .to_string(),
            ),
            ORG,
            "adding email-code login",
        )?;
    }
    verify(api, root)
}
pub(super) fn verify(api: &Api<'_>, root: &str) -> Result<(), String> {
    if !api
        .list(
            &format!("{root}/access/identity_providers"),
            ORG,
            "verifying email-code login",
        )?
        .iter()
        .any(otp)
    {
        return Err("email-code login read-back failed".into());
    }
    Ok(())
}

pub(super) fn otp_id(api: &Api<'_>, root: &str) -> Result<String, String> {
    api.list(
        &format!("{root}/access/identity_providers"),
        ORG,
        "reading email-code provider",
    )?
    .iter()
    .find(|p| otp(p))
    .and_then(|p| p["id"].as_str())
    .map(str::to_owned)
    .ok_or("email-code provider missing".into())
}
