//! `/admin`: instance administration, ported from Gefuel. Only instance admins
//! (the guard checks the prefix, the handlers take [`AdminUser`]). So far the
//! instance settings (with the switches "second factor required" and who may
//! use the password form, both behind a step-up) and the end of the first-run
//! wizard (after the recovery kit, [`super::recovery_kit`]). The user list is in [`super::users`], invitations in
//! [`super::invitations`].

use axum::{Json, extract::State};
use serde::{Deserialize, Serialize};
use serde_json::json;
use time::OffsetDateTime;
use utoipa::ToSchema;

use crate::{
    access::{AdminUser, StepUp},
    api::extract::ApiJson,
    auth::PasswordLogin,
    client_ip::ClientIp,
    config::LANGUAGES,
    db::{self, audit::Action},
    error::{ApiError, FieldError, ProblemDoc},
    text,
    web::AppState,
};

/// Longest instance name, in characters.
pub const INSTANCE_NAME_MAX: usize = 100;

/// The instance settings (admins only).
#[derive(Debug, Serialize, ToSchema)]
pub struct InstanceSettings {
    pub instance_name: String,
    /// Language for people who have not picked one (`de` or `en`).
    pub default_language: String,
    /// When the first-run wizard was finished; `null` while it is not.
    #[serde(with = "time::serde::rfc3339::option")]
    #[schema(value_type = Option<String>, format = DateTime)]
    pub setup_completed_at: Option<OffsetDateTime>,
    /// The setting "second factor required": password accounts must set up
    /// TOTP before they can do anything else.
    pub require_second_factor: bool,
    /// `REQUIRE_SECOND_FACTOR=off` on the server: nobody must, whatever the
    /// setting says (it can be changed, but has no effect until the variable
    /// is removed).
    pub second_factor_off_by_environment: bool,
    /// Single sign-on is configured (`OIDC_*` on the server).
    pub oidc_enabled: bool,
    /// The name of the identity provider (`OIDC_NAME`), if set.
    pub oidc_name: Option<String>,
    /// Who may use the password form, as in force: `all`, or `break_glass`
    /// (instance admins only; everyone else signs in through the provider).
    /// Always `all` while single sign-on is off.
    pub password_login: String,
}

impl InstanceSettings {
    fn new(settings: db::instance::Settings, state: &AppState) -> Self {
        let oidc = state.oidc.as_ref();
        Self {
            instance_name: settings.instance_name,
            default_language: settings.default_language,
            setup_completed_at: settings.setup_completed_at,
            require_second_factor: settings.require_second_factor,
            second_factor_off_by_environment: state.config.second_factor_off,
            oidc_enabled: oidc.is_some(),
            oidc_name: oidc.and_then(|oidc| oidc.name().map(str::to_owned)),
            password_login: PasswordLogin::effective(&settings.password_login, oidc.is_some())
                .as_str()
                .to_owned(),
        }
    }
}

/// `GET /admin/instance`.
#[utoipa::path(
    get,
    path = "/instance",
    tag = "admin",
    responses(
        (status = 200, description = "The settings", body = InstanceSettings),
        (status = 401, description = "`unauthorized`: not signed in", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 403, description = "`forbidden`: not an instance admin; `password_change_required`", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn instance_settings(
    State(state): State<AppState>,
    _admin: AdminUser,
) -> Result<Json<InstanceSettings>, ApiError> {
    Ok(Json(InstanceSettings::new(
        db::instance::settings(&state.pool).await?,
        &state,
    )))
}

/// The settings of the wizard and the administration.
#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct UpdateInstanceSettings {
    /// 1 to 100 characters (surrounding spaces are removed), no control or
    /// invisible format characters.
    pub instance_name: String,
    /// `de` or `en`.
    pub default_language: String,
}

impl UpdateInstanceSettings {
    /// The cleaned name, or every rejected field at once.
    fn validate(&self) -> Result<String, ApiError> {
        let mut errors = Vec::new();
        let name = self.instance_name.trim();
        if name.is_empty() {
            errors.push(FieldError::new("instance_name", "required"));
        } else if name.chars().count() > INSTANCE_NAME_MAX {
            errors.push(FieldError::new("instance_name", "too_long"));
        } else if text::has_hidden(name) {
            errors.push(FieldError::new("instance_name", "invalid"));
        }
        if !LANGUAGES.contains(&self.default_language.as_str()) {
            errors.push(FieldError::new("default_language", "unsupported"));
        }
        if errors.is_empty() {
            Ok(name.to_owned())
        } else {
            Err(ApiError::Validation(errors))
        }
    }
}

/// `PUT /admin/instance`: saves the settings. Audited with the new values.
#[utoipa::path(
    put,
    path = "/instance",
    tag = "admin",
    request_body = UpdateInstanceSettings,
    responses(
        (status = 200, description = "Saved; the settings now", body = InstanceSettings),
        (status = 401, description = "`unauthorized`: not signed in", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 403, description = "`forbidden`: not an instance admin; `password_change_required`", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 422, description = "`instance_name`: `required`, `too_long`, `invalid`; `default_language`: `unsupported`", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn update_instance_settings(
    State(state): State<AppState>,
    admin: AdminUser,
    client: ClientIp,
    ApiJson(body): ApiJson<UpdateInstanceSettings>,
) -> Result<Json<InstanceSettings>, ApiError> {
    let name = body.validate()?;
    let mut tx = state.pool.begin().await?;
    let settings = db::instance::update_basics(&mut *tx, &name, &body.default_language).await?;
    db::audit::record(
        &mut tx,
        Some(admin.0.id()),
        Action::InstanceSettingsChanged,
        None,
        Some(client.0),
        json!({
            "instance_name": settings.instance_name,
            "default_language": settings.default_language,
        }),
    )
    .await?;
    tx.commit().await?;
    Ok(Json(InstanceSettings::new(settings, &state)))
}

/// The switch "second factor required".
#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct SecondFactorSetting {
    pub require_second_factor: bool,
}

/// `PUT /admin/instance/second-factor`: whether password accounts must set up
/// a second factor (on by default). A sign-in setting, so it needs a step-up
/// (switching it off weakens every account). Audited with the new value.
#[utoipa::path(
    put,
    path = "/instance/second-factor",
    tag = "admin",
    request_body = SecondFactorSetting,
    responses(
        (status = 200, description = "Saved; the settings now", body = InstanceSettings),
        (status = 401, description = "`unauthorized`: not signed in", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 403, description = "`forbidden`: not an instance admin; `step_up_required`: sign in again first; `password_change_required`; `second_factor_required`", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn update_second_factor(
    State(state): State<AppState>,
    admin: AdminUser,
    _fresh: StepUp,
    client: ClientIp,
    ApiJson(body): ApiJson<SecondFactorSetting>,
) -> Result<Json<InstanceSettings>, ApiError> {
    let mut tx = state.pool.begin().await?;
    let before = db::instance::settings(&mut *tx).await?;
    let settings =
        db::instance::set_require_second_factor(&mut *tx, body.require_second_factor).await?;
    if before.require_second_factor != settings.require_second_factor {
        db::audit::record(
            &mut tx,
            Some(admin.0.id()),
            Action::InstanceSettingsChanged,
            None,
            Some(client.0),
            json!({ "require_second_factor": settings.require_second_factor }),
        )
        .await?;
    }
    tx.commit().await?;
    Ok(Json(InstanceSettings::new(settings, &state)))
}

/// Who may use the password form.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum PasswordLoginMode {
    /// Everyone with a password.
    All,
    /// Only instance admins (break-glass, for when the identity provider is
    /// down); everyone else signs in through the provider.
    BreakGlass,
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct UpdatePasswordLogin {
    pub password_login: PasswordLoginMode, // repo-check: allow (a type, not a value)
    /// Switch to `break_glass` although users without a linked identity would
    /// then be unable to sign in (see `users_without_single_sign_on`).
    #[serde(default)]
    pub confirm: bool,
}

/// `PUT /admin/instance/password-login`: limits the password form to admins
/// (`break_glass`) or opens it to everyone again (`all`). A sign-in setting,
/// so it needs the step-up. `break_glass` is refused while single sign-on is
/// not configured, and while no enabled admin has a password (nobody could get
/// in if the provider were down). While enabled users who are no admin have no
/// linked identity, switching to `break_glass` needs `confirm: true` (else
/// `409 users_without_single_sign_on` with their number in `affected_users`).
/// Sessions that are open stay open. From the host, `kalibri admin
/// enable-password-login` always switches back to `all`.
#[utoipa::path(
    put,
    path = "/instance/password-login",
    tag = "admin",
    request_body = UpdatePasswordLogin,
    responses(
        (status = 200, description = "Saved; the settings now", body = InstanceSettings),
        (status = 401, description = "`unauthorized`: not signed in", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 403, description = "`forbidden`: not an instance admin; `step_up_required`: confirm the sign-in first; `password_change_required`; `second_factor_required`", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 409, description = "`oidc_not_configured`, `no_break_glass_admin`, `users_without_single_sign_on` (see `affected_users`; send `confirm: true`)", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 422, description = "`body`: `invalid`", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn update_password_login(
    State(state): State<AppState>,
    admin: AdminUser,
    _fresh: StepUp,
    client: ClientIp,
    ApiJson(body): ApiJson<UpdatePasswordLogin>,
) -> Result<Json<InstanceSettings>, ApiError> {
    let mode = match body.password_login {
        PasswordLoginMode::All => PasswordLogin::All,
        PasswordLoginMode::BreakGlass => PasswordLogin::BreakGlass,
    };
    let mut tx = state.pool.begin().await?;
    let before = db::instance::password_login_for_update(&mut *tx).await?;
    if mode == PasswordLogin::BreakGlass {
        if state.oidc.is_none() {
            return Err(ApiError::Conflict("oidc_not_configured"));
        }
        if db::instance::break_glass_admins(&mut *tx).await? == 0 {
            return Err(ApiError::Conflict("no_break_glass_admin"));
        }
        if before != mode.as_str() && !body.confirm {
            let count = db::oidc::users_without_identity(&mut *tx).await?;
            if count > 0 {
                return Err(ApiError::UsersWithoutSingleSignOn { count });
            }
        }
    }
    let settings = db::instance::set_password_login(&mut *tx, mode.as_str()).await?;
    if before != mode.as_str() {
        db::audit::record(
            &mut tx,
            Some(admin.0.id()),
            Action::PasswordLoginChanged,
            None,
            Some(client.0),
            json!({ "to": mode.as_str(), "via": "admin" }),
        )
        .await?;
    }
    tx.commit().await?;
    Ok(Json(InstanceSettings::new(settings, &state)))
}

/// `POST /admin/setup/complete`: finishes the first-run wizard (sets
/// `setup_completed_at`), once an admin has confirmed the recovery kit.
/// Calling it again changes nothing.
#[utoipa::path(
    post,
    path = "/setup/complete",
    tag = "admin",
    responses(
        (status = 200, description = "Finished; the settings now", body = InstanceSettings),
        (status = 401, description = "`unauthorized`: not signed in", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 403, description = "`forbidden`: not an instance admin; `password_change_required`", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 409, description = "`recovery_kit_unconfirmed`: make the recovery kit and confirm it is stored first", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn complete_setup(
    State(state): State<AppState>,
    admin: AdminUser,
    client: ClientIp,
) -> Result<Json<InstanceSettings>, ApiError> {
    let mut tx = state.pool.begin().await?;
    let pending = db::instance::settings(&mut *tx)
        .await?
        .setup_completed_at
        .is_none();
    if pending && !super::recovery_kit::confirmed(&mut *tx).await? {
        return Err(ApiError::Conflict("recovery_kit_unconfirmed"));
    }
    if db::instance::complete_setup(&mut *tx).await? {
        db::audit::record(
            &mut tx,
            Some(admin.0.id()),
            Action::SetupCompleted,
            None,
            Some(client.0),
            json!({}),
        )
        .await?;
    }
    let settings = db::instance::settings(&mut *tx).await?;
    tx.commit().await?;
    Ok(Json(InstanceSettings::new(settings, &state)))
}
