mod auth;

use auth::CurrentUser;
use axum::{
    extract::{Path, Query, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, patch,post},
    Json, Router,
};
use serde::{Deserialize, Serialize};
use sqlx::sqlite::SqlitePoolOptions;
use sqlx::{FromRow, SqlitePool};
use utoipa::{IntoParams, OpenApi, ToSchema};
use utoipa_swagger_ui::SwaggerUi;

/// Données envoyées par le client pour créer une nouvelle tâche.
#[derive(Deserialize, ToSchema)]
#[schema(title = "TaskCreatePayload")]
struct TaskCreate {
    /// Titre court et clair de la tâche à réaliser.
    #[schema(example = "Réviser les requêtes SQL avec sqlx", min_length = 1, max_length = 200)]
    title: String,

    /// Indique si la tâche est déjà terminée à la création (false par défaut).
    #[serde(default)]
    #[schema(default = false, example = false)]
    done: bool,
}
/// Nouvel état de la tâche à appliquer.
#[derive(Deserialize, ToSchema)]
#[schema(title = "TaskStatusUpdate")]
struct TaskStatusUpdate {
    /// Nouvel état de la tâche (true = terminée, false = en cours).
    #[schema(example = true)]
    done: bool,
}

/// Représentation complète d'une tâche stockée en base de données.
#[derive(Serialize, Clone, ToSchema, FromRow)]
#[schema(title = "Task")]
struct Task {
    /// Identifiant unique généré automatiquement par la base de données.
    #[schema(example = 1, read_only = true)]
    id: i64,

    /// Intitulé de la tâche.
    #[schema(example = "Installer Rust et Cargo")]
    title: String,

    /// État d'avancement de la tâche (true = terminée, false = en cours).
    #[schema(example = true)]
    done: bool,
}

#[derive(Deserialize, IntoParams)]
struct DoneQuery {
    done: bool,
}
#[derive(Deserialize, IntoParams)]
struct TaskQuery {
    /// Filtrer par état d'avancement (true = terminées, false = en cours).
    #[serde(default)]
    done: Option<bool>,

    /// Nombre maximum de tâches retournées (par défaut : 20, max : 100).
    #[serde(default)]
    limit: Option<i64>,

    /// Nombre de tâches à ignorer avant de commencer la page (par défaut : 0).
    #[serde(default)]
    offset: Option<i64>,
}

#[derive(Clone)]
struct AppState {
    db: SqlitePool,
    jwt_secret: String,
}

#[derive(OpenApi)]
#[openapi(
    info(
        title = "Task Service API",
        version = "0.2.0",
        description = "API REST de gestion de tâches en Rust avec Axum, SQLite, erreurs RFC 9457 et Swagger UI"
    ),
    paths(
        root,
        list_tasks,
        get_task,
        create_task,
        toggle_task,
        change_task_status,
        delete_task
    ),
    components(schemas(
        TaskCreate,
        TaskStatusUpdate,
        Task,
        ProblemDetails
    ))
)]
struct ApiDoc;
/// Format d'erreur standardisé selon la RFC 9457 (Problem Details).
#[derive(Serialize, ToSchema)]
#[schema(title = "ProblemDetails")]
struct ProblemDetails {
    #[schema(example = "https://example.invalid/problems/task-not-found")]
    r#type: String,
    #[schema(example = "tache introuvable")]
    title: String,
    #[schema(example = 404)]
    status: u16,
    #[schema(example = "pas de tâche trouvée avec l'identifiant 42")]
    detail: String,
    #[schema(example = "/tasks/42")]
    instance: String,
}

impl ProblemDetails {
    fn not_found(instance: impl Into<String>, detail: impl Into<String>) -> Self {
        Self {
            r#type: "https://example.invalid/problems/task-not-found".to_string(),
            title: "Task Not Found".to_string(),
            status: StatusCode::NOT_FOUND.as_u16(),
            detail: detail.into(),
            instance: instance.into(),
        }
    }
    fn unprocessable(instance: impl Into<String>, detail: impl Into<String>) -> Self {
        Self {
            r#type: "https://example.invalid/problems/validation-error".to_string(),
            title: "Unprocessable Content".to_string(),
            status: StatusCode::UNPROCESSABLE_ENTITY.as_u16(),
            detail: detail.into(),
            instance: instance.into(),
        }
    }

    fn internal_error(instance: impl Into<String>, detail: impl Into<String>) -> Self {
        Self {
            r#type: "https://example.invalid/problems/internal-error".to_string(),
            title: "Internal Server Error".to_string(),
            status: StatusCode::INTERNAL_SERVER_ERROR.as_u16(),
            detail: detail.into(),
            instance: instance.into(),
        }
    }
    fn unauthorized(instance: impl Into<String>, detail: impl Into<String>) -> Self {
        Self {
            r#type: "https://example.invalid/problems/unauthorized".to_string(),
            title: "Unauthorized".to_string(),
            status: StatusCode::UNAUTHORIZED.as_u16(),
            detail: detail.into(),
            instance: instance.into(),
        }
    }
}

impl IntoResponse for ProblemDetails {
    fn into_response(self) -> Response {
        let status = StatusCode::from_u16(self.status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
        let body = Json(self);
        (
            status,
            [(header::CONTENT_TYPE, "application/problem+json")],
            body,
        )
            .into_response()
    }
}

#[tokio::main]
async fn main() {
    // Configuration via variables d'environnement (avec valeurs par défaut)
    let database_url =
        std::env::var("DATABASE_URL").unwrap_or_else(|_| "sqlite://tasks.db?mode=rwc".to_string());
    let port: u16 = std::env::var("PORT")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(8000);
    let addr = format!("127.0.0.1:{port}");
    // Crée le fichier tasks.db s'il n'existe pas et ouvre un pool de connexions
   let db = SqlitePoolOptions::new()
        .max_connections(5)
        .connect(&database_url)
        .await
        .expect("Impossible de se connecter à la base de données");
    // Crée la table tasks au démarrage si besoin
    sqlx::query(
    "CREATE TABLE IF NOT EXISTS tasks (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        user_id TEXT NOT NULL,
        title TEXT NOT NULL,
        done BOOLEAN NOT NULL DEFAULT 0
    )",
)
.execute(&db)
.await
.expect("Impossible de créer la table tasks");

    let jwt_secret = std::env::var("JWT_SECRET")
        .unwrap_or_else(|_| "dev-secret-change-me-in-prod".to_string());

    let state = AppState { db, jwt_secret };

    let swagger: Router<()> = SwaggerUi::new("/swagger-ui")
    .url("/api-docs/openapi.json", ApiDoc::openapi())
    .into();

    let task_routes = Router::new()
    .route("/", get(root))
    .route("/tasks", get(list_tasks).post(create_task))
    .route("/tasks/:id", get(get_task).patch(toggle_task).delete(delete_task))
    .route("/tasks/:id/status", patch(change_task_status))
    .route("/dev/token", post(dev_token))
    .with_state(state);

    let openapi_json = ApiDoc::openapi()
        .to_pretty_json()
        .expect("Impossible de sérialiser le contrat OpenAPI");
    std::fs::write("openapi.json", openapi_json)
        .expect("Impossible d'écrire openapi.json");

    let app = Router::new().merge(swagger).merge(task_routes);

let listener = tokio::net::TcpListener::bind(&addr)
    .await
    .unwrap();

println!("Serveur lancé sur http://{addr}");
println!("Swagger UI disponible sur http://{addr}/swagger-ui");
axum::serve(listener, app).await.unwrap();

   
}

#[utoipa::path(
    get,
    path = "/",
    responses((status = 200, description = "État du service", body = String))
)]
async fn root() -> &'static str {
    "Task API (Rust + SQLite) is running"
}
#[utoipa::path(
    patch,
    path = "/tasks/{id}/status",
    params(("id" = i64, Path, description = "Identifiant de la tâche")),
    request_body = TaskStatusUpdate,
    responses(
        (status = 200, description = "Statut de la tâche mis à jour", body = Task),
        (status = 404, description = "Tâche introuvable", body = ProblemDetails)
    )
)]
async fn change_task_status(
    user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Json(payload): Json<TaskStatusUpdate>,
) -> Result<Json<Task>, ProblemDetails> {
    let instance = format!("/tasks/{id}/status");
    let task = sqlx::query_as::<_, Task>(
        "UPDATE tasks SET done = ?1 WHERE id = ?2 AND user_id = ?3 RETURNING id, title, done",
    )
    .bind(payload.done)
    .bind(id)
    .bind(&user.user_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|_| ProblemDetails::internal_error(&instance, "Database query failed"))?;

    match task {
        Some(t) => Ok(Json(t)),
        None => Err(ProblemDetails::not_found(
            &instance,
            format!("No task found with id {id}"),
        )),
    }
}


#[utoipa::path(
    get,
    path = "/tasks",
    params(TaskQuery),
    responses(
        (status = 200, description = "Liste des tâches (filtrée et paginée)", body = [Task]),
        (status = 422, description = "Paramètres de pagination invalides", body = ProblemDetails),
        (status = 500, description = "Erreur interne", body = ProblemDetails)
    )
)]
async fn list_tasks(
    user: CurrentUser,
    State(state): State<AppState>,
    Query(params): Query<TaskQuery>,
) -> Result<Json<Vec<Task>>, ProblemDetails> {
    let limit = params.limit.unwrap_or(20);
    let offset = params.offset.unwrap_or(0);

    if !(1..=100).contains(&limit) {
        return Err(ProblemDetails::unprocessable(
            "/tasks",
            "limit must be between 1 and 100",
        ));
    }

    if offset < 0 {
        return Err(ProblemDetails::unprocessable(
            "/tasks",
            "offset must be greater than or equal to 0",
        ));
    }

    let tasks = match params.done {
        Some(done_filter) => {
            sqlx::query_as::<_, Task>(
                "SELECT id, title, done FROM tasks WHERE user_id = ?1 AND done = ?2 ORDER BY id ASC LIMIT ?3 OFFSET ?4",
            )
            .bind(&user.user_id)
            .bind(done_filter)
            .bind(limit)
            .bind(offset)
            .fetch_all(&state.db)
            .await
        }
        None => {
            sqlx::query_as::<_, Task>(
                "SELECT id, title, done FROM tasks WHERE user_id = ?1 ORDER BY id ASC LIMIT ?2 OFFSET ?3",
            )
            .bind(&user.user_id)
            .bind(limit)
            .bind(offset)
            .fetch_all(&state.db)
            .await
        }
    }
    .map_err(|_| ProblemDetails::internal_error("/tasks", "Database query failed"))?;

    Ok(Json(tasks))
}

#[utoipa::path(
    post,
    path = "/tasks",
    request_body = TaskCreate,
    responses(
        (status = 201, description = "Tâche créée", body = Task, headers(
            ("Location" = String, description = "URI de la tâche créée")
        )),
        (status = 422, description = "Données invalides", body = ProblemDetails),
        (status = 500, description = "Erreur interne", body = ProblemDetails)
    )
)]
async fn create_task(
    user: CurrentUser,
    State(state): State<AppState>,
    Json(payload): Json<TaskCreate>,
) -> Result<(StatusCode, [(header::HeaderName, String); 1], Json<Task>), ProblemDetails> {
    let title = payload.title.trim();
    if title.is_empty() {
        return Err(ProblemDetails::unprocessable(
            "/tasks",
            "title must not be empty",
        ));
    }

    let task = sqlx::query_as::<_, Task>(
        "INSERT INTO tasks (user_id, title, done) VALUES (?1, ?2, ?3) RETURNING id, title, done",
    )
    .bind(&user.user_id)
    .bind(title)
    .bind(payload.done)
    .fetch_one(&state.db)
    .await
    .map_err(|_| ProblemDetails::internal_error("/tasks", "Failed to insert task"))?;

    let location = format!("/tasks/{}", task.id);

    Ok((
        StatusCode::CREATED,
        [(header::LOCATION, location)],
        Json(task),
    ))
}
#[utoipa::path(
    get,
    path = "/tasks/{id}",
    params(("id" = i64, Path, description = "Identifiant de la tâche")),
    responses(
        (status = 200, description = "Tâche trouvée", body = Task),
        (status = 404, description = "Tâche introuvable", body = ProblemDetails),
        (status = 500, description = "Erreur interne", body = ProblemDetails)
    )
)]
async fn get_task(
    user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Json<Task>, ProblemDetails> {
    let instance = format!("/tasks/{id}");

     let task =sqlx::query_as::<_, Task>(
        "SELECT id, title, done FROM tasks WHERE id = ?1 AND user_id = ?2",
    )
    .bind(id)
    .bind(user.user_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|_| ProblemDetails::internal_error(&instance, "Database query failed"))?;

    match task {
        Some(t) => Ok(Json(t)),
        None => Err(ProblemDetails::not_found(
            &instance,
            format!("No task found with id {id}"),
        )),
    }
}

#[utoipa::path(
    patch,
    path = "/tasks/{id}",
    params(
        ("id" = i64, Path, description = "Identifiant de la tâche"),
        DoneQuery
    ),
    responses(
        (status = 200, description = "Tâche mise à jour", body = Task),
        (status = 404, description = "Tâche introuvable", body = ProblemDetails),
        (status = 500, description = "Erreur interne", body = ProblemDetails)
    )
)]
async fn toggle_task(
    user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Query(query): Query<DoneQuery>,
) -> Result<Json<Task>, ProblemDetails> {
    let instance = format!("/tasks/{id}");

   // Exemple dans toggle_task
let task = sqlx::query_as::<_, Task>(
    "UPDATE tasks SET done = ?1 WHERE id = ?2 AND user_id = ?3 RETURNING id, title, done",
)
.bind(query.done)
.bind(id)
.bind(&user.user_id)
.fetch_optional(&state.db)
.await
.map_err(|_| ProblemDetails::internal_error(&instance, "Database query failed"))?;

    match task {
        Some(t) => Ok(Json(t)),
        None => Err(ProblemDetails::not_found(
            &instance,
            format!("No task found with id {id}"),
        )),
    }
}

#[utoipa::path(
    delete,
    path = "/tasks/{id}",
    params(("id" = i64, Path, description = "Identifiant de la tâche")),
    responses(
        (status = 204, description = "Tâche supprimée"),
        (status = 404, description = "Tâche introuvable", body = ProblemDetails),
        (status = 500, description = "Erreur interne", body = ProblemDetails)
    )
)]
async fn delete_task(
    user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<StatusCode, ProblemDetails> {
    let instance = format!("/tasks/{id}");

    let result = sqlx::query("DELETE FROM tasks WHERE id = ?1 AND user_id = ?2")
        .bind(id)
        .bind(&user.user_id)
        .execute(&state.db)
        .await
        .map_err(|_| ProblemDetails::internal_error(&instance, "Database query failed"))?;

    if result.rows_affected() == 0 {
        Err(ProblemDetails::not_found(
            &instance,
            format!("No task found with id {id}"),
        ))
    } else {
        Ok(StatusCode::NO_CONTENT)
    }
}

#[derive(serde::Deserialize)]
struct DevTokenRequest {
    sub: Option<String>,
    email: Option<String>,
}

#[derive(serde::Serialize)]
struct DevTokenResponse {
    token: String,
    token_type: &'static str,
}

#[cfg(debug_assertions)]
async fn dev_token(
    State(state): State<AppState>,
    Json(payload): Json<DevTokenRequest>,
) -> Result<Json<DevTokenResponse>, ProblemDetails> {
    let sub = payload.sub.unwrap_or_else(|| "user-123".to_string());
    let token = auth::issue_dev_token(&state.jwt_secret, sub, payload.email)
        .map_err(|_| ProblemDetails::internal_error("/dev/token", "Failed to sign dev token"))?;

    Ok(Json(DevTokenResponse {
        token,
        token_type: "Bearer",
    }))
}
