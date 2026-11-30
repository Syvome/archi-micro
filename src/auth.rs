use axum::{
    async_trait,
    extract::FromRequestParts,
    http::{header, request::Parts},
};
use chrono::{Duration, Utc};
use jsonwebtoken::{decode, encode, DecodingKey, EncodingKey, Header, Validation};
use serde::{Deserialize, Serialize};

use crate::{AppState, ProblemDetails};

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Claims {
    sub: String,
    email: Option<String>,
    exp: usize,
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct CurrentUser {
    pub user_id: String,
    pub email: Option<String>,
}

pub fn issue_dev_token(
    secret: &str,
    user_id: impl Into<String>,
    email: Option<String>,
) -> Result<String, jsonwebtoken::errors::Error> {
    let exp = (Utc::now() + Duration::hours(1)).timestamp() as usize;
    let claims = Claims {
        sub: user_id.into(),
        email,
        exp,
    };

    encode(
        &Header::default(),
        &claims,
        &EncodingKey::from_secret(secret.as_bytes()),
    )
}

#[async_trait]
impl FromRequestParts<AppState> for CurrentUser {
    type Rejection = ProblemDetails;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let instance = parts.uri.path().to_string();

        let auth_header = parts
            .headers
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .ok_or_else(|| {
                ProblemDetails::unauthorized(&instance, "Missing Authorization header")
            })?;

        let token = auth_header
            .strip_prefix("Bearer ")
            .ok_or_else(|| {
                ProblemDetails::unauthorized(&instance, "Authorization header must use Bearer scheme")
            })?;

        let token_data = decode::<Claims>(
            token,
            &DecodingKey::from_secret(state.jwt_secret.as_bytes()),
            &Validation::default(),
        )
        .map_err(|err| {
            ProblemDetails::unauthorized(&instance, format!("Invalid or expired token: {err}"))
        })?;

        Ok(CurrentUser {
            user_id: token_data.claims.sub,
            email: token_data.claims.email,
        })
    }
}