use axum::{
    extract::{Path, Query, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, patch},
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

#[derive(Clone)]
struct AppState {
    db: SqlitePool,
}

#[derive(OpenApi)]
#[openapi(
    info(
        title = "Task Service API",
        version = "0.2.0",
        description = "API de gestion de tâches en Rust avec Axum, SQLite et Swagger UI"
    ),
    paths(
        root,
        list_tasks,
        create_task,
        toggle_task,
        delete_task,
        change_task_status
    ),
    components(schemas(TaskCreate, TaskStatusUpdate, Task, ProblemDetails))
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
    // Crée le fichier tasks.db s'il n'existe pas et ouvre un pool de connexions
    let db = SqlitePoolOptions::new()
        .max_connections(5)
        .connect("sqlite://tasks.db?mode=rwc")
        .await
        .expect("Impossible de se connecter à SQLite");

    // Crée la table tasks au démarrage si besoin
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS tasks (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            title TEXT NOT NULL,
            done BOOLEAN NOT NULL DEFAULT 0
        )",
    )
    .execute(&db)
    .await
    .expect("Impossible de créer la table tasks");

    let state = AppState { db };

    let swagger: Router<()> = SwaggerUi::new("/swagger-ui")
        .url("/api-docs/openapi.json", ApiDoc::openapi())
        .into();

    let task_routes = Router::new()
        .route("/", get(root))
        .route("/tasks", get(list_tasks).post(create_task))
        .route("/tasks/:id", patch(toggle_task).delete(delete_task))
        .route("/tasks/:id/status", patch(change_task_status))
        .with_state(state);

    let app = Router::new().merge(swagger).merge(task_routes);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:8000")
        .await
        .unwrap();

    println!("Serveur lancé sur http://127.0.0.1:8000");
    println!("Swagger UI disponible sur http://127.0.0.1:8000/swagger-ui");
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
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Json(payload): Json<TaskStatusUpdate>,
) -> Result<Json<Task>, ProblemDetails> {
    let instance = format!("/tasks/{id}/status");
    let task = sqlx::query_as::<_, Task>(
        "UPDATE tasks SET done = ?1 WHERE id = ?2 RETURNING id, title, done",
    )
    .bind(payload.done)
    .bind(id)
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
    responses(
        (status = 200, description = "Liste des tâches", body = [Task]),
        (status = 500, description = "Erreur interne", body = ProblemDetails)
    )
)]
async fn list_tasks(State(state): State<AppState>) -> Result<Json<Vec<Task>>, ProblemDetails> {
    let tasks = sqlx::query_as::<_, Task>("SELECT id, title, done FROM tasks ORDER BY id")
        .fetch_all(&state.db)
        .await
        .map_err(|_| ProblemDetails::internal_error("/tasks", "Database query failed"))?;

    Ok(Json(tasks))
}

#[utoipa::path(
    post,
    path = "/tasks",
    request_body = TaskCreate,
    responses(
        (status = 201, description = "Tâche créée", body = Task),
        (status = 422, description = "Données invalides", body = ProblemDetails),
        (status = 500, description = "Erreur interne", body = ProblemDetails)
    )
)]
async fn create_task(
    State(state): State<AppState>,
    Json(payload): Json<TaskCreate>,
) -> Result<(StatusCode, Json<Task>), ProblemDetails> {
    let title = payload.title.trim();
    if title.is_empty() {
        return Err(ProblemDetails::unprocessable(
            "/tasks",
            "title must not be empty",
        ));
    }

    let task = sqlx::query_as::<_, Task>(
        "INSERT INTO tasks (title, done) VALUES (?1, ?2) RETURNING id, title, done",
    )
    .bind(title)
    .bind(payload.done)
    .fetch_one(&state.db)
    .await
    .map_err(|_| ProblemDetails::internal_error("/tasks", "Failed to insert task"))?;

    Ok((StatusCode::CREATED, Json(task)))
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
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Query(query): Query<DoneQuery>,
) -> Result<Json<Task>, ProblemDetails> {
    let instance = format!("/tasks/{id}");

    let task = sqlx::query_as::<_, Task>(
        "UPDATE tasks SET done = ?1 WHERE id = ?2 RETURNING id, title, done",
    )
    .bind(query.done)
    .bind(id)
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
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<StatusCode, ProblemDetails> {
    let instance = format!("/tasks/{id}");

    let result = sqlx::query("DELETE FROM tasks WHERE id = ?1")
        .bind(id)
        .execute(&state.db)
        .await
        .map_err(|_| ProblemDetails::internal_error(&instance, "Database query failed"))?;

    if result.rows_affected() > 0 {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(ProblemDetails::not_found(
            &instance,
            format!("No task found with id {id}"),
        ))
    }
}